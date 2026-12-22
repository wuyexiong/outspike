use crate::{StorageError, StorageResult};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::America::Los_Angeles;
use outspike_core::{
    briefing::StudyNoteSearchHit,
    creator_lab::{BreakoutInflection, ChannelCohortContrast, ChannelDnaProfile, SeriesCluster},
    forensics::{CommentInsights, VideoChapter},
    models::{
        HotComment, NichePack, PLATFORM_YOUTUBE, QuotaSpendEntry, QuotaStatus, RecentLookup,
        RecentLookupKind, StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, TeardownMaterials,
        TranscriptSegment, VideoOutlier, VideoStudyNote, WatchedChannel,
    },
    niche_presets::{builtin_niche_packs, contains_forbidden_emoji},
    retention::{
        HeatmapCurve, PacingTelemetry, ProductionHintKind, SponsorSegment, StoryboardSpec,
        VideoForensicsExt,
    },
    youtube_api::ApiCacheStore,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::Path, sync::Arc};

pub const DEFAULT_CACHE_TTL_SECS: i64 = 86_400; // 24 hours
pub const DEFAULT_RECENT_LOOKUPS_LIMIT: usize = 20;
const PACK_RESULT_CACHE_PREFIX: &str = "pack_outliers:";

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS niche_packs (
    id                     TEXT PRIMARY KEY,
    name_en                TEXT NOT NULL,
    name_zh                TEXT NOT NULL,
    icon                   TEXT NOT NULL,
    queries_json           TEXT NOT NULL,
    disabled_queries_json  TEXT NOT NULL DEFAULT '[]',
    default_lang           TEXT NOT NULL DEFAULT 'en',
    default_max_subs       INTEGER NOT NULL DEFAULT 50000,
    is_builtin             INTEGER NOT NULL DEFAULT 0,
    sort_order             INTEGER NOT NULL DEFAULT 100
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
    group_name       TEXT NOT NULL DEFAULT '',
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

CREATE TABLE IF NOT EXISTS video_forensics_ext (
    video_id            TEXT PRIMARY KEY,
    chapters_json       TEXT,
    comment_insights    TEXT,
    heatmap_json        TEXT,
    storyboard_spec     TEXT,
    sponsor_segments    TEXT,
    pacing_json         TEXT,
    production_hints    TEXT,
    fetched_at_unix     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS channel_dna_profiles (
    channel_id          TEXT PRIMARY KEY,
    channel_handle      TEXT NOT NULL,
    channel_title       TEXT NOT NULL,
    is_self_channel     INTEGER NOT NULL DEFAULT 0,
    subs                INTEGER NOT NULL DEFAULT 0,
    sample_count        INTEGER NOT NULL DEFAULT 0,
    median_views        INTEGER NOT NULL DEFAULT 0,
    contrast_json       TEXT NOT NULL,
    series_clusters     TEXT NOT NULL DEFAULT '[]',
    inflection_video_id TEXT,
    recent_uploads_json TEXT NOT NULL DEFAULT '[]',
    last_synced_unix    INTEGER NOT NULL,
    updated_at_unix     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_channel_dna_self ON channel_dna_profiles(is_self_channel);

CREATE TABLE IF NOT EXISTS recent_lookups (
    lookup_key          TEXT PRIMARY KEY,
    lookup_kind         TEXT NOT NULL,
    target_value        TEXT NOT NULL,
    display_label       TEXT NOT NULL,
    meta_subtitle       TEXT NOT NULL DEFAULT '',
    last_used_unix      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_recent_lookups_used ON recent_lookups(last_used_unix DESC);

CREATE TABLE IF NOT EXISTS swipe_atoms (
    id                  TEXT PRIMARY KEY,
    platform            TEXT NOT NULL DEFAULT 'youtube',
    atom_kind           TEXT NOT NULL,
    source_video_id     TEXT,
    source_channel      TEXT,
    niche_pack_id       TEXT,
    start_sec           REAL,
    end_sec             REAL,
    title_or_template   TEXT NOT NULL,
    content_body        TEXT NOT NULL,
    takeaway_note       TEXT NOT NULL DEFAULT '',
    tags_json           TEXT NOT NULL DEFAULT '[]',
    outlier_multiplier  REAL,
    created_at_unix     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_swipe_atoms_kind ON swipe_atoms(atom_kind, created_at_unix DESC);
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

/// Applies WAL/busy_timeout pragmas, initializes schema, runs idempotent column migrations,
/// and idempotently seeds built-in packs.
pub fn init_connection(conn: &Connection) -> StorageResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;",
    )?;
    conn.execute_batch(SCHEMA_SQL)?;
    migrate_niche_packs_disabled_queries_column(conn)?;
    migrate_watched_channels_group_column(conn)?;
    seed_builtin_niche_packs(conn)?;
    Ok(())
}

/// Idempotently migrates legacy `niche_packs` tables via `PRAGMA table_info` to ensure
/// `disabled_queries_json TEXT NOT NULL DEFAULT '[]'` exists (Step 5.3 per-seed toggle).
pub fn migrate_niche_packs_disabled_queries_column(conn: &Connection) -> StorageResult<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(niche_packs)")?;
    let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut has_disabled_col = false;
    for col in columns {
        if col?.eq_ignore_ascii_case("disabled_queries_json") {
            has_disabled_col = true;
            break;
        }
    }
    if !has_disabled_col {
        conn.execute(
            "ALTER TABLE niche_packs ADD COLUMN disabled_queries_json TEXT NOT NULL DEFAULT '[]'",
            [],
        )?;
    }
    Ok(())
}

/// Idempotently migrates legacy `watched_channels` tables via `PRAGMA table_info` to ensure
/// `group_name TEXT NOT NULL DEFAULT ''` and `idx_watched_channels_group` exist.
pub fn migrate_watched_channels_group_column(conn: &Connection) -> StorageResult<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(watched_channels)")?;
    let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut has_group_name = false;
    for col in columns {
        if col?.eq_ignore_ascii_case("group_name") {
            has_group_name = true;
            break;
        }
    }
    if !has_group_name {
        conn.execute(
            "ALTER TABLE watched_channels ADD COLUMN group_name TEXT NOT NULL DEFAULT ''",
            [],
        )?;
    }
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_watched_channels_group
         ON watched_channels(group_name, added_at_unix DESC)",
        [],
    )?;
    Ok(())
}

/// Idempotently seeds all 9 built-in Niche Packs (`INSERT OR IGNORE` preserves existing rows,
/// while syncing updated built-in `queries_json` across schema/preset upgrades).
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
        if changed == 0 {
            conn.execute(
                "UPDATE niche_packs
                 SET queries_json = ?1
                 WHERE id = ?2 AND is_builtin = 1 AND queries_json != ?1",
                params![queries_json, pack.id],
            )?;
        }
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
                id, name_en, name_zh, icon, queries_json, disabled_queries_json, default_lang, default_max_subs, is_builtin, sort_order
             ) VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6, ?7, 1, ?8)",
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
    let disabled_raw: String = row.get(5)?;
    let disabled_queries: Vec<String> = if disabled_raw.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(&disabled_raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?
    };
    let max_subs_i64: i64 = row.get(7)?;
    let is_builtin_int: i64 = row.get(8)?;
    Ok(NichePack {
        id: row.get(0)?,
        name_en: row.get(1)?,
        name_zh: row.get(2)?,
        icon: row.get(3)?,
        queries,
        disabled_queries,
        default_lang: row.get(6)?,
        default_max_subs: u64::try_from(max_subs_i64.max(0)).unwrap_or(50_000),
        is_builtin: is_builtin_int != 0,
        sort_order: row.get(9)?,
    })
}

/// Lists all Niche Packs (built-in + custom) ordered by `(sort_order ASC, id ASC)`.
pub fn list_niche_packs(conn: &Connection) -> StorageResult<Vec<NichePack>> {
    let mut stmt = conn.prepare(
        "SELECT id, name_en, name_zh, icon, queries_json, disabled_queries_json, default_lang, default_max_subs, is_builtin, sort_order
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
        "SELECT id, name_en, name_zh, icon, queries_json, disabled_queries_json, default_lang, default_max_subs, is_builtin, sort_order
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
        || pack
            .disabled_queries
            .iter()
            .any(|q| contains_forbidden_emoji(q))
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

    let mut clean_disabled: Vec<String> = Vec::new();
    for raw_dis in &pack.disabled_queries {
        let dis = raw_dis.trim();
        if dis.is_empty() {
            continue;
        }
        if let Some(canonical) = clean_queries.iter().find(|q| q.eq_ignore_ascii_case(dis))
            && !clean_disabled
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(canonical))
        {
            clean_disabled.push(canonical.clone());
        }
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
    let disabled_queries_json = serde_json::to_string(&clean_disabled)?;

    conn.execute(
        "INSERT INTO niche_packs (
            id, name_en, name_zh, icon, queries_json, disabled_queries_json, default_lang, default_max_subs, is_builtin, sort_order
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)
         ON CONFLICT(id) DO UPDATE SET
            name_en = excluded.name_en,
            name_zh = excluded.name_zh,
            icon = excluded.icon,
            queries_json = excluded.queries_json,
            disabled_queries_json = excluded.disabled_queries_json,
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
            disabled_queries_json,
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

/// Lists all stored `pack_outliers:*` snapshot timestamps (`cache_pack_key -> fetched_at_unix`)
/// from `api_cache` so the UI workbench can evaluate mode-context cache freshness and 0-unit
/// cache-hit quota estimates synchronously at 120Hz without blocking on SQLite.
pub fn list_pack_scan_cache_timestamps(conn: &Connection) -> StorageResult<HashMap<String, i64>> {
    let mut stmt = conn.prepare(
        "SELECT cache_key, fetched_at_unix
         FROM api_cache
         WHERE cache_key LIKE 'pack_outliers:%'",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (raw_key, ts) = row?;
        if let Some(stripped) = raw_key.strip_prefix(PACK_RESULT_CACHE_PREFIX)
            && !stripped.is_empty()
        {
            out.insert(stripped.to_owned(), ts);
        }
    }
    Ok(out)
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

// ── Watchlist (`watched_channels`) CRUD & Group Management ──

fn validate_watchlist_group_name(raw: &str) -> StorageResult<String> {
    let trimmed = raw.trim();
    if contains_forbidden_emoji(trimmed) {
        return Err(StorageError::Validation(
            "Watchlist group name must not contain Unicode emoji (Zero-Emoji policy).".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn map_watched_channel_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<WatchedChannel> {
    let subs_i64: i64 = r.get(3)?;
    let median_i64: i64 = r.get(4)?;
    Ok(WatchedChannel {
        channel_id: r.get(0)?,
        channel_title: r.get(1)?,
        channel_handle: r.get(2)?,
        subs: u64::try_from(subs_i64.max(0)).unwrap_or(0),
        median_views: u64::try_from(median_i64.max(0)).unwrap_or(0),
        group_name: r.get(5)?,
        added_at_unix: r.get(6)?,
    })
}

pub fn upsert_watched_channel(conn: &Connection, channel: &WatchedChannel) -> StorageResult<()> {
    if channel.channel_id.trim().is_empty() {
        return Err(StorageError::Validation(
            "Watched channel ID must not be empty".to_owned(),
        ));
    }
    let clean_group = validate_watchlist_group_name(&channel.group_name)?;
    conn.execute(
        "INSERT INTO watched_channels (
            channel_id, channel_title, channel_handle, subs, median_views, group_name, added_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(channel_id) DO UPDATE SET
            channel_title = excluded.channel_title,
            channel_handle = excluded.channel_handle,
            subs = excluded.subs,
            median_views = excluded.median_views,
            group_name = excluded.group_name,
            added_at_unix = excluded.added_at_unix",
        params![
            channel.channel_id,
            channel.channel_title,
            channel.channel_handle,
            i64::try_from(channel.subs).unwrap_or(i64::MAX),
            i64::try_from(channel.median_views).unwrap_or(i64::MAX),
            clean_group,
            channel.added_at_unix,
        ],
    )?;
    Ok(())
}

/// Atomically batch-imports Watchlist channels while preserving existing non-empty group labels
/// and richer channel stats (`subs` / `median_views` / title) when importing lightweight stubs.
pub fn upsert_watched_channels_batch(
    conn: &Connection,
    channels: &[WatchedChannel],
) -> StorageResult<usize> {
    if channels.is_empty() {
        return Ok(0);
    }
    conn.execute_batch("SAVEPOINT sp_watchlist_batch;")?;
    let mut written = 0usize;
    let res: StorageResult<()> = (|| {
        for channel in channels {
            if channel.channel_id.trim().is_empty() {
                return Err(StorageError::Validation(
                    "Watched channel ID must not be empty".to_owned(),
                ));
            }
            let clean_group = validate_watchlist_group_name(&channel.group_name)?;
            conn.execute(
                "INSERT INTO watched_channels (
                    channel_id, channel_title, channel_handle, subs, median_views, group_name, added_at_unix
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(channel_id) DO UPDATE SET
                    channel_title = CASE
                        WHEN excluded.channel_title != '' AND excluded.channel_title != excluded.channel_id
                        THEN excluded.channel_title
                        ELSE watched_channels.channel_title
                    END,
                    channel_handle = CASE
                        WHEN excluded.channel_handle != '' AND excluded.channel_handle != excluded.channel_id
                        THEN excluded.channel_handle
                        ELSE watched_channels.channel_handle
                    END,
                    subs = CASE
                        WHEN excluded.subs > 0 THEN excluded.subs
                        ELSE watched_channels.subs
                    END,
                    median_views = CASE
                        WHEN excluded.median_views > 0 THEN excluded.median_views
                        ELSE watched_channels.median_views
                    END,
                    group_name = CASE
                        WHEN watched_channels.group_name != '' THEN watched_channels.group_name
                        ELSE excluded.group_name
                    END",
                params![
                    channel.channel_id,
                    channel.channel_title,
                    channel.channel_handle,
                    i64::try_from(channel.subs).unwrap_or(i64::MAX),
                    i64::try_from(channel.median_views).unwrap_or(i64::MAX),
                    clean_group,
                    channel.added_at_unix,
                ],
            )?;
            written += 1;
        }
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("RELEASE SAVEPOINT sp_watchlist_batch;")?;
            Ok(written)
        }
        Err(err) => {
            let _ = conn.execute_batch(
                "ROLLBACK TO SAVEPOINT sp_watchlist_batch; RELEASE SAVEPOINT sp_watchlist_batch;",
            );
            Err(err)
        }
    }
}

/// Atomically deletes obsolete `@handle` stub rows (`obsolete_stub_ids`) and upserts `channels`
/// inside a single SQLite `SAVEPOINT`. When `overwrite_group` is `true` (explicit user group
/// assignment), `excluded.group_name` always wins; when `false` (batch/seed import or refresh),
/// existing non-empty `group_name`s are preserved.
pub fn apply_watchlist_batch_with_stub_cleanup(
    conn: &Connection,
    obsolete_stub_ids: &[String],
    channels: &[WatchedChannel],
    overwrite_group: bool,
) -> StorageResult<usize> {
    if obsolete_stub_ids.is_empty() && channels.is_empty() {
        return Ok(0);
    }
    conn.execute_batch("SAVEPOINT sp_watchlist_stub_cleanup;")?;
    let mut written = 0usize;
    let res: StorageResult<()> = (|| {
        for stub_id in obsolete_stub_ids {
            let clean_stub = stub_id.trim();
            if !clean_stub.is_empty() {
                conn.execute(
                    "DELETE FROM watched_channels WHERE channel_id = ?1",
                    params![clean_stub],
                )?;
            }
        }
        for channel in channels {
            if channel.channel_id.trim().is_empty() {
                return Err(StorageError::Validation(
                    "Watched channel ID must not be empty".to_owned(),
                ));
            }
            if overwrite_group {
                upsert_watched_channel(conn, channel)?;
            } else {
                let clean_group = validate_watchlist_group_name(&channel.group_name)?;
                conn.execute(
                    "INSERT INTO watched_channels (
                        channel_id, channel_title, channel_handle, subs, median_views, group_name, added_at_unix
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(channel_id) DO UPDATE SET
                        channel_title = CASE
                            WHEN excluded.channel_title != '' AND excluded.channel_title != excluded.channel_id
                            THEN excluded.channel_title
                            ELSE watched_channels.channel_title
                        END,
                        channel_handle = CASE
                            WHEN excluded.channel_handle != '' AND excluded.channel_handle != excluded.channel_id
                            THEN excluded.channel_handle
                            ELSE watched_channels.channel_handle
                        END,
                        subs = CASE
                            WHEN excluded.subs > 0 THEN excluded.subs
                            ELSE watched_channels.subs
                        END,
                        median_views = CASE
                            WHEN excluded.median_views > 0 THEN excluded.median_views
                            ELSE watched_channels.median_views
                        END,
                        group_name = CASE
                            WHEN watched_channels.group_name != '' THEN watched_channels.group_name
                            ELSE excluded.group_name
                        END",
                    params![
                        channel.channel_id,
                        channel.channel_title,
                        channel.channel_handle,
                        i64::try_from(channel.subs).unwrap_or(i64::MAX),
                        i64::try_from(channel.median_views).unwrap_or(i64::MAX),
                        clean_group,
                        channel.added_at_unix,
                    ],
                )?;
            }
            written += 1;
        }
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("RELEASE SAVEPOINT sp_watchlist_stub_cleanup;")?;
            Ok(written)
        }
        Err(err) => {
            let _ = conn.execute_batch(
                "ROLLBACK TO SAVEPOINT sp_watchlist_stub_cleanup; RELEASE SAVEPOINT sp_watchlist_stub_cleanup;",
            );
            Err(err)
        }
    }
}

/// Synchronizes `updated` Watchlist channels after an RSS Fast Scan or Deep Refresh, removing any
/// `@handle` stubs from `before` that were resolved to concrete `UC...` channel IDs in `updated`
/// while preserving existing non-empty group assignments and baselines.
pub fn sync_watched_channels_resolving_stubs(
    conn: &Connection,
    before: &[WatchedChannel],
    updated: &[WatchedChannel],
) -> StorageResult<()> {
    let mut obsolete_stubs = Vec::new();
    for prev in before {
        if !prev.is_handle_stub() {
            continue;
        }
        let was_upgraded = updated.iter().any(|next| {
            !next.is_handle_stub()
                && prev.matches_id_or_handle(&next.channel_id, &next.channel_handle)
        });
        if was_upgraded {
            obsolete_stubs.push(prev.channel_id.clone());
        }
    }
    let _ = apply_watchlist_batch_with_stub_cleanup(conn, &obsolete_stubs, updated, false)?;
    Ok(())
}

/// Updates a single tracked channel's `group_name` (empty string resets to Ungrouped).
pub fn update_watched_channel_group(
    conn: &Connection,
    channel_id: &str,
    group_name: &str,
) -> StorageResult<bool> {
    let clean_group = validate_watchlist_group_name(group_name)?;
    let changed = conn.execute(
        "UPDATE watched_channels SET group_name = ?1 WHERE channel_id = ?2",
        params![clean_group, channel_id.trim()],
    )?;
    Ok(changed > 0)
}

/// Renames an existing Watchlist group across all member channels (empty `new_group` ungroups them).
pub fn rename_watchlist_group(
    conn: &Connection,
    old_group: &str,
    new_group: &str,
) -> StorageResult<usize> {
    let clean_old = old_group.trim();
    if clean_old.is_empty() {
        return Err(StorageError::Validation(
            "Source group name must not be empty".to_owned(),
        ));
    }
    let clean_new = validate_watchlist_group_name(new_group)?;
    let changed = conn.execute(
        "UPDATE watched_channels SET group_name = ?1 WHERE group_name = ?2",
        params![clean_new, clean_old],
    )?;
    Ok(changed)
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
        "SELECT channel_id, channel_title, channel_handle, subs, median_views, group_name, added_at_unix
         FROM watched_channels
         ORDER BY added_at_unix DESC, channel_id ASC",
    )?;
    let rows = stmt.query_map([], map_watched_channel_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Lists tracked Watchlist channels belonging to an exact `group_name` (`""` for Ungrouped).
pub fn list_watched_channels_by_group(
    conn: &Connection,
    group_name: &str,
) -> StorageResult<Vec<WatchedChannel>> {
    let mut stmt = conn.prepare(
        "SELECT channel_id, channel_title, channel_handle, subs, median_views, group_name, added_at_unix
         FROM watched_channels
         WHERE group_name = ?1
         ORDER BY added_at_unix DESC, channel_id ASC",
    )?;
    let rows = stmt.query_map(params![group_name.trim()], map_watched_channel_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Lists all non-empty Watchlist group names along with their channel counts.
pub fn list_watchlist_groups(conn: &Connection) -> StorageResult<Vec<(String, usize)>> {
    let mut stmt = conn.prepare(
        "SELECT group_name, COUNT(*)
         FROM watched_channels
         WHERE group_name != ''
         GROUP BY group_name
         ORDER BY LOWER(group_name) ASC, group_name ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        let name: String = r.get(0)?;
        let cnt: i64 = r.get(1)?;
        Ok((name, usize::try_from(cnt.max(0)).unwrap_or(0)))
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

// ── Creator Lab Channel DNA Profiles (`channel_dna_profiles`) CRUD (Step 2.1) ──

#[derive(Serialize, Deserialize)]
struct PersistedContrastBlob {
    #[serde(flatten)]
    contrast: ChannelCohortContrast,
    #[serde(default)]
    channel_url: String,
    #[serde(default)]
    channel_published_at: Option<String>,
    #[serde(default)]
    video_count: u64,
    #[serde(default)]
    inflection: Option<BreakoutInflection>,
}

fn map_channel_dna_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChannelDnaProfile> {
    let channel_id: String = row.get(0)?;
    let channel_handle: String = row.get(1)?;
    let channel_title: String = row.get(2)?;
    let is_self_int: i64 = row.get(3)?;
    let subs_i64: i64 = row.get(4)?;
    let sample_i64: i64 = row.get(5)?;
    let median_i64: i64 = row.get(6)?;
    let contrast_raw: String = row.get(7)?;
    let series_raw: String = row.get(8)?;
    let inflection_video_id: Option<String> = row.get(9)?;
    let recent_raw: String = row.get(10)?;
    let last_synced_unix: i64 = row.get(11)?;
    let updated_at_unix: i64 = row.get(12)?;

    let blob: PersistedContrastBlob = serde_json::from_str(&contrast_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let series_clusters: Vec<SeriesCluster> = serde_json::from_str(&series_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(8, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let recent_uploads: Vec<VideoOutlier> = serde_json::from_str(&recent_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(10, rusqlite::types::Type::Text, Box::new(e))
    })?;

    let channel_url = if blob.channel_url.trim().is_empty() {
        if channel_handle.starts_with('@') {
            format!("https://www.youtube.com/{channel_handle}")
        } else {
            format!("https://www.youtube.com/channel/{channel_id}")
        }
    } else {
        blob.channel_url
    };

    Ok(ChannelDnaProfile {
        channel_id,
        channel_handle,
        channel_title,
        channel_url,
        channel_published_at: blob.channel_published_at,
        is_self_channel: is_self_int != 0,
        subs: u64::try_from(subs_i64.max(0)).unwrap_or(0),
        video_count: blob.video_count,
        sample_count: usize::try_from(sample_i64.max(0)).unwrap_or(0),
        median_views: u64::try_from(median_i64.max(0)).unwrap_or(0),
        contrast: blob.contrast,
        series_clusters,
        inflection_video_id,
        inflection: blob.inflection,
        recent_uploads,
        last_synced_unix,
        updated_at_unix,
    })
}

/// Inserts or updates a Creator Lab `ChannelDnaProfile`.
/// If `profile.is_self_channel` is `true`, clears `is_self_channel` on all other rows atomically
/// so at most one channel is bound as `My Channel`.
pub fn upsert_channel_dna_profile(
    conn: &Connection,
    profile: &ChannelDnaProfile,
) -> StorageResult<()> {
    let cid = profile.channel_id.trim();
    if cid.is_empty() {
        return Err(StorageError::Validation(
            "Channel DNA profile channel_id must not be empty".to_owned(),
        ));
    }

    let blob = PersistedContrastBlob {
        contrast: profile.contrast.clone(),
        channel_url: profile.channel_url.clone(),
        channel_published_at: profile.channel_published_at.clone(),
        video_count: profile.video_count,
        inflection: profile.inflection.clone(),
    };
    let contrast_json = serde_json::to_string(&blob)?;
    let series_json = serde_json::to_string(&profile.series_clusters)?;
    let uploads_json = serde_json::to_string(&profile.recent_uploads)?;
    let now_unix = Utc::now().timestamp();
    let last_synced = if profile.last_synced_unix > 0 {
        profile.last_synced_unix
    } else {
        now_unix
    };
    let updated_at = if profile.updated_at_unix > 0 {
        profile.updated_at_unix
    } else {
        now_unix
    };

    let tx = conn.unchecked_transaction()?;
    if profile.is_self_channel {
        tx.execute(
            "UPDATE channel_dna_profiles SET is_self_channel = 0 WHERE channel_id != ?1",
            params![cid],
        )?;
    }

    tx.execute(
        "INSERT INTO channel_dna_profiles (
            channel_id, channel_handle, channel_title, is_self_channel,
            subs, sample_count, median_views,
            contrast_json, series_clusters, inflection_video_id, recent_uploads_json,
            last_synced_unix, updated_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(channel_id) DO UPDATE SET
            channel_handle = excluded.channel_handle,
            channel_title = excluded.channel_title,
            is_self_channel = excluded.is_self_channel,
            subs = excluded.subs,
            sample_count = excluded.sample_count,
            median_views = excluded.median_views,
            contrast_json = excluded.contrast_json,
            series_clusters = excluded.series_clusters,
            inflection_video_id = excluded.inflection_video_id,
            recent_uploads_json = excluded.recent_uploads_json,
            last_synced_unix = excluded.last_synced_unix,
            updated_at_unix = excluded.updated_at_unix",
        params![
            cid,
            profile.channel_handle,
            profile.channel_title,
            i64::from(profile.is_self_channel),
            i64::try_from(profile.subs).unwrap_or(i64::MAX),
            i64::try_from(profile.sample_count).unwrap_or(i64::MAX),
            i64::try_from(profile.median_views).unwrap_or(i64::MAX),
            contrast_json,
            series_json,
            profile.inflection_video_id,
            uploads_json,
            last_synced,
            updated_at,
        ],
    )?;
    tx.commit()?;
    Ok(())
}

/// Loads a single cached Creator Lab profile by `channel_id`.
pub fn get_channel_dna_profile(
    conn: &Connection,
    channel_id: &str,
) -> StorageResult<Option<ChannelDnaProfile>> {
    let mut stmt = conn.prepare(
        "SELECT channel_id, channel_handle, channel_title, is_self_channel,
                subs, sample_count, median_views,
                contrast_json, series_clusters, inflection_video_id, recent_uploads_json,
                last_synced_unix, updated_at_unix
         FROM channel_dna_profiles
         WHERE channel_id = ?1",
    )?;
    let mut found = stmt
        .query_row(params![channel_id], map_channel_dna_row)
        .optional()?;
    if let Some(ref mut prof) = found {
        sync_bookmark_flags(conn, &mut prof.recent_uploads)?;
    }
    Ok(found)
}

/// Loads the user's bound `My Channel` Creator Lab profile (`is_self_channel = 1`), if any.
pub fn get_self_channel_dna_profile(conn: &Connection) -> StorageResult<Option<ChannelDnaProfile>> {
    let mut stmt = conn.prepare(
        "SELECT channel_id, channel_handle, channel_title, is_self_channel,
                subs, sample_count, median_views,
                contrast_json, series_clusters, inflection_video_id, recent_uploads_json,
                last_synced_unix, updated_at_unix
         FROM channel_dna_profiles
         WHERE is_self_channel = 1
         ORDER BY updated_at_unix DESC
         LIMIT 1",
    )?;
    let mut found = stmt.query_row([], map_channel_dna_row).optional()?;
    if let Some(ref mut prof) = found {
        sync_bookmark_flags(conn, &mut prof.recent_uploads)?;
    }
    Ok(found)
}

/// Updates which cached channel (or `None` to unbind) is flagged as `My Channel`.
pub fn set_self_channel_dna_flag(conn: &Connection, channel_id: Option<&str>) -> StorageResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("UPDATE channel_dna_profiles SET is_self_channel = 0", [])?;
    if let Some(cid) = channel_id
        && !cid.trim().is_empty()
    {
        tx.execute(
            "UPDATE channel_dna_profiles SET is_self_channel = 1 WHERE channel_id = ?1",
            params![cid.trim()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Lists all persisted Creator Lab channel profiles ordered by `is_self_channel DESC, updated_at_unix DESC`.
pub fn list_channel_dna_profiles(conn: &Connection) -> StorageResult<Vec<ChannelDnaProfile>> {
    let mut stmt = conn.prepare(
        "SELECT channel_id, channel_handle, channel_title, is_self_channel,
                subs, sample_count, median_views,
                contrast_json, series_clusters, inflection_video_id, recent_uploads_json,
                last_synced_unix, updated_at_unix
         FROM channel_dna_profiles
         ORDER BY is_self_channel DESC, updated_at_unix DESC, channel_id ASC",
    )?;
    let rows = stmt.query_map([], map_channel_dna_row)?;
    let mut out = Vec::new();
    for r in rows {
        let mut prof = r?;
        sync_bookmark_flags(conn, &mut prof.recent_uploads)?;
        out.push(prof);
    }
    Ok(out)
}

// ── Cmd+K Recent Lookups (`recent_lookups`) CRUD (Step 2.1) ──

/// Upserts a recent `Cmd+K` video, channel, or keyword lookup and prunes history beyond `max_keep`.
pub fn upsert_recent_lookup(
    conn: &Connection,
    entry: &RecentLookup,
    max_keep: usize,
) -> StorageResult<()> {
    let key = entry.lookup_key.trim();
    if key.is_empty() {
        return Err(StorageError::Validation(
            "Recent lookup key must not be empty".to_owned(),
        ));
    }
    let last_used = if entry.last_used_unix > 0 {
        entry.last_used_unix
    } else {
        Utc::now().timestamp()
    };
    let cap = i64::try_from(max_keep.max(1)).unwrap_or(20);

    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO recent_lookups (
            lookup_key, lookup_kind, target_value, display_label, meta_subtitle, last_used_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(lookup_key) DO UPDATE SET
            lookup_kind = excluded.lookup_kind,
            target_value = excluded.target_value,
            display_label = excluded.display_label,
            meta_subtitle = excluded.meta_subtitle,
            last_used_unix = excluded.last_used_unix",
        params![
            key,
            entry.lookup_kind.as_code(),
            entry.target_value,
            entry.display_label,
            entry.meta_subtitle,
            last_used,
        ],
    )?;
    tx.execute(
        "DELETE FROM recent_lookups
         WHERE lookup_key NOT IN (
             SELECT lookup_key FROM recent_lookups
             ORDER BY last_used_unix DESC, lookup_key ASC
             LIMIT ?1
         )",
        params![cap],
    )?;
    tx.commit()?;
    Ok(())
}

/// Lists recent `Cmd+K` lookups ordered newest-first (`last_used_unix DESC`).
pub fn list_recent_lookups(conn: &Connection, limit: usize) -> StorageResult<Vec<RecentLookup>> {
    let cap = i64::try_from(limit.max(1)).unwrap_or(20);
    let mut stmt = conn.prepare(
        "SELECT lookup_key, lookup_kind, target_value, display_label, meta_subtitle, last_used_unix
         FROM recent_lookups
         ORDER BY last_used_unix DESC, lookup_key ASC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![cap], |r| {
        let kind_raw: String = r.get(1)?;
        Ok(RecentLookup {
            lookup_key: r.get(0)?,
            lookup_kind: RecentLookupKind::from_code(&kind_raw),
            target_value: r.get(2)?,
            display_label: r.get(3)?,
            meta_subtitle: r.get(4)?,
            last_used_unix: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Deletes a single entry from `recent_lookups`.
pub fn delete_recent_lookup(conn: &Connection, lookup_key: &str) -> StorageResult<bool> {
    let removed = conn.execute(
        "DELETE FROM recent_lookups WHERE lookup_key = ?1",
        params![lookup_key],
    )?;
    Ok(removed > 0)
}

/// Clears all rows from `recent_lookups`.
pub fn clear_recent_lookups(conn: &Connection) -> StorageResult<usize> {
    let removed = conn.execute("DELETE FROM recent_lookups", [])?;
    Ok(removed)
}

// ── Single-Video Extended Forensics Cache (`video_forensics_ext`) CRUD (Step 2.2) ──

/// Persists or updates a video's lazy-loaded extended forensics bundle (`Most Replayed` heatmap,
/// Storyboard spec, optional `SponsorBlock` segments, offline `PacingTelemetry`, and production hints).
pub fn upsert_video_forensics_ext(conn: &Connection, ext: &VideoForensicsExt) -> StorageResult<()> {
    let vid = ext.video_id.trim();
    if vid.is_empty() {
        return Err(StorageError::Validation(
            "video_forensics_ext video_id must not be empty".to_owned(),
        ));
    }

    let chapters_json: Option<String> = if ext.chapters.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&ext.chapters)?)
    };
    let comment_insights_json: Option<String> = if ext.comment_insights.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&ext.comment_insights)?)
    };
    let heatmap_json: Option<String> = ext
        .heatmap
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let storyboard_json: Option<String> = ext
        .storyboard
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let sponsor_json: Option<String> = if ext.sponsor_segments.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&ext.sponsor_segments)?)
    };
    let pacing_json: Option<String> = ext.pacing.as_ref().map(serde_json::to_string).transpose()?;
    let hints_json: Option<String> = if ext.production_hints.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&ext.production_hints)?)
    };
    let fetched_at = if ext.fetched_at_unix > 0 {
        ext.fetched_at_unix
    } else {
        Utc::now().timestamp()
    };

    conn.execute(
        "INSERT INTO video_forensics_ext (
            video_id, chapters_json, comment_insights, heatmap_json,
            storyboard_spec, sponsor_segments, pacing_json, production_hints,
            fetched_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(video_id) DO UPDATE SET
            chapters_json = excluded.chapters_json,
            comment_insights = excluded.comment_insights,
            heatmap_json = excluded.heatmap_json,
            storyboard_spec = excluded.storyboard_spec,
            sponsor_segments = excluded.sponsor_segments,
            pacing_json = excluded.pacing_json,
            production_hints = excluded.production_hints,
            fetched_at_unix = excluded.fetched_at_unix",
        params![
            vid,
            chapters_json,
            comment_insights_json,
            heatmap_json,
            storyboard_json,
            sponsor_json,
            pacing_json,
            hints_json,
            fetched_at,
        ],
    )?;
    Ok(())
}

struct RawForensicsExtRow {
    chapters: Option<String>,
    comment_insights: Option<String>,
    heatmap: Option<String>,
    storyboard: Option<String>,
    sponsor_segments: Option<String>,
    pacing: Option<String>,
    production_hints: Option<String>,
    fetched_at_unix: i64,
}

/// Loads a cached `VideoForensicsExt` record from SQLite (`None` if never probed/saved).
pub fn get_video_forensics_ext(
    conn: &Connection,
    video_id: &str,
) -> StorageResult<Option<VideoForensicsExt>> {
    let row = conn
        .query_row(
            "SELECT chapters_json, comment_insights, heatmap_json,
                    storyboard_spec, sponsor_segments, pacing_json, production_hints,
                    fetched_at_unix
             FROM video_forensics_ext
             WHERE video_id = ?1",
            params![video_id],
            |r| {
                Ok(RawForensicsExtRow {
                    chapters: r.get(0)?,
                    comment_insights: r.get(1)?,
                    heatmap: r.get(2)?,
                    storyboard: r.get(3)?,
                    sponsor_segments: r.get(4)?,
                    pacing: r.get(5)?,
                    production_hints: r.get(6)?,
                    fetched_at_unix: r.get(7)?,
                })
            },
        )
        .optional()?;

    let Some(raw) = row else {
        return Ok(None);
    };

    let chapters: Vec<VideoChapter> = match raw.chapters {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(&text)?,
        _ => Vec::new(),
    };
    let comment_insights: CommentInsights = match raw.comment_insights {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(&text)?,
        _ => CommentInsights::default(),
    };
    let heatmap: Option<HeatmapCurve> = match raw.heatmap {
        Some(text) if !text.trim().is_empty() => Some(serde_json::from_str(&text)?),
        _ => None,
    };
    let storyboard: Option<StoryboardSpec> = match raw.storyboard {
        Some(text) if !text.trim().is_empty() => Some(serde_json::from_str(&text)?),
        _ => None,
    };
    let sponsor_segments: Vec<SponsorSegment> = match raw.sponsor_segments {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(&text)?,
        _ => Vec::new(),
    };
    let pacing: Option<PacingTelemetry> = match raw.pacing {
        Some(text) if !text.trim().is_empty() => Some(serde_json::from_str(&text)?),
        _ => None,
    };
    let production_hints: Vec<ProductionHintKind> = match raw.production_hints {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(&text)?,
        _ => Vec::new(),
    };

    Ok(Some(VideoForensicsExt {
        video_id: video_id.to_owned(),
        chapters,
        comment_insights,
        heatmap,
        storyboard,
        sponsor_segments,
        pacing,
        production_hints,
        fetched_at_unix: raw.fetched_at_unix,
    }))
}

/// Deletes a cached `video_forensics_ext` row. Returns `true` if a row existed and was deleted.
pub fn delete_video_forensics_ext(conn: &Connection, video_id: &str) -> StorageResult<bool> {
    let removed = conn.execute(
        "DELETE FROM video_forensics_ext WHERE video_id = ?1",
        params![video_id],
    )?;
    Ok(removed > 0)
}

// ── Single-Record Cache Lookups & Atomic Swipe Library (`swipe_atoms`, Step 2.3) ──

/// Persists or updates a single cached [`VideoOutlier`] in `saved_outliers`,
/// preserving any existing user `is_bookmarked` flag.
pub fn save_cached_outlier(conn: &Connection, outlier: &VideoOutlier) -> StorageResult<()> {
    let vid = outlier.video_id.trim();
    if vid.is_empty() {
        return Err(StorageError::Validation(
            "Cached outlier video_id must not be empty".to_owned(),
        ));
    }
    let payload_json = serde_json::to_string(outlier)?;
    let now_unix = Utc::now().timestamp();
    let bookmarked_int = i64::from(outlier.is_bookmarked);
    conn.execute(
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
            vid,
            outlier.channel_id,
            payload_json,
            bookmarked_int,
            outlier.pack_id,
            now_unix,
        ],
    )?;
    Ok(())
}

/// Loads a single cached [`VideoOutlier`] by `video_id` from `saved_outliers`,
/// falling back to any cached `channel_dna_profiles.recent_uploads_json` entry.
pub fn get_cached_outlier_by_id(
    conn: &Connection,
    video_id: &str,
) -> StorageResult<Option<Arc<VideoOutlier>>> {
    let clean_id = video_id.trim();
    if clean_id.is_empty() {
        return Ok(None);
    }

    let direct: Option<(String, i64)> = conn
        .query_row(
            "SELECT payload_json, is_bookmarked FROM saved_outliers WHERE video_id = ?1",
            params![clean_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((raw, bookmarked_int)) = direct {
        let mut parsed: VideoOutlier = serde_json::from_str(&raw)?;
        parsed.is_bookmarked = bookmarked_int != 0;
        return Ok(Some(Arc::new(parsed)));
    }

    // Fallback: search cached Creator Lab uploads so videos discovered via `channel` work offline too.
    let profiles = list_channel_dna_profiles(conn)?;
    for prof in profiles {
        if let Some(found) = prof
            .recent_uploads
            .into_iter()
            .find(|u| u.video_id == clean_id)
        {
            return Ok(Some(Arc::new(found)));
        }
    }
    Ok(None)
}

/// Finds a cached Creator Lab [`ChannelDnaProfile`] by exact `channel_id` or case-insensitive `@handle`.
pub fn find_channel_dna_profile_by_handle_or_id(
    conn: &Connection,
    raw_ref: &str,
) -> StorageResult<Option<ChannelDnaProfile>> {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if let Some(direct) = get_channel_dna_profile(conn, trimmed)? {
        return Ok(Some(direct));
    }

    let handle_norm = if trimmed.starts_with('@') {
        trimmed.to_ascii_lowercase()
    } else {
        format!("@{}", trimmed.to_ascii_lowercase())
    };
    let mut stmt = conn.prepare(
        "SELECT channel_id, channel_handle, channel_title, is_self_channel,
                subs, sample_count, median_views,
                contrast_json, series_clusters, inflection_video_id, recent_uploads_json,
                last_synced_unix, updated_at_unix
         FROM channel_dna_profiles
         WHERE LOWER(channel_handle) = ?1 OR LOWER(channel_id) = ?2
         LIMIT 1",
    )?;
    let mut found = stmt
        .query_row(
            params![handle_norm, trimmed.to_ascii_lowercase()],
            map_channel_dna_row,
        )
        .optional()?;
    if let Some(ref mut prof) = found {
        sync_bookmark_flags(conn, &mut prof.recent_uploads)?;
    }
    Ok(found)
}

/// Inserts or updates a reusable viral building block in `swipe_atoms`.
pub fn upsert_swipe_atom(conn: &Connection, atom: &SwipeAtom) -> StorageResult<()> {
    let id = atom.id.trim();
    if id.is_empty() {
        return Err(StorageError::Validation(
            "swipe_atoms id must not be empty".to_owned(),
        ));
    }
    let title = atom.title_or_template.trim();
    if title.is_empty() {
        return Err(StorageError::Validation(
            "swipe_atoms title_or_template must not be empty".to_owned(),
        ));
    }
    if contains_forbidden_emoji(title)
        || contains_forbidden_emoji(&atom.content_body)
        || contains_forbidden_emoji(&atom.takeaway_note)
        || atom.tags.iter().any(|t| contains_forbidden_emoji(t))
    {
        return Err(StorageError::Validation(
            "Unicode Emoji characters are prohibited by Zero-Emoji policy".to_owned(),
        ));
    }

    let platform = if atom.platform.trim().is_empty() {
        PLATFORM_YOUTUBE
    } else {
        atom.platform.trim()
    };
    let clean_tags: Vec<String> = atom
        .tags
        .iter()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect();
    let tags_json = serde_json::to_string(&clean_tags)?;
    let created_at = if atom.created_at_unix > 0 {
        atom.created_at_unix
    } else {
        Utc::now().timestamp()
    };

    conn.execute(
        "INSERT INTO swipe_atoms (
            id, platform, atom_kind, source_video_id, source_channel, niche_pack_id,
            start_sec, end_sec, title_or_template, content_body, takeaway_note,
            tags_json, outlier_multiplier, created_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT(id) DO UPDATE SET
            platform = excluded.platform,
            atom_kind = excluded.atom_kind,
            source_video_id = excluded.source_video_id,
            source_channel = excluded.source_channel,
            niche_pack_id = excluded.niche_pack_id,
            start_sec = excluded.start_sec,
            end_sec = excluded.end_sec,
            title_or_template = excluded.title_or_template,
            content_body = excluded.content_body,
            takeaway_note = excluded.takeaway_note,
            tags_json = excluded.tags_json,
            outlier_multiplier = excluded.outlier_multiplier,
            created_at_unix = excluded.created_at_unix",
        params![
            id,
            platform,
            atom.atom_kind.as_code(),
            atom.source_video_id,
            atom.source_channel,
            atom.niche_pack_id,
            atom.start_sec,
            atom.end_sec,
            title,
            atom.content_body,
            atom.takeaway_note.trim(),
            tags_json,
            atom.outlier_multiplier,
            created_at,
        ],
    )?;
    Ok(())
}

/// Deletes a single atom from `swipe_atoms`. Returns `true` if a row was removed.
pub fn delete_swipe_atom(conn: &Connection, id: &str) -> StorageResult<bool> {
    let removed = conn.execute("DELETE FROM swipe_atoms WHERE id = ?1", params![id])?;
    Ok(removed > 0)
}

fn matches_tag_filter(tags: &[String], needle: Option<&str>) -> bool {
    let Some(raw) = needle.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let lower = raw.to_lowercase();
    tags.iter().any(|t| t.to_lowercase() == lower)
}

fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    haystack.to_lowercase().contains(needle_lower)
}

/// Searches local `swipe_atoms` by optional `kind`, exact case-insensitive `tag`, and free-text `query`.
pub fn search_swipe_atoms(
    conn: &Connection,
    kind: Option<SwipeAtomKind>,
    tag: Option<&str>,
    query: Option<&str>,
    limit: usize,
) -> StorageResult<Vec<SwipeAtom>> {
    let cap = limit.max(1);
    let mut stmt = conn.prepare(
        "SELECT id, platform, atom_kind, source_video_id, source_channel, niche_pack_id,
                start_sec, end_sec, title_or_template, content_body, takeaway_note,
                tags_json, outlier_multiplier, created_at_unix
         FROM swipe_atoms
         WHERE (?1 IS NULL OR atom_kind = ?1)
         ORDER BY created_at_unix DESC, id ASC",
    )?;
    let kind_param: Option<&str> = kind.map(SwipeAtomKind::as_code);
    let rows = stmt.query_map(params![kind_param], |r| {
        let kind_raw: String = r.get(2)?;
        let tags_raw: String = r.get(11)?;
        let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
        Ok(SwipeAtom {
            id: r.get(0)?,
            platform: r.get(1)?,
            atom_kind: SwipeAtomKind::try_from_code(&kind_raw).unwrap_or(SwipeAtomKind::Hook),
            source_video_id: r.get(3)?,
            source_channel: r.get(4)?,
            niche_pack_id: r.get(5)?,
            start_sec: r.get(6)?,
            end_sec: r.get(7)?,
            title_or_template: r.get(8)?,
            content_body: r.get(9)?,
            takeaway_note: r.get(10)?,
            tags,
            outlier_multiplier: r.get(12)?,
            created_at_unix: r.get(13)?,
        })
    })?;

    let query_lower = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let mut results = Vec::new();
    for row in rows {
        let atom = row?;
        if !matches_tag_filter(&atom.tags, tag) {
            continue;
        }
        if let Some(ref q) = query_lower {
            let matched = contains_ci(&atom.title_or_template, q)
                || contains_ci(&atom.content_body, q)
                || contains_ci(&atom.takeaway_note, q)
                || atom
                    .source_video_id
                    .as_deref()
                    .is_some_and(|v| contains_ci(v, q))
                || atom
                    .source_channel
                    .as_deref()
                    .is_some_and(|c| contains_ci(c, q))
                || atom.tags.iter().any(|t| contains_ci(t, q));
            if !matched {
                continue;
            }
        }
        results.push(atom);
        if results.len() >= cap {
            break;
        }
    }
    Ok(results)
}

/// Searches local `video_study_notes` (enriched with cached `saved_outliers` metadata)
/// by optional workflow `status`, exact case-insensitive `tag`, and free-text `query`.
pub fn search_video_study_notes(
    conn: &Connection,
    status: Option<StudyWorkflowStatus>,
    tag: Option<&str>,
    query: Option<&str>,
    limit: usize,
) -> StorageResult<Vec<StudyNoteSearchHit>> {
    let cap = limit.max(1);
    let mut stmt = conn.prepare(
        "SELECT n.video_id, n.workflow_status, n.takeaway_note, n.tags_json, n.updated_at_unix,
                o.payload_json
         FROM video_study_notes n
         LEFT JOIN saved_outliers o ON o.video_id = n.video_id
         WHERE (?1 IS NULL OR n.workflow_status = ?1)
         ORDER BY n.updated_at_unix DESC, n.video_id ASC",
    )?;
    let status_param: Option<&str> = status.map(StudyWorkflowStatus::as_code);
    let rows = stmt.query_map(params![status_param], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    })?;

    let query_lower = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let mut hits = Vec::new();
    for row in rows {
        let (video_id, status_raw, takeaway_note, tags_raw, updated_at_unix, payload_opt) = row?;
        let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
        if !matches_tag_filter(&tags, tag) {
            continue;
        }

        let outlier_opt: Option<VideoOutlier> = payload_opt
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok());
        let hit = StudyNoteSearchHit {
            platform: PLATFORM_YOUTUBE.to_owned(),
            video_id,
            workflow_status: StudyWorkflowStatus::from_code(&status_raw),
            takeaway_note,
            tags,
            updated_at_unix,
            video_title: outlier_opt.as_ref().map(|o| o.title.clone()),
            channel_title: outlier_opt.as_ref().map(|o| o.channel_title.clone()),
            channel_handle: outlier_opt.as_ref().map(|o| o.channel_handle.clone()),
            url: outlier_opt.as_ref().map(|o| o.url.clone()),
            outlier_multiplier: outlier_opt.as_ref().map(|o| o.outlier_multiplier),
            views: outlier_opt.as_ref().map(|o| o.views),
        };

        if let Some(ref q) = query_lower {
            let matched = contains_ci(&hit.video_id, q)
                || contains_ci(&hit.takeaway_note, q)
                || hit.tags.iter().any(|t| contains_ci(t, q))
                || hit
                    .video_title
                    .as_deref()
                    .is_some_and(|t| contains_ci(t, q))
                || hit
                    .channel_title
                    .as_deref()
                    .is_some_and(|c| contains_ci(c, q))
                || hit
                    .channel_handle
                    .as_deref()
                    .is_some_and(|h| contains_ci(h, q));
            if !matched {
                continue;
            }
        }

        hits.push(hit);
        if hits.len() >= cap {
            break;
        }
    }
    Ok(hits)
}
