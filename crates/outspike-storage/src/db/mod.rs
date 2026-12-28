//! SQLite WAL schema, idempotent migrations, and domain persistence submodules.

mod cache_quota;
mod forensics_creator;
mod hidden_videos;
mod notes_swipes;
mod outliers_packs;
mod watchlist_db;

pub use rusqlite::Connection as DbConnection;

pub use cache_quota::{
    DEFAULT_CACHE_TTL_SECS, SqliteApiCache, clear_all_api_cache, get_api_cache, get_api_cache_at,
    list_pack_scan_cache_timestamps, load_cached_pack_outliers, load_cached_pack_outliers_at,
    pt_date_and_seconds_until_reset, purge_expired_api_cache, purge_stale_quota_ledger,
    put_api_cache, put_api_cache_at, read_pt_quota_at, read_today_pt_quota, record_quota_spend_at,
    record_quota_spend_entry_at,
};
pub use forensics_creator::{
    CachedTeardownRecord, DEFAULT_RECENT_LOOKUPS_LIMIT, clear_recent_lookups, delete_recent_lookup,
    delete_video_forensics_ext, find_channel_dna_profile_by_handle_or_id, get_channel_dna_profile,
    get_self_channel_dna_profile, get_video_forensics_ext, list_channel_dna_profiles,
    list_channel_dna_uploads_for_channels, list_recent_lookups, load_cached_teardown_record,
    load_teardown_materials, save_hot_comments, save_transcript, set_self_channel_dna_flag,
    upsert_channel_dna_profile, upsert_recent_lookup, upsert_video_forensics_ext,
};
pub use hidden_videos::{
    clear_hidden_videos, hide_video, is_video_hidden, list_hidden_video_ids, unhide_video,
    unhide_videos_batch,
};
pub use notes_swipes::{
    delete_swipe_atom, delete_video_study_note, get_video_study_note, list_all_video_study_notes,
    search_swipe_atoms, search_video_study_notes, upsert_swipe_atom, upsert_video_study_note,
};
pub use outliers_packs::{
    CachedOutlierPools, PersistedOutlierEntry, clear_transient_scan_cache,
    commit_non_discovery_results, commit_scan_results, commit_scan_results_at,
    commit_scan_results_for_mode, commit_scan_results_for_mode_at, delete_custom_niche_pack,
    get_cached_outlier_by_id, get_niche_pack, is_outlier_bookmarked, list_all_cached_outliers,
    list_bookmarked_outliers, list_cached_outliers_for_channels, list_cached_outliers_for_mode,
    list_niche_packs, list_persisted_outlier_entries, reset_builtin_niche_packs,
    reset_single_builtin_niche_pack, save_cached_outlier, seed_builtin_niche_packs,
    set_niche_pack_pinned, set_outlier_bookmarked, update_builtin_niche_pack_config,
    upsert_custom_niche_pack,
};
pub use watchlist_db::{
    apply_watchlist_batch_with_stub_cleanup, is_channel_watched, list_watched_channels,
    list_watched_channels_by_group, list_watchlist_groups, remove_watched_channel,
    remove_watched_channels_batch, rename_watchlist_group, sync_watched_channels_resolving_stubs,
    update_watched_channel_group, upsert_watched_channel, upsert_watched_channels_batch,
};

use crate::StorageResult;
use chrono::Utc;
use outspike_core::models::VideoOutlier;
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::{collections::HashSet, path::Path, sync::Arc};

pub(super) fn begin_immediate_tx(conn: &Connection) -> StorageResult<Transaction<'_>> {
    Ok(Transaction::new_unchecked(
        conn,
        TransactionBehavior::Immediate,
    )?)
}

pub(super) const PACK_RESULT_CACHE_PREFIX: &str = "pack_outliers:";

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS niche_packs (
    id                          TEXT PRIMARY KEY,
    name_en                     TEXT NOT NULL,
    name_zh                     TEXT NOT NULL,
    icon                        TEXT NOT NULL,
    queries_json                TEXT NOT NULL,
    disabled_queries_json       TEXT NOT NULL DEFAULT '[]',
    fresh_queries_json          TEXT NOT NULL DEFAULT '[]',
    disabled_fresh_queries_json TEXT NOT NULL DEFAULT '[]',
    default_lang                TEXT NOT NULL DEFAULT 'en',
    default_max_subs            INTEGER NOT NULL DEFAULT 50000,
    is_builtin                  INTEGER NOT NULL DEFAULT 0,
    is_pinned                   INTEGER NOT NULL DEFAULT 0,
    seeds_customized            INTEGER NOT NULL DEFAULT 0,
    sort_order                  INTEGER NOT NULL DEFAULT 100
);

CREATE TABLE IF NOT EXISTS api_cache (
    cache_key        TEXT PRIMARY KEY,
    endpoint         TEXT NOT NULL,
    response_json    TEXT NOT NULL,
    fetched_at_unix  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_api_cache_fetched ON api_cache(fetched_at_unix);
CREATE INDEX IF NOT EXISTS idx_api_cache_pack_ts ON api_cache(cache_key, fetched_at_unix)
    WHERE cache_key >= 'pack_outliers:' AND cache_key < 'pack_outliers;';

CREATE TABLE IF NOT EXISTS quota_ledger (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    pt_date          TEXT NOT NULL,
    endpoint         TEXT NOT NULL,
    units            INTEGER NOT NULL,
    created_at_unix  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quota_ledger_pt_date ON quota_ledger(pt_date, units);

CREATE TABLE IF NOT EXISTS saved_outliers (
    video_id         TEXT PRIMARY KEY,
    channel_id       TEXT NOT NULL,
    payload_json     TEXT NOT NULL,
    is_bookmarked    INTEGER NOT NULL DEFAULT 0,
    last_pack_id     TEXT,
    in_outlier_pool  INTEGER NOT NULL DEFAULT 1,
    in_fresh_pool    INTEGER NOT NULL DEFAULT 0,
    updated_at_unix  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_saved_outliers_bm_partial
    ON saved_outliers(updated_at_unix DESC, video_id ASC) WHERE is_bookmarked = 1;
CREATE INDEX IF NOT EXISTS idx_saved_outliers_pack
    ON saved_outliers(last_pack_id) WHERE is_bookmarked = 0;
CREATE INDEX IF NOT EXISTS idx_saved_outliers_channel ON saved_outliers(channel_id);
CREATE INDEX IF NOT EXISTS idx_saved_outliers_updated ON saved_outliers(updated_at_unix DESC);

CREATE TABLE IF NOT EXISTS watched_channels (
    channel_id       TEXT PRIMARY KEY,
    channel_title    TEXT NOT NULL,
    channel_handle   TEXT NOT NULL,
    subs             INTEGER NOT NULL,
    median_views     INTEGER NOT NULL,
    group_name       TEXT NOT NULL DEFAULT '',
    added_at_unix    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_watched_channels_added
    ON watched_channels(added_at_unix DESC, channel_id ASC);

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
CREATE INDEX IF NOT EXISTS idx_study_notes_updated ON video_study_notes(updated_at_unix DESC, video_id ASC);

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
CREATE INDEX IF NOT EXISTS idx_channel_dna_self
    ON channel_dna_profiles(is_self_channel DESC, updated_at_unix DESC, channel_id ASC);
CREATE INDEX IF NOT EXISTS idx_channel_dna_handle_lower
    ON channel_dna_profiles(LOWER(channel_handle));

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
CREATE INDEX IF NOT EXISTS idx_swipe_atoms_created ON swipe_atoms(created_at_unix DESC, id ASC);

CREATE TABLE IF NOT EXISTS hidden_videos (
    video_id            TEXT PRIMARY KEY,
    hidden_at_unix      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_hidden_videos_at ON hidden_videos(hidden_at_unix DESC);
";

/// Opens an on-disk SQLite connection with `WAL` concurrency pragmas, creates all 6 PRD tables,
/// and idempotently seeds the 9 built-in Niche Packs.
pub fn open_db(db_path: &Path) -> StorageResult<Connection> {
    if let Some(parent) = db_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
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

fn target_schema_user_version() -> i32 {
    use std::sync::OnceLock;
    static VERSION: OnceLock<i32> = OnceLock::new();
    *VERSION.get_or_init(|| {
        const SCHEMA_REV: u32 = 5;
        let mut hash: u32 = 0x811c_9dc5;
        for pack in outspike_core::niche_presets::builtin_niche_packs_slice() {
            for b in pack.id.bytes() {
                hash ^= u32::from(b);
                hash = hash.wrapping_mul(0x0100_0193);
            }
            for q in pack.queries.iter().chain(pack.fresh_queries.iter()) {
                for b in q.bytes() {
                    hash ^= u32::from(b);
                    hash = hash.wrapping_mul(0x0100_0193);
                }
            }
        }
        let fingerprint20 = (hash & 0x000F_FFFF).max(1);
        i32::try_from((SCHEMA_REV << 20) | fingerprint20).unwrap_or(1)
    })
}

fn expected_builtin_seed_jsons() -> &'static Vec<(String, String, String)> {
    use std::sync::OnceLock;
    static EXPECTED: OnceLock<Vec<(String, String, String)>> = OnceLock::new();
    EXPECTED.get_or_init(|| {
        outspike_core::niche_presets::builtin_niche_packs()
            .into_iter()
            .map(|p| {
                let q = serde_json::to_string(&p.queries).unwrap_or_else(|_| "[]".to_owned());
                let fq =
                    serde_json::to_string(&p.fresh_queries).unwrap_or_else(|_| "[]".to_owned());
                (p.id, q, fq)
            })
            .collect()
    })
}

/// Verifies all 9 built-in Niche Packs exist and that every uncustomized built-in pack's dual-track
/// seeds match current factory presets (preventing customizing `indie_saas` from masking drift in other packs).
fn builtin_seeds_in_sync(conn: &Connection) -> bool {
    use std::collections::HashMap;
    let expected = expected_builtin_seed_jsons();
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, queries_json, fresh_queries_json, seeds_customized
         FROM niche_packs
         WHERE is_builtin = 1",
    ) else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    }) else {
        return false;
    };

    let mut by_id: HashMap<String, (String, String, bool)> = HashMap::with_capacity(expected.len());
    for row in rows {
        let Ok((id, q, fq, cust)) = row else {
            return false;
        };
        by_id.insert(id, (q, fq, cust != 0));
    }

    expected.iter().all(|(id, exp_q, exp_fq)| {
        by_id
            .get(id)
            .is_some_and(|(q, fq, customized)| *customized || (q == exp_q && fq == exp_fq))
    })
}

fn connection_schema_ready(conn: &Connection, target_ver: i32) -> bool {
    let current_ver: i32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);
    if current_ver != target_ver {
        return false;
    }
    let has_core_tables: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('niche_packs', 'saved_outliers', 'hidden_videos')",
            [],
            |r| r.get::<_, i64>(0),
        )
        .is_ok_and(|cnt| cnt == 3);
    has_core_tables && builtin_seeds_in_sync(conn)
}

/// Applies `busy_timeout` BEFORE `journal_mode = WAL`, enables zero-copy `mmap_size` and in-memory
/// `temp_store`, and gates DDL, idempotent column migrations, and built-in pack seeding behind
/// `PRAGMA user_version` inside a single `BEGIN IMMEDIATE` transaction so subsequent `open_db()`
/// calls across GUI workers and CLI execute zero write transactions.
pub fn init_connection(conn: &Connection) -> StorageResult<()> {
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;",
    )?;
    // Apply persistent WAL mode separately so a readonly DB error does not abort per-connection pragmas.
    let _ = conn.execute_batch("PRAGMA journal_mode = WAL;");
    let _ = conn.execute_batch(
        "PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -8000;
         PRAGMA mmap_size = 67108864;",
    );

    let target_ver = target_schema_user_version();
    if connection_schema_ready(conn, target_ver) {
        return Ok(());
    }

    let tx = begin_immediate_tx(conn)?;
    if connection_schema_ready(&tx, target_ver) {
        return Ok(());
    }
    // Drop legacy low-selectivity index replaced by partial covering indexes in SCHEMA_REV 5.
    let _ = tx.execute_batch("DROP INDEX IF EXISTS idx_saved_outliers_bookmarked;");
    tx.execute_batch(SCHEMA_SQL)?;
    migrate_saved_outliers_pool_columns(&tx)?;
    migrate_niche_packs_disabled_queries_column(&tx)?;
    migrate_watched_channels_group_column(&tx)?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_saved_outliers_outlier_pool
             ON saved_outliers(updated_at_unix DESC, video_id ASC) WHERE in_outlier_pool = 1;
         CREATE INDEX IF NOT EXISTS idx_saved_outliers_fresh_pool
             ON saved_outliers(updated_at_unix DESC, video_id ASC) WHERE in_fresh_pool = 1;
         CREATE INDEX IF NOT EXISTS idx_watched_channels_group
             ON watched_channels(group_name, added_at_unix DESC);",
    )?;
    seed_builtin_niche_packs(&tx)?;
    tx.execute_batch(&format!("PRAGMA user_version = {target_ver};"))?;
    tx.commit()?;
    Ok(())
}

/// Idempotently migrates legacy `niche_packs` tables via `PRAGMA table_info` to ensure
/// `disabled_queries_json`, `fresh_queries_json`, `disabled_fresh_queries_json`, `is_pinned`,
/// and `seeds_customized` columns exist, backfilling default pinned packs once on legacy DBs.
pub fn migrate_niche_packs_disabled_queries_column(conn: &Connection) -> StorageResult<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(niche_packs)")?;
    let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut existing = HashSet::new();
    for col in columns {
        existing.insert(col?.to_ascii_lowercase());
    }
    drop(stmt);

    if !existing.contains("disabled_queries_json") {
        conn.execute(
            "ALTER TABLE niche_packs ADD COLUMN disabled_queries_json TEXT NOT NULL DEFAULT '[]'",
            [],
        )?;
    }
    if !existing.contains("fresh_queries_json") {
        conn.execute(
            "ALTER TABLE niche_packs ADD COLUMN fresh_queries_json TEXT NOT NULL DEFAULT '[]'",
            [],
        )?;
    }
    if !existing.contains("disabled_fresh_queries_json") {
        conn.execute(
            "ALTER TABLE niche_packs ADD COLUMN disabled_fresh_queries_json TEXT NOT NULL DEFAULT '[]'",
            [],
        )?;
    }
    if !existing.contains("seeds_customized") {
        conn.execute(
            "ALTER TABLE niche_packs ADD COLUMN seeds_customized INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    if !existing.contains("is_pinned") {
        conn.execute(
            "ALTER TABLE niche_packs ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
        // One-time upgrade backfill: pin the 3 core built-ins and all existing user custom packs.
        conn.execute(
            "UPDATE niche_packs
             SET is_pinned = 1
             WHERE is_builtin = 0
                OR id IN ('indie_saas', 'tech_ai', 'biz_finance')",
            [],
        )?;
    }
    Ok(())
}

/// Idempotently migrates legacy `saved_outliers` tables via `PRAGMA table_info` to ensure
/// `in_outlier_pool` and `in_fresh_pool` physical isolation flags exist, separating any prior
/// `:fresh:` or non-discovery `watchlist` / `creator_lab` rows out of the low-sub Outlier pool.
pub fn migrate_saved_outliers_pool_columns(conn: &Connection) -> StorageResult<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(saved_outliers)")?;
    let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut existing = HashSet::new();
    for col in columns {
        existing.insert(col?.to_ascii_lowercase());
    }
    drop(stmt);

    let added_outlier = !existing.contains("in_outlier_pool");
    let added_fresh = !existing.contains("in_fresh_pool");
    if added_outlier {
        conn.execute(
            "ALTER TABLE saved_outliers ADD COLUMN in_outlier_pool INTEGER NOT NULL DEFAULT 1",
            [],
        )?;
    }
    if added_fresh {
        conn.execute(
            "ALTER TABLE saved_outliers ADD COLUMN in_fresh_pool INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    if added_outlier || added_fresh {
        conn.execute(
            "UPDATE saved_outliers
             SET in_outlier_pool = 0, in_fresh_pool = 1
             WHERE last_pack_id LIKE '%:fresh:%'",
            [],
        )?;
        conn.execute(
            "UPDATE saved_outliers
             SET in_outlier_pool = 0, in_fresh_pool = 0
             WHERE last_pack_id IN ('watchlist_rss_fast_radar', 'watchlist_weekly_radar')
                OR last_pack_id LIKE 'creator_lab:%'
                OR last_pack_id LIKE 'direct_lookup%'",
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

/// Returns the current UTC timestamp in Unix epoch seconds.
pub(super) fn now_unix() -> i64 {
    Utc::now().timestamp()
}

pub(super) fn load_bookmarked_video_ids(conn: &Connection) -> StorageResult<HashSet<String>> {
    let mut stmt =
        conn.prepare_cached("SELECT video_id FROM saved_outliers WHERE is_bookmarked = 1")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut bookmarked_ids = HashSet::new();
    for r in rows {
        bookmarked_ids.insert(r?);
    }
    Ok(bookmarked_ids)
}

/// Hydrates `is_bookmarked` flags onto deserialized [`VideoOutlier`] items from `saved_outliers`.
pub(super) fn sync_bookmark_flags(
    conn: &Connection,
    outliers: &mut [VideoOutlier],
) -> StorageResult<()> {
    if outliers.is_empty() {
        return Ok(());
    }
    let bookmarked_ids = load_bookmarked_video_ids(conn)?;
    if bookmarked_ids.is_empty() {
        for item in outliers {
            item.is_bookmarked = false;
        }
        return Ok(());
    }
    for item in outliers {
        item.is_bookmarked = bookmarked_ids.contains(&item.video_id);
    }
    Ok(())
}

/// Hydrates `is_bookmarked` flags in-place onto `[Arc<VideoOutlier>]` using the partial covering
/// index `idx_saved_outliers_bm_partial` without re-reading or re-parsing `api_cache` JSON blobs.
pub fn sync_bookmark_flags_arcs(
    conn: &Connection,
    outliers: &mut [Arc<VideoOutlier>],
) -> StorageResult<()> {
    if outliers.is_empty() {
        return Ok(());
    }
    let bookmarked_ids = load_bookmarked_video_ids(conn)?;
    for slot in outliers {
        let wanted = bookmarked_ids.contains(&slot.video_id);
        if slot.is_bookmarked != wanted {
            Arc::make_mut(slot).is_bookmarked = wanted;
        }
    }
    Ok(())
}
