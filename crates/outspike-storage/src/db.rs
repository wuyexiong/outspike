use crate::{StorageError, StorageResult};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::America::Los_Angeles;
use outspike_core::{
    models::{
        HotComment, NichePack, QuotaSpendEntry, QuotaStatus, StudyWorkflowStatus,
        TeardownMaterials, TranscriptSegment, VideoOutlier, VideoStudyNote, WatchedChannel,
    },
    niche_presets::{builtin_niche_packs, contains_forbidden_emoji},
    youtube_api::ApiCacheStore,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashMap, path::Path, sync::Arc};

pub const DEFAULT_CACHE_TTL_SECS: i64 = 86_400; // 24 hours
const PACK_RESULT_CACHE_PREFIX: &str = "pack_outliers:";

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS niche_packs (
    id               TEXT PRIMARY KEY,
    name_en          TEXT NOT NULL,
    name_zh          TEXT NOT NULL,
    icon             TEXT NOT NULL,
    queries_json     TEXT NOT NULL,
    default_lang     TEXT NOT NULL DEFAULT 'en',
    default_max_subs INTEGER NOT NULL DEFAULT 50000,
    is_builtin       INTEGER NOT NULL DEFAULT 0,
    sort_order       INTEGER NOT NULL DEFAULT 100
);

CREATE TABLE IF NOT EXISTS api_cache (
    cache_key        TEXT PRIMARY KEY,
    endpoint         TEXT NOT NULL,
    response_json    TEXT NOT NULL,
    fetched_at_unix  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS quota_ledger (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    pt_date          TEXT NOT NULL,
    endpoint         TEXT NOT NULL,
    units            INTEGER NOT NULL,
    created_at_unix  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quota_ledger_pt_date ON quota_ledger(pt_date);

CREATE TABLE IF NOT EXISTS saved_outliers (
    video_id         TEXT PRIMARY KEY,
    channel_id       TEXT NOT NULL,
    payload_json     TEXT NOT NULL,
    is_bookmarked    INTEGER NOT NULL DEFAULT 0,
    last_pack_id     TEXT,
    updated_at_unix  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_saved_outliers_bookmarked ON saved_outliers(is_bookmarked);

CREATE TABLE IF NOT EXISTS watched_channels (
    channel_id       TEXT PRIMARY KEY,
    channel_title    TEXT NOT NULL,
    channel_handle   TEXT NOT NULL,
    subs             INTEGER NOT NULL,
    median_views     INTEGER NOT NULL,
    added_at_unix    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS teardown_materials (
    video_id         TEXT PRIMARY KEY,
    comments_json    TEXT,
    transcript_json  TEXT,
    fetched_at_unix  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS video_study_notes (
    video_id         TEXT PRIMARY KEY,
    workflow_status  TEXT NOT NULL DEFAULT 'to_study',
    takeaway_note    TEXT NOT NULL DEFAULT '',
    tags_json        TEXT NOT NULL DEFAULT '[]',
    updated_at_unix  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_study_notes_status ON video_study_notes(workflow_status, updated_at_unix DESC);
";

/// Opens an on-disk SQLite connection with `WAL` concurrency pragmas, creates all 6 PRD tables,
/// and idempotently seeds the 9 built-in Niche Packs.
pub fn open_db(db_path: &Path) -> StorageResult<Connection> {
    if let Some(parent) = db_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    init_connection(&conn)?;
    Ok(conn)
}

/// Opens an in-memory SQLite database initialized with all 6 tables and 9 built-in Niche Packs.
pub fn open_in_memory_db() -> StorageResult<Connection> {
    let conn = Connection::open_in_memory()?;
    init_connection(&conn)?;
    Ok(conn)
}

/// Applies WAL/busy_timeout pragmas, initializes schema, and idempotently seeds built-in packs.
pub fn init_connection(conn: &Connection) -> StorageResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;",
    )?;
    conn.execute_batch(SCHEMA_SQL)?;
    seed_builtin_niche_packs(conn)?;
    Ok(())
}

/// Idempotently seeds all 9 built-in Niche Packs (`INSERT OR IGNORE` preserves existing rows).
pub fn seed_builtin_niche_packs(conn: &Connection) -> StorageResult<usize> {
    let packs = builtin_niche_packs();
    let mut inserted = 0usize;
    for pack in &packs {
        let queries_json = serde_json::to_string(&pack.queries)?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO niche_packs (
                id, name_en, name_zh, icon, queries_json, default_lang, default_max_subs, is_builtin, sort_order
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
            params![
                pack.id,
                pack.name_en,
                pack.name_zh,
                pack.icon,
                queries_json,
                pack.default_lang,
                i64::try_from(pack.default_max_subs).unwrap_or(50_000),
                pack.sort_order,
            ],
        )?;
        inserted += changed;
    }
    Ok(inserted)
}

/// Force-resets all 9 built-in Niche Packs back to factory defaults while keeping custom packs untouched.
pub fn reset_builtin_niche_packs(conn: &Connection) -> StorageResult<()> {
    let packs = builtin_niche_packs();
    for pack in &packs {
        let queries_json = serde_json::to_string(&pack.queries)?;
        conn.execute(
            "INSERT OR REPLACE INTO niche_packs (
                id, name_en, name_zh, icon, queries_json, default_lang, default_max_subs, is_builtin, sort_order
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
            params![
                pack.id,
                pack.name_en,
                pack.name_zh,
                pack.icon,
                queries_json,
                pack.default_lang,
                i64::try_from(pack.default_max_subs).unwrap_or(50_000),
                pack.sort_order,
            ],
        )?;
    }
    Ok(())
}

fn map_niche_pack_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<NichePack> {
    let queries_raw: String = row.get(4)?;
    let queries: Vec<String> = serde_json::from_str(&queries_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let max_subs_i64: i64 = row.get(6)?;
    let is_builtin_int: i64 = row.get(7)?;
    Ok(NichePack {
        id: row.get(0)?,
        name_en: row.get(1)?,
        name_zh: row.get(2)?,
        icon: row.get(3)?,
        queries,
        default_lang: row.get(5)?,
        default_max_subs: u64::try_from(max_subs_i64.max(0)).unwrap_or(50_000),
        is_builtin: is_builtin_int != 0,
        sort_order: row.get(8)?,
    })
}

/// Lists all Niche Packs (built-in + custom) ordered by `(sort_order ASC, id ASC)`.
pub fn list_niche_packs(conn: &Connection) -> StorageResult<Vec<NichePack>> {
    let mut stmt = conn.prepare(
        "SELECT id, name_en, name_zh, icon, queries_json, default_lang, default_max_subs, is_builtin, sort_order
         FROM niche_packs
         ORDER BY sort_order ASC, id ASC",
    )?;
    let rows = stmt.query_map([], map_niche_pack_row)?;
    let mut packs = Vec::new();
    for r in rows {
        packs.push(r?);
    }
    Ok(packs)
}

/// Fetches a single Niche Pack by ID.
pub fn get_niche_pack(conn: &Connection, pack_id: &str) -> StorageResult<Option<NichePack>> {
    let mut stmt = conn.prepare(
        "SELECT id, name_en, name_zh, icon, queries_json, default_lang, default_max_subs, is_builtin, sort_order
         FROM niche_packs
         WHERE id = ?1",
    )?;
    let found = stmt
        .query_row(params![pack_id], map_niche_pack_row)
        .optional()?;
    Ok(found)
}

/// Creates or updates a user-defined custom Niche Pack (`is_builtin = 0`).
/// Refuses to overwrite a built-in pack ID.
pub fn upsert_custom_niche_pack(conn: &Connection, pack: &NichePack) -> StorageResult<()> {
    let id = pack.id.trim();
    if id.is_empty() {
        return Err(StorageError::Validation(
            "Niche pack ID must not be empty".to_owned(),
        ));
    }
    if pack.name_en.trim().is_empty() && pack.name_zh.trim().is_empty() {
        return Err(StorageError::Validation(
            "Niche pack name must not be empty".to_owned(),
        ));
    }
    if contains_forbidden_emoji(&pack.name_en)
        || contains_forbidden_emoji(&pack.name_zh)
        || contains_forbidden_emoji(&pack.icon)
        || pack.queries.iter().any(|q| contains_forbidden_emoji(q))
    {
        return Err(StorageError::Validation(
            "Unicode Emoji characters are prohibited by Zero-Emoji policy".to_owned(),
        ));
    }
    let clean_queries: Vec<String> = pack
        .queries
        .iter()
        .map(|q| q.trim().to_owned())
        .filter(|q| !q.is_empty())
        .collect();
    if clean_queries.is_empty() {
        return Err(StorageError::Validation(
            "Niche pack must contain at least one seed query".to_owned(),
        ));
    }

    if let Some(existing) = get_niche_pack(conn, id)?
        && existing.is_builtin
    {
        return Err(StorageError::Validation(format!(
            "Cannot overwrite built-in niche pack '{id}' as custom pack"
        )));
    }

    let name_en = if pack.name_en.trim().is_empty() {
        pack.name_zh.trim()
    } else {
        pack.name_en.trim()
    };
    let name_zh = if pack.name_zh.trim().is_empty() {
        name_en
    } else {
        pack.name_zh.trim()
    };
    let icon = if pack.icon.trim().is_empty() {
        "Layers"
    } else {
        pack.icon.trim()
    };
    let lang = if pack.default_lang.trim().is_empty() {
        "en"
    } else {
        pack.default_lang.trim()
    };
    let queries_json = serde_json::to_string(&clean_queries)?;

    conn.execute(
        "INSERT INTO niche_packs (
            id, name_en, name_zh, icon, queries_json, default_lang, default_max_subs, is_builtin, sort_order
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)
         ON CONFLICT(id) DO UPDATE SET
            name_en = excluded.name_en,
            name_zh = excluded.name_zh,
            icon = excluded.icon,
            queries_json = excluded.queries_json,
            default_lang = excluded.default_lang,
            default_max_subs = excluded.default_max_subs,
            sort_order = excluded.sort_order
         WHERE niche_packs.is_builtin = 0",
        params![
            id,
            name_en,
            name_zh,
            icon,
            queries_json,
            lang,
            i64::try_from(pack.default_max_subs).unwrap_or(50_000),
            pack.sort_order,
        ],
    )?;
    Ok(())
}

/// Deletes a user-defined custom Niche Pack (`is_builtin = 0`). Returns `true` if deleted.
pub fn delete_custom_niche_pack(conn: &Connection, pack_id: &str) -> StorageResult<bool> {
    let deleted = conn.execute(
        "DELETE FROM niche_packs WHERE id = ?1 AND is_builtin = 0",
        params![pack_id],
    )?;
    Ok(deleted > 0)
}

// ── 24h API Cache (`api_cache`) ──

pub fn get_api_cache_at(
    conn: &Connection,
    cache_key: &str,
    now_unix: i64,
    ttl_secs: i64,
) -> StorageResult<Option<String>> {
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT response_json, fetched_at_unix FROM api_cache WHERE cache_key = ?1",
            params![cache_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    if let Some((payload, fetched_at)) = row
        && now_unix.saturating_sub(fetched_at) <= ttl_secs
    {
        return Ok(Some(payload));
    }
    Ok(None)
}

pub fn get_api_cache(conn: &Connection, cache_key: &str) -> StorageResult<Option<String>> {
    get_api_cache_at(
        conn,
        cache_key,
        Utc::now().timestamp(),
        DEFAULT_CACHE_TTL_SECS,
    )
}

pub fn put_api_cache_at(
    conn: &Connection,
    cache_key: &str,
    endpoint: &str,
    response_json: &str,
    now_unix: i64,
) -> StorageResult<()> {
    conn.execute(
        "INSERT INTO api_cache (cache_key, endpoint, response_json, fetched_at_unix)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(cache_key) DO UPDATE SET
            endpoint = excluded.endpoint,
            response_json = excluded.response_json,
            fetched_at_unix = excluded.fetched_at_unix",
        params![cache_key, endpoint, response_json, now_unix],
    )?;
    Ok(())
}

pub fn put_api_cache(
    conn: &Connection,
    cache_key: &str,
    endpoint: &str,
    response_json: &str,
) -> StorageResult<()> {
    put_api_cache_at(
        conn,
        cache_key,
        endpoint,
        response_json,
        Utc::now().timestamp(),
    )
}

pub fn purge_expired_api_cache(
    conn: &Connection,
    now_unix: i64,
    ttl_secs: i64,
) -> StorageResult<usize> {
    let cutoff = now_unix.saturating_sub(ttl_secs);
    let removed = conn.execute(
        "DELETE FROM api_cache WHERE fetched_at_unix < ?1",
        params![cutoff],
    )?;
    Ok(removed)
}

pub fn clear_all_api_cache(conn: &Connection) -> StorageResult<usize> {
    let removed = conn.execute("DELETE FROM api_cache", [])?;
    Ok(removed)
}

/// Adapter bridging `rusqlite::Connection` directly into `outspike_core`'s 4-stage YouTube API funnel.
pub struct SqliteApiCache<'a> {
    conn: &'a Connection,
    ttl_secs: i64,
}

impl<'a> SqliteApiCache<'a> {
    pub const fn new(conn: &'a Connection) -> Self {
        Self {
            conn,
            ttl_secs: DEFAULT_CACHE_TTL_SECS,
        }
    }

    #[must_use]
    pub const fn with_ttl_secs(mut self, ttl_secs: i64) -> Self {
        self.ttl_secs = ttl_secs;
        self
    }
}

impl ApiCacheStore for SqliteApiCache<'_> {
    fn get_cached(&mut self, cache_key: &str) -> Option<String> {
        get_api_cache_at(self.conn, cache_key, Utc::now().timestamp(), self.ttl_secs)
            .ok()
            .flatten()
    }

    fn put_cached(&mut self, cache_key: &str, endpoint: &str, response_json: &str) {
        let _ = put_api_cache_at(
            self.conn,
            cache_key,
            endpoint,
            response_json,
            Utc::now().timestamp(),
        );
    }
}

// ── Pacific Time (`America/Los_Angeles`) Daily Quota Ledger (`quota_ledger`) ──

/// Computes the Pacific Time calendar date (`YYYY-MM-DD`) and seconds remaining until next PT midnight (`00:00:00 America/Los_Angeles`).
pub fn pt_date_and_seconds_until_reset(now_utc: DateTime<Utc>) -> (String, u64) {
    let now_pt = now_utc.with_timezone(&Los_Angeles);
    let pt_date_str = now_pt.format("%Y-%m-%d").to_string();

    let today_naive: NaiveDate = now_pt.date_naive();
    let seconds_until_reset = today_naive
        .succ_opt()
        .and_then(|next_day| next_day.and_hms_opt(0, 0, 0))
        .and_then(|naive_midnight| {
            Los_Angeles
                .from_local_datetime(&naive_midnight)
                .earliest()
                .or_else(|| Los_Angeles.from_local_datetime(&naive_midnight).latest())
        })
        .map_or_else(
            || {
                let elapsed_today = (now_pt.timestamp().rem_euclid(86_400)) as u64;
                86_400_u64.saturating_sub(elapsed_today)
            },
            |next_midnight_pt| {
                let diff = (next_midnight_pt.with_timezone(&Utc) - now_utc).num_seconds();
                u64::try_from(diff.max(0)).unwrap_or(0)
            },
        );

    // Explicitly reference Datelike methods to ensure clarity across DST boundaries
    let _year = today_naive.year();
    (pt_date_str, seconds_until_reset)
}

/// Records a single API quota expenditure stamped with its Pacific Time date.
pub fn record_quota_spend_at(
    conn: &Connection,
    endpoint: &str,
    units: u32,
    at_utc: DateTime<Utc>,
) -> StorageResult<()> {
    if units == 0 {
        return Ok(());
    }
    let (pt_date, _) = pt_date_and_seconds_until_reset(at_utc);
    conn.execute(
        "INSERT INTO quota_ledger (pt_date, endpoint, units, created_at_unix)
         VALUES (?1, ?2, ?3, ?4)",
        params![pt_date, endpoint, i64::from(units), at_utc.timestamp()],
    )?;
    Ok(())
}

/// Reads aggregated quota usage for the Pacific Time day containing `now_utc`.
/// Crosses over to `0` automatically when `America/Los_Angeles` enters a new date.
pub fn read_pt_quota_at(conn: &Connection, now_utc: DateTime<Utc>) -> StorageResult<QuotaStatus> {
    let (pt_date, seconds_until_reset) = pt_date_and_seconds_until_reset(now_utc);
    let total_i64: i64 = conn.query_row(
        "SELECT COALESCE(SUM(units), 0) FROM quota_ledger WHERE pt_date = ?1",
        params![pt_date],
        |r| r.get(0),
    )?;
    let used_units = u32::try_from(total_i64.max(0)).unwrap_or(u32::MAX);

    Ok(QuotaStatus {
        pt_date,
        used_units,
        daily_limit: QuotaStatus::DAILY_FREE_LIMIT,
        seconds_until_reset,
    })
}

/// Reads today's Pacific Time YouTube API quota status.
pub fn read_today_pt_quota(conn: &Connection) -> StorageResult<QuotaStatus> {
    read_pt_quota_at(conn, Utc::now())
}

// ── Pack Scan Snapshot Cache & Saved Outliers (`saved_outliers`) ──

pub fn load_cached_pack_outliers_at(
    conn: &Connection,
    pack_id: &str,
    now_unix: i64,
    ttl_secs: i64,
) -> StorageResult<Option<Vec<Arc<VideoOutlier>>>> {
    let cache_key = format!("{PACK_RESULT_CACHE_PREFIX}{pack_id}");
    let Some(json_str) = get_api_cache_at(conn, &cache_key, now_unix, ttl_secs)? else {
        return Ok(None);
    };

    let mut parsed: Vec<VideoOutlier> = serde_json::from_str(&json_str)?;
    sync_bookmark_flags(conn, &mut parsed)?;
    Ok(Some(parsed.into_iter().map(Arc::new).collect()))
}

/// Loads 24h cached outlier list for a `pack_id` (0 API quota spent).
pub fn load_cached_pack_outliers(
    conn: &Connection,
    pack_id: &str,
) -> StorageResult<Option<Vec<Arc<VideoOutlier>>>> {
    load_cached_pack_outliers_at(
        conn,
        pack_id,
        Utc::now().timestamp(),
        DEFAULT_CACHE_TTL_SECS,
    )
}

fn sync_bookmark_flags(conn: &Connection, outliers: &mut [VideoOutlier]) -> StorageResult<()> {
    if outliers.is_empty() {
        return Ok(());
    }
    let mut stmt = conn.prepare("SELECT video_id FROM saved_outliers WHERE is_bookmarked = 1")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut bookmarked_ids = std::collections::HashSet::new();
    for r in rows {
        bookmarked_ids.insert(r?);
    }
    for item in outliers {
        item.is_bookmarked = bookmarked_ids.contains(&item.video_id);
    }
    Ok(())
}

/// Atomically commits a scan's outlier list, 24h pack cache, and Pacific Time quota ledger entries.
pub fn commit_scan_results(
    conn: &Connection,
    pack_id: &str,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
) -> StorageResult<()> {
    commit_scan_results_at(conn, pack_id, outliers, spent_entries, Utc::now())
}

pub fn commit_scan_results_at(
    conn: &Connection,
    pack_id: &str,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
    now_utc: DateTime<Utc>,
) -> StorageResult<()> {
    let now_unix = now_utc.timestamp();
    let tx = conn.unchecked_transaction()?;

    for entry in spent_entries {
        if entry.units == 0 {
            continue;
        }
        let entry_dt = DateTime::from_timestamp(entry.created_at_unix, 0).unwrap_or(now_utc);
        let (pt_date, _) = pt_date_and_seconds_until_reset(entry_dt);
        tx.execute(
            "INSERT INTO quota_ledger (pt_date, endpoint, units, created_at_unix)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                pt_date,
                entry.endpoint,
                i64::from(entry.units),
                entry.created_at_unix
            ],
        )?;
    }

    let plain_vec: Vec<&VideoOutlier> = outliers.iter().map(Arc::as_ref).collect();
    let pack_cache_json = serde_json::to_string(&plain_vec)?;
    let cache_key = format!("{PACK_RESULT_CACHE_PREFIX}{pack_id}");
    tx.execute(
        "INSERT INTO api_cache (cache_key, endpoint, response_json, fetched_at_unix)
         VALUES (?1, 'pack_outliers', ?2, ?3)
         ON CONFLICT(cache_key) DO UPDATE SET
            response_json = excluded.response_json,
            fetched_at_unix = excluded.fetched_at_unix",
        params![cache_key, pack_cache_json, now_unix],
    )?;

    for item in outliers {
        let payload_json = serde_json::to_string(item.as_ref())?;
        let bookmarked_int = i64::from(item.is_bookmarked);
        tx.execute(
            "INSERT INTO saved_outliers (
                video_id, channel_id, payload_json, is_bookmarked, last_pack_id, updated_at_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(video_id) DO UPDATE SET
                channel_id = excluded.channel_id,
                payload_json = excluded.payload_json,
                is_bookmarked = MAX(saved_outliers.is_bookmarked, excluded.is_bookmarked),
                last_pack_id = excluded.last_pack_id,
                updated_at_unix = excluded.updated_at_unix",
            params![
                item.video_id,
                item.channel_id,
                payload_json,
                bookmarked_int,
                pack_id,
                now_unix,
            ],
        )?;
    }

    tx.commit()?;
    Ok(())
}

/// Bookmarks or un-bookmarks an outlier video in `saved_outliers`.
pub fn set_outlier_bookmarked(
    conn: &Connection,
    outlier: &VideoOutlier,
    bookmarked: bool,
) -> StorageResult<()> {
    let mut updated = outlier.clone();
    updated.is_bookmarked = bookmarked;
    let payload_json = serde_json::to_string(&updated)?;
    let now_unix = Utc::now().timestamp();
    let flag = i64::from(bookmarked);

    conn.execute(
        "INSERT INTO saved_outliers (
            video_id, channel_id, payload_json, is_bookmarked, last_pack_id, updated_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(video_id) DO UPDATE SET
            channel_id = excluded.channel_id,
            payload_json = excluded.payload_json,
            is_bookmarked = excluded.is_bookmarked,
            updated_at_unix = excluded.updated_at_unix",
        params![
            updated.video_id,
            updated.channel_id,
            payload_json,
            flag,
            updated.pack_id,
            now_unix,
        ],
    )?;
    Ok(())
}

pub fn is_outlier_bookmarked(conn: &Connection, video_id: &str) -> StorageResult<bool> {
    let flag: Option<i64> = conn
        .query_row(
            "SELECT is_bookmarked FROM saved_outliers WHERE video_id = ?1",
            params![video_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(flag.unwrap_or(0) != 0)
}

/// Lists all user-bookmarked outlier videos ordered by `updated_at_unix DESC`.
pub fn list_bookmarked_outliers(conn: &Connection) -> StorageResult<Vec<Arc<VideoOutlier>>> {
    let mut stmt = conn.prepare(
        "SELECT payload_json FROM saved_outliers
         WHERE is_bookmarked = 1
         ORDER BY updated_at_unix DESC, video_id ASC",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut list = Vec::new();
    for r in rows {
        let raw = r?;
        let mut parsed: VideoOutlier = serde_json::from_str(&raw)?;
        parsed.is_bookmarked = true;
        list.push(Arc::new(parsed));
    }
    Ok(list)
}

/// Lists all locally persisted outlier videos (both bookmarked and cached scan hits)
/// ordered by `updated_at_unix DESC` for instant cold-start hydration.
pub fn list_all_cached_outliers(conn: &Connection) -> StorageResult<Vec<Arc<VideoOutlier>>> {
    let mut stmt = conn.prepare(
        "SELECT payload_json, is_bookmarked FROM saved_outliers
         ORDER BY updated_at_unix DESC, video_id ASC",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut list = Vec::new();
    for r in rows {
        let (raw, bookmarked_int) = r?;
        let mut parsed: VideoOutlier = serde_json::from_str(&raw)?;
        parsed.is_bookmarked = bookmarked_int != 0;
        list.push(Arc::new(parsed));
    }
    Ok(list)
}

/// Clears non-bookmarked scan history from `saved_outliers` alongside `api_cache` while preserving user bookmarks.
pub fn clear_transient_scan_cache(conn: &Connection) -> StorageResult<usize> {
    let removed_api = clear_all_api_cache(conn)?;
    let removed_unbookmarked =
        conn.execute("DELETE FROM saved_outliers WHERE is_bookmarked = 0", [])?;
    Ok(removed_api + removed_unbookmarked)
}

// ── Watchlist (`watched_channels`) CRUD ──

pub fn upsert_watched_channel(conn: &Connection, channel: &WatchedChannel) -> StorageResult<()> {
    if channel.channel_id.trim().is_empty() {
        return Err(StorageError::Validation(
            "Watched channel ID must not be empty".to_owned(),
        ));
    }
    conn.execute(
        "INSERT INTO watched_channels (
            channel_id, channel_title, channel_handle, subs, median_views, added_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(channel_id) DO UPDATE SET
            channel_title = excluded.channel_title,
            channel_handle = excluded.channel_handle,
            subs = excluded.subs,
            median_views = excluded.median_views,
            added_at_unix = excluded.added_at_unix",
        params![
            channel.channel_id,
            channel.channel_title,
            channel.channel_handle,
            i64::try_from(channel.subs).unwrap_or(i64::MAX),
            i64::try_from(channel.median_views).unwrap_or(i64::MAX),
            channel.added_at_unix,
        ],
    )?;
    Ok(())
}

pub fn remove_watched_channel(conn: &Connection, channel_id: &str) -> StorageResult<bool> {
    let removed = conn.execute(
        "DELETE FROM watched_channels WHERE channel_id = ?1",
        params![channel_id],
    )?;
    Ok(removed > 0)
}

pub fn is_channel_watched(conn: &Connection, channel_id: &str) -> StorageResult<bool> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM watched_channels WHERE channel_id = ?1",
            params![channel_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(exists.is_some())
}

pub fn list_watched_channels(conn: &Connection) -> StorageResult<Vec<WatchedChannel>> {
    let mut stmt = conn.prepare(
        "SELECT channel_id, channel_title, channel_handle, subs, median_views, added_at_unix
         FROM watched_channels
         ORDER BY added_at_unix DESC, channel_id ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        let subs_i64: i64 = r.get(3)?;
        let median_i64: i64 = r.get(4)?;
        Ok(WatchedChannel {
            channel_id: r.get(0)?,
            channel_title: r.get(1)?,
            channel_handle: r.get(2)?,
            subs: u64::try_from(subs_i64.max(0)).unwrap_or(0),
            median_views: u64::try_from(median_i64.max(0)).unwrap_or(0),
            added_at_unix: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

// ── Teardown Materials (`teardown_materials`) Offline Cache ──

pub fn save_hot_comments(
    conn: &Connection,
    video_id: &str,
    comments: &[HotComment],
) -> StorageResult<()> {
    let comments_json = serde_json::to_string(comments)?;
    let now_unix = Utc::now().timestamp();
    conn.execute(
        "INSERT INTO teardown_materials (video_id, comments_json, transcript_json, fetched_at_unix)
         VALUES (?1, ?2, NULL, ?3)
         ON CONFLICT(video_id) DO UPDATE SET
            comments_json = excluded.comments_json,
            fetched_at_unix = excluded.fetched_at_unix",
        params![video_id, comments_json, now_unix],
    )?;
    Ok(())
}

pub fn save_transcript(
    conn: &Connection,
    video_id: &str,
    transcript: &[TranscriptSegment],
) -> StorageResult<()> {
    let transcript_json = serde_json::to_string(transcript)?;
    let now_unix = Utc::now().timestamp();
    conn.execute(
        "INSERT INTO teardown_materials (video_id, comments_json, transcript_json, fetched_at_unix)
         VALUES (?1, NULL, ?2, ?3)
         ON CONFLICT(video_id) DO UPDATE SET
            transcript_json = excluded.transcript_json,
            fetched_at_unix = excluded.fetched_at_unix",
        params![video_id, transcript_json, now_unix],
    )?;
    Ok(())
}

/// Distinguishes uncached (`None` / `NULL` in SQLite) vs cached (`Some(...)`)
/// comments and transcript columns inside `teardown_materials`.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedTeardownRecord {
    pub video_id: String,
    pub comments: Option<Vec<HotComment>>,
    pub transcript: Option<Vec<TranscriptSegment>>,
    pub fetched_at_unix: i64,
}

impl CachedTeardownRecord {
    pub fn into_materials(self) -> TeardownMaterials {
        TeardownMaterials {
            video_id: self.video_id,
            comments: self.comments.unwrap_or_default(),
            transcript: self.transcript.unwrap_or_default(),
            fetched_at_unix: self.fetched_at_unix,
        }
    }
}

pub fn load_cached_teardown_record(
    conn: &Connection,
    video_id: &str,
) -> StorageResult<Option<CachedTeardownRecord>> {
    let row: Option<(Option<String>, Option<String>, i64)> = conn
        .query_row(
            "SELECT comments_json, transcript_json, fetched_at_unix
             FROM teardown_materials
             WHERE video_id = ?1",
            params![video_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let Some((comments_opt, transcript_opt, fetched_at_unix)) = row else {
        return Ok(None);
    };

    let comments: Option<Vec<HotComment>> = match comments_opt {
        Some(raw) if !raw.trim().is_empty() => Some(serde_json::from_str(&raw)?),
        _ => None,
    };
    let transcript: Option<Vec<TranscriptSegment>> = match transcript_opt {
        Some(raw) if !raw.trim().is_empty() => Some(serde_json::from_str(&raw)?),
        _ => None,
    };

    Ok(Some(CachedTeardownRecord {
        video_id: video_id.to_owned(),
        comments,
        transcript,
        fetched_at_unix,
    }))
}

pub fn load_teardown_materials(
    conn: &Connection,
    video_id: &str,
) -> StorageResult<Option<TeardownMaterials>> {
    Ok(load_cached_teardown_record(conn, video_id)?.map(CachedTeardownRecord::into_materials))
}

// ── Video Study Notes & Workflow Status (`video_study_notes`) CRUD ──

/// Persists or updates a creator's one-line study note and workflow status for a video.
/// If status is default `ToStudy`, note is empty, and tags are empty, removes any stale row cleanly.
pub fn upsert_video_study_note(conn: &Connection, note: &VideoStudyNote) -> StorageResult<()> {
    let vid = note.video_id.trim();
    if vid.is_empty() {
        return Err(StorageError::Validation(
            "Study note video_id must not be empty".to_owned(),
        ));
    }

    let clean_note = note.takeaway_note.trim();
    let clean_tags: Vec<String> = note
        .tags
        .iter()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect();

    if note.workflow_status == StudyWorkflowStatus::ToStudy
        && clean_note.is_empty()
        && clean_tags.is_empty()
    {
        conn.execute(
            "DELETE FROM video_study_notes WHERE video_id = ?1",
            params![vid],
        )?;
        return Ok(());
    }

    let tags_json = serde_json::to_string(&clean_tags)?;
    let updated_at = if note.updated_at_unix > 0 {
        note.updated_at_unix
    } else {
        Utc::now().timestamp()
    };

    conn.execute(
        "INSERT INTO video_study_notes (
            video_id, workflow_status, takeaway_note, tags_json, updated_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(video_id) DO UPDATE SET
            workflow_status = excluded.workflow_status,
            takeaway_note = excluded.takeaway_note,
            tags_json = excluded.tags_json,
            updated_at_unix = excluded.updated_at_unix",
        params![
            vid,
            note.workflow_status.as_code(),
            clean_note,
            tags_json,
            updated_at,
        ],
    )?;
    Ok(())
}

pub fn delete_video_study_note(conn: &Connection, video_id: &str) -> StorageResult<bool> {
    let removed = conn.execute(
        "DELETE FROM video_study_notes WHERE video_id = ?1",
        params![video_id],
    )?;
    Ok(removed > 0)
}

pub fn get_video_study_note(
    conn: &Connection,
    video_id: &str,
) -> StorageResult<Option<VideoStudyNote>> {
    let row: Option<(String, String, String, i64)> = conn
        .query_row(
            "SELECT workflow_status, takeaway_note, tags_json, updated_at_unix
             FROM video_study_notes
             WHERE video_id = ?1",
            params![video_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;

    let Some((status_raw, takeaway_note, tags_raw, updated_at_unix)) = row else {
        return Ok(None);
    };
    let tags: Vec<String> = serde_json::from_str(&tags_raw)?;
    Ok(Some(VideoStudyNote {
        video_id: video_id.to_owned(),
        workflow_status: StudyWorkflowStatus::from_code(&status_raw),
        takeaway_note,
        tags,
        updated_at_unix,
    }))
}

/// Loads all persisted study notes keyed by `video_id` for O(1) cold-start hydration.
pub fn list_all_video_study_notes(
    conn: &Connection,
) -> StorageResult<HashMap<String, VideoStudyNote>> {
    let mut stmt = conn.prepare(
        "SELECT video_id, workflow_status, takeaway_note, tags_json, updated_at_unix
         FROM video_study_notes",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;

    let mut map = HashMap::new();
    for row in rows {
        let (video_id, status_raw, takeaway_note, tags_raw, updated_at_unix) = row?;
        let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
        map.insert(
            video_id.clone(),
            VideoStudyNote {
                video_id,
                workflow_status: StudyWorkflowStatus::from_code(&status_raw),
                takeaway_note,
                tags,
                updated_at_unix,
            },
        );
    }
    Ok(map)
}
