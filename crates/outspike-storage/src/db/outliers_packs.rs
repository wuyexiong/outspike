//! Niche Packs (`niche_packs`), dual-pool saved outlier snapshots & bookmarks (`saved_outliers`),
//! and transient scan cache clearing.

use super::{
    PACK_RESULT_CACHE_PREFIX, clear_all_api_cache, list_channel_dna_profiles, now_unix,
    pt_date_and_seconds_until_reset,
};
use crate::{StorageError, StorageResult};
use chrono::{DateTime, Utc};
use outspike_core::{
    models::{NichePack, QuotaSpendEntry, RadarMode, VideoOutlier},
    niche_presets::{builtin_niche_packs, contains_forbidden_emoji, find_builtin_pack},
};
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::Arc;

/// Discovery pool membership flags persisted on `saved_outliers`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CachedOutlierPools {
    pub in_outlier_pool: bool,
    pub in_fresh_pool: bool,
}

impl CachedOutlierPools {
    pub const NONE: Self = Self {
        in_outlier_pool: false,
        in_fresh_pool: false,
    };
    pub const OUTLIER_ONLY: Self = Self {
        in_outlier_pool: true,
        in_fresh_pool: false,
    };
    pub const FRESH_ONLY: Self = Self {
        in_outlier_pool: false,
        in_fresh_pool: true,
    };

    pub const fn for_mode(mode: RadarMode) -> Self {
        match mode {
            RadarMode::Outlier => Self::OUTLIER_ONLY,
            RadarMode::FreshBreakout => Self::FRESH_ONLY,
        }
    }
}

/// Hydrated row from `saved_outliers` pairing the video record with its pool membership flags.
#[derive(Clone, Debug)]
pub struct PersistedOutlierEntry {
    pub outlier: Arc<VideoOutlier>,
    pub pools: CachedOutlierPools,
}

// -- Niche Packs (`niche_packs`) Seeding & CRUD --

const NICHE_PACK_SELECT_COLS: &str = "id, name_en, name_zh, icon, queries_json, disabled_queries_json, fresh_queries_json, disabled_fresh_queries_json, default_lang, default_max_subs, is_builtin, is_pinned, sort_order";

/// Idempotently seeds all 9 built-in Niche Packs (`INSERT OR IGNORE` preserves existing rows,
/// while syncing updated factory `queries_json` / `fresh_queries_json` when `seeds_customized = 0`).
pub fn seed_builtin_niche_packs(conn: &Connection) -> StorageResult<usize> {
    let packs = builtin_niche_packs();
    let mut inserted = 0usize;
    for pack in &packs {
        let queries_json = serde_json::to_string(&pack.queries)?;
        let fresh_queries_json = serde_json::to_string(&pack.fresh_queries)?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO niche_packs (
                id, name_en, name_zh, icon, queries_json, disabled_queries_json,
                fresh_queries_json, disabled_fresh_queries_json, default_lang,
                default_max_subs, is_builtin, is_pinned, seeds_customized, sort_order
             ) VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6, '[]', ?7, ?8, 1, ?9, 0, ?10)",
            params![
                pack.id,
                pack.name_en,
                pack.name_zh,
                pack.icon,
                queries_json,
                fresh_queries_json,
                pack.default_lang,
                i64::try_from(pack.default_max_subs).unwrap_or(50_000),
                i64::from(pack.is_pinned),
                pack.sort_order,
            ],
        )?;
        inserted += changed;
        if changed == 0 {
            conn.execute(
                "UPDATE niche_packs
                 SET queries_json = ?1,
                     fresh_queries_json = ?2
                 WHERE id = ?3
                   AND is_builtin = 1
                   AND seeds_customized = 0
                   AND (queries_json != ?1 OR fresh_queries_json != ?2)",
                params![queries_json, fresh_queries_json, pack.id],
            )?;
            // Also backfill legacy upgraded rows where fresh_queries_json is still empty '[]'.
            conn.execute(
                "UPDATE niche_packs
                 SET fresh_queries_json = ?1
                 WHERE id = ?2
                   AND is_builtin = 1
                   AND (fresh_queries_json = '[]' OR TRIM(fresh_queries_json) = '')",
                params![fresh_queries_json, pack.id],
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
        let fresh_queries_json = serde_json::to_string(&pack.fresh_queries)?;
        conn.execute(
            "INSERT OR REPLACE INTO niche_packs (
                id, name_en, name_zh, icon, queries_json, disabled_queries_json,
                fresh_queries_json, disabled_fresh_queries_json, default_lang,
                default_max_subs, is_builtin, is_pinned, seeds_customized, sort_order
             ) VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6, '[]', ?7, ?8, 1, ?9, 0, ?10)",
            params![
                pack.id,
                pack.name_en,
                pack.name_zh,
                pack.icon,
                queries_json,
                fresh_queries_json,
                pack.default_lang,
                i64::try_from(pack.default_max_subs).unwrap_or(50_000),
                i64::from(pack.is_pinned),
                pack.sort_order,
            ],
        )?;
    }
    Ok(())
}

/// Restores a single built-in Niche Pack's dual-track seeds, language, and subscriber cap back to
/// factory defaults while preserving its current `is_pinned` state.
pub fn reset_single_builtin_niche_pack(
    conn: &Connection,
    pack_id: &str,
) -> StorageResult<Option<NichePack>> {
    let Some(factory) = find_builtin_pack(pack_id.trim()) else {
        return Ok(None);
    };
    let current_pinned =
        get_niche_pack(conn, &factory.id)?.map_or(factory.is_pinned, |existing| existing.is_pinned);
    let queries_json = serde_json::to_string(&factory.queries)?;
    let fresh_queries_json = serde_json::to_string(&factory.fresh_queries)?;
    conn.execute(
        "UPDATE niche_packs
         SET queries_json = ?1,
             disabled_queries_json = '[]',
             fresh_queries_json = ?2,
             disabled_fresh_queries_json = '[]',
             default_lang = ?3,
             default_max_subs = ?4,
             is_pinned = ?5,
             seeds_customized = 0
         WHERE id = ?6 AND is_builtin = 1",
        params![
            queries_json,
            fresh_queries_json,
            factory.default_lang,
            i64::try_from(factory.default_max_subs).unwrap_or(50_000),
            i64::from(current_pinned),
            factory.id,
        ],
    )?;
    get_niche_pack(conn, &factory.id)
}

/// Updates `is_pinned` for any existing built-in or custom Niche Pack.
pub fn set_niche_pack_pinned(
    conn: &Connection,
    pack_id: &str,
    is_pinned: bool,
) -> StorageResult<bool> {
    let changed = conn.execute(
        "UPDATE niche_packs SET is_pinned = ?1 WHERE id = ?2",
        params![i64::from(is_pinned), pack_id.trim()],
    )?;
    Ok(changed > 0)
}

fn parse_json_string_vec(raw: &str, col_idx: usize) -> rusqlite::Result<Vec<String>> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col_idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn map_niche_pack_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<NichePack> {
    let queries_raw: String = row.get(4)?;
    let disabled_raw: String = row.get(5)?;
    let fresh_raw: String = row.get(6)?;
    let disabled_fresh_raw: String = row.get(7)?;
    let max_subs_i64: i64 = row.get(9)?;
    let is_builtin_int: i64 = row.get(10)?;
    let is_pinned_int: i64 = row.get(11)?;
    Ok(NichePack {
        id: row.get(0)?,
        name_en: row.get(1)?,
        name_zh: row.get(2)?,
        icon: row.get(3)?,
        queries: parse_json_string_vec(&queries_raw, 4)?,
        disabled_queries: parse_json_string_vec(&disabled_raw, 5)?,
        fresh_queries: parse_json_string_vec(&fresh_raw, 6)?,
        disabled_fresh_queries: parse_json_string_vec(&disabled_fresh_raw, 7)?,
        default_lang: row.get(8)?,
        default_max_subs: u64::try_from(max_subs_i64.max(0)).unwrap_or(50_000),
        is_builtin: is_builtin_int != 0,
        is_pinned: is_pinned_int != 0,
        sort_order: row.get(12)?,
    })
}

/// Lists all Niche Packs (built-in + custom) ordered by `(sort_order ASC, id ASC)`.
pub fn list_niche_packs(conn: &Connection) -> StorageResult<Vec<NichePack>> {
    let sql = format!(
        "SELECT {NICHE_PACK_SELECT_COLS}
         FROM niche_packs
         ORDER BY sort_order ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], map_niche_pack_row)?;
    let mut packs = Vec::new();
    for r in rows {
        packs.push(r?);
    }
    Ok(packs)
}

/// Fetches a single Niche Pack by ID.
pub fn get_niche_pack(conn: &Connection, pack_id: &str) -> StorageResult<Option<NichePack>> {
    let sql = format!(
        "SELECT {NICHE_PACK_SELECT_COLS}
         FROM niche_packs
         WHERE id = ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let found = stmt
        .query_row(params![pack_id], map_niche_pack_row)
        .optional()?;
    Ok(found)
}

struct SanitizedSeedTracks {
    queries: Vec<String>,
    disabled_queries: Vec<String>,
    fresh_queries: Vec<String>,
    disabled_fresh_queries: Vec<String>,
}

fn validate_and_sanitize_seed_tracks(pack: &NichePack) -> StorageResult<SanitizedSeedTracks> {
    if contains_forbidden_emoji(&pack.name_en)
        || contains_forbidden_emoji(&pack.name_zh)
        || contains_forbidden_emoji(&pack.icon)
        || pack.queries.iter().any(|q| contains_forbidden_emoji(q))
        || pack
            .disabled_queries
            .iter()
            .any(|q| contains_forbidden_emoji(q))
        || pack
            .fresh_queries
            .iter()
            .any(|q| contains_forbidden_emoji(q))
        || pack
            .disabled_fresh_queries
            .iter()
            .any(|q| contains_forbidden_emoji(q))
    {
        return Err(StorageError::Validation(
            "Unicode Emoji characters are prohibited by Zero-Emoji policy".to_owned(),
        ));
    }

    let queries: Vec<String> = pack
        .queries
        .iter()
        .map(|q| q.trim().to_owned())
        .filter(|q| !q.is_empty())
        .collect();
    if queries.is_empty() {
        return Err(StorageError::Validation(
            "Niche pack must contain at least one Outlier seed query".to_owned(),
        ));
    }

    let fresh_queries: Vec<String> = pack
        .fresh_queries
        .iter()
        .map(|q| q.trim().to_owned())
        .filter(|q| !q.is_empty())
        .collect();

    let mut clean_pack = pack.clone();
    clean_pack.queries.clone_from(&queries);
    clean_pack.fresh_queries.clone_from(&fresh_queries);
    let disabled_queries = clean_pack.sanitized_disabled_queries();
    let disabled_fresh_queries = clean_pack.sanitized_disabled_fresh_queries();

    Ok(SanitizedSeedTracks {
        queries,
        disabled_queries,
        fresh_queries,
        disabled_fresh_queries,
    })
}

/// Persists dual-track seed customizations, language, subscriber cap, and `is_pinned` on an
/// existing built-in Niche Pack (`is_builtin = 1`) while keeping its ID, names, icon, and sort order locked.
pub fn update_builtin_niche_pack_config(conn: &Connection, pack: &NichePack) -> StorageResult<()> {
    let id = pack.id.trim();
    let Some(existing) = get_niche_pack(conn, id)? else {
        return Err(StorageError::Validation(format!(
            "Built-in niche pack '{id}' not found"
        )));
    };
    if !existing.is_builtin {
        return Err(StorageError::Validation(format!(
            "Niche pack '{id}' is not a built-in pack"
        )));
    }
    let tracks = validate_and_sanitize_seed_tracks(pack)?;
    let lang = if pack.default_lang.trim().is_empty() {
        "en"
    } else {
        pack.default_lang.trim()
    };
    let queries_json = serde_json::to_string(&tracks.queries)?;
    let disabled_queries_json = serde_json::to_string(&tracks.disabled_queries)?;
    let fresh_queries_json = serde_json::to_string(&tracks.fresh_queries)?;
    let disabled_fresh_queries_json = serde_json::to_string(&tracks.disabled_fresh_queries)?;
    let customized = find_builtin_pack(id).is_none_or(|factory| {
        factory.queries != tracks.queries || factory.fresh_queries != tracks.fresh_queries
    });

    conn.execute(
        "UPDATE niche_packs
         SET queries_json = ?1,
             disabled_queries_json = ?2,
             fresh_queries_json = ?3,
             disabled_fresh_queries_json = ?4,
             default_lang = ?5,
             default_max_subs = ?6,
             is_pinned = ?7,
             seeds_customized = ?8
         WHERE id = ?9 AND is_builtin = 1",
        params![
            queries_json,
            disabled_queries_json,
            fresh_queries_json,
            disabled_fresh_queries_json,
            lang,
            i64::try_from(pack.default_max_subs).unwrap_or(50_000),
            i64::from(pack.is_pinned),
            i64::from(customized),
            id,
        ],
    )?;
    Ok(())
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
    let tracks = validate_and_sanitize_seed_tracks(pack)?;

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
    let queries_json = serde_json::to_string(&tracks.queries)?;
    let disabled_queries_json = serde_json::to_string(&tracks.disabled_queries)?;
    let fresh_queries_json = serde_json::to_string(&tracks.fresh_queries)?;
    let disabled_fresh_queries_json = serde_json::to_string(&tracks.disabled_fresh_queries)?;

    conn.execute(
        "INSERT INTO niche_packs (
            id, name_en, name_zh, icon, queries_json, disabled_queries_json,
            fresh_queries_json, disabled_fresh_queries_json, default_lang,
            default_max_subs, is_builtin, is_pinned, seeds_customized, sort_order
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11, 0, ?12)
         ON CONFLICT(id) DO UPDATE SET
            name_en = excluded.name_en,
            name_zh = excluded.name_zh,
            icon = excluded.icon,
            queries_json = excluded.queries_json,
            disabled_queries_json = excluded.disabled_queries_json,
            fresh_queries_json = excluded.fresh_queries_json,
            disabled_fresh_queries_json = excluded.disabled_fresh_queries_json,
            default_lang = excluded.default_lang,
            default_max_subs = excluded.default_max_subs,
            is_pinned = excluded.is_pinned,
            sort_order = excluded.sort_order
         WHERE niche_packs.is_builtin = 0",
        params![
            id,
            name_en,
            name_zh,
            icon,
            queries_json,
            disabled_queries_json,
            fresh_queries_json,
            disabled_fresh_queries_json,
            lang,
            i64::try_from(pack.default_max_subs).unwrap_or(50_000),
            i64::from(pack.is_pinned),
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

// -- Pack Scan Snapshot Commits & Dual-Pool Saved Outliers (`saved_outliers`) --

fn commit_results_with_pools_at(
    conn: &Connection,
    pack_id: &str,
    pools: CachedOutlierPools,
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

    let in_outlier_int = i64::from(pools.in_outlier_pool);
    let in_fresh_int = i64::from(pools.in_fresh_pool);

    for item in outliers {
        let payload_json = serde_json::to_string(item.as_ref())?;
        let bookmarked_int = i64::from(item.is_bookmarked);
        tx.execute(
            "INSERT INTO saved_outliers (
                video_id, channel_id, payload_json, is_bookmarked, last_pack_id,
                in_outlier_pool, in_fresh_pool, updated_at_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(video_id) DO UPDATE SET
                channel_id = excluded.channel_id,
                payload_json = excluded.payload_json,
                is_bookmarked = MAX(saved_outliers.is_bookmarked, excluded.is_bookmarked),
                last_pack_id = excluded.last_pack_id,
                in_outlier_pool = MAX(saved_outliers.in_outlier_pool, excluded.in_outlier_pool),
                in_fresh_pool = MAX(saved_outliers.in_fresh_pool, excluded.in_fresh_pool),
                updated_at_unix = excluded.updated_at_unix",
            params![
                item.video_id,
                item.channel_id,
                payload_json,
                bookmarked_int,
                pack_id,
                in_outlier_int,
                in_fresh_int,
                now_unix,
            ],
        )?;
    }

    tx.commit()?;
    Ok(())
}

/// Atomically commits a mode-scoped discovery scan's videos, pack cache, and Pacific Time quota ledger,
/// isolating `RadarMode::Outlier` (`in_outlier_pool = 1`) from `RadarMode::FreshBreakout` (`in_fresh_pool = 1`).
pub fn commit_scan_results_for_mode(
    conn: &Connection,
    pack_id: &str,
    mode: RadarMode,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
) -> StorageResult<()> {
    commit_scan_results_for_mode_at(conn, pack_id, mode, outliers, spent_entries, Utc::now())
}

/// Atomically commits a mode-scoped discovery scan at an explicit `now_utc`.
pub fn commit_scan_results_for_mode_at(
    conn: &Connection,
    pack_id: &str,
    mode: RadarMode,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
    now_utc: DateTime<Utc>,
) -> StorageResult<()> {
    commit_results_with_pools_at(
        conn,
        pack_id,
        CachedOutlierPools::for_mode(mode),
        outliers,
        spent_entries,
        now_utc,
    )
}

/// Commits non-discovery videos (Watchlist RSS/deep refresh, Creator Lab channel sync, or `Cmd+K`
/// direct video/channel inspect) without injecting them into either `OutlierScout` or `FreshBreakouts`.
pub fn commit_non_discovery_results(
    conn: &Connection,
    cache_key: &str,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
) -> StorageResult<()> {
    commit_results_with_pools_at(
        conn,
        cache_key,
        CachedOutlierPools::NONE,
        outliers,
        spent_entries,
        Utc::now(),
    )
}

/// Legacy wrapper delegating to [`commit_scan_results_at`] (auto-detects `:fresh:` keys, otherwise `RadarMode::Outlier`).
pub fn commit_scan_results(
    conn: &Connection,
    pack_id: &str,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
) -> StorageResult<()> {
    commit_scan_results_at(conn, pack_id, outliers, spent_entries, Utc::now())
}

/// Legacy timestamped wrapper delegating to [`commit_scan_results_for_mode_at`].
pub fn commit_scan_results_at(
    conn: &Connection,
    pack_id: &str,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
    now_utc: DateTime<Utc>,
) -> StorageResult<()> {
    let mode = if pack_id.contains(":fresh:") {
        RadarMode::FreshBreakout
    } else {
        RadarMode::Outlier
    };
    commit_scan_results_for_mode_at(conn, pack_id, mode, outliers, spent_entries, now_utc)
}

/// Bookmarks or un-bookmarks an outlier video in `saved_outliers` while preserving any existing pool flags.
pub fn set_outlier_bookmarked(
    conn: &Connection,
    outlier: &VideoOutlier,
    bookmarked: bool,
) -> StorageResult<()> {
    let mut updated = outlier.clone();
    updated.is_bookmarked = bookmarked;
    let payload_json = serde_json::to_string(&updated)?;
    let now_ts = now_unix();
    let flag = i64::from(bookmarked);

    conn.execute(
        "INSERT INTO saved_outliers (
            video_id, channel_id, payload_json, is_bookmarked, last_pack_id,
            in_outlier_pool, in_fresh_pool, updated_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, ?6)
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
            now_ts,
        ],
    )?;
    Ok(())
}

/// Returns `true` if `video_id` is currently bookmarked in `saved_outliers`.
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

/// Lists all locally persisted outlier entries together with their `in_outlier_pool` and
/// `in_fresh_pool` membership flags ordered by `updated_at_unix DESC`.
pub fn list_persisted_outlier_entries(
    conn: &Connection,
) -> StorageResult<Vec<PersistedOutlierEntry>> {
    let mut stmt = conn.prepare(
        "SELECT payload_json, is_bookmarked, in_outlier_pool, in_fresh_pool
         FROM saved_outliers
         ORDER BY updated_at_unix DESC, video_id ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut list = Vec::new();
    for r in rows {
        let (raw, bookmarked_int, outlier_int, fresh_int) = r?;
        let mut parsed: VideoOutlier = serde_json::from_str(&raw)?;
        parsed.is_bookmarked = bookmarked_int != 0;
        list.push(PersistedOutlierEntry {
            outlier: Arc::new(parsed),
            pools: CachedOutlierPools {
                in_outlier_pool: outlier_int != 0,
                in_fresh_pool: fresh_int != 0,
            },
        });
    }
    Ok(list)
}

/// Lists persisted videos belonging to a specific discovery `RadarMode` pool (`in_outlier_pool = 1`
/// or `in_fresh_pool = 1`), preventing cross-pool contamination in offline scans.
pub fn list_cached_outliers_for_mode(
    conn: &Connection,
    mode: RadarMode,
) -> StorageResult<Vec<Arc<VideoOutlier>>> {
    let entries = list_persisted_outlier_entries(conn)?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let keep = match mode {
                RadarMode::Outlier => entry.pools.in_outlier_pool,
                RadarMode::FreshBreakout => entry.pools.in_fresh_pool,
            };
            keep.then_some(entry.outlier)
        })
        .collect())
}

/// Lists all locally persisted videos across all pools and bookmarks ordered by `updated_at_unix DESC`.
pub fn list_all_cached_outliers(conn: &Connection) -> StorageResult<Vec<Arc<VideoOutlier>>> {
    let entries = list_persisted_outlier_entries(conn)?;
    Ok(entries.into_iter().map(|e| e.outlier).collect())
}

/// Clears non-bookmarked scan history from `saved_outliers` alongside `api_cache` while preserving user bookmarks
/// (resetting pool membership flags on preserved bookmarks so discovery pools start fresh).
pub fn clear_transient_scan_cache(conn: &Connection) -> StorageResult<usize> {
    let removed_api = clear_all_api_cache(conn)?;
    let removed_unbookmarked =
        conn.execute("DELETE FROM saved_outliers WHERE is_bookmarked = 0", [])?;
    conn.execute(
        "UPDATE saved_outliers SET in_outlier_pool = 0, in_fresh_pool = 0 WHERE is_bookmarked = 1",
        [],
    )?;
    Ok(removed_api + removed_unbookmarked)
}

/// Persists or updates a single cached [`VideoOutlier`] in `saved_outliers`,
/// preserving any existing user `is_bookmarked` and discovery pool flags.
pub fn save_cached_outlier(conn: &Connection, outlier: &VideoOutlier) -> StorageResult<()> {
    let vid = outlier.video_id.trim();
    if vid.is_empty() {
        return Err(StorageError::Validation(
            "Cached outlier video_id must not be empty".to_owned(),
        ));
    }
    let payload_json = serde_json::to_string(outlier)?;
    let now_ts = now_unix();
    let bookmarked_int = i64::from(outlier.is_bookmarked);
    conn.execute(
        "INSERT INTO saved_outliers (
            video_id, channel_id, payload_json, is_bookmarked, last_pack_id,
            in_outlier_pool, in_fresh_pool, updated_at_unix
         ) VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, ?6)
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
            now_ts,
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
