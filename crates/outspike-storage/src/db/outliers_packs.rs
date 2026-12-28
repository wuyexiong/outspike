//! Niche Packs (`niche_packs`), dual-pool saved outlier snapshots & bookmarks (`saved_outliers`),
//! and transient scan cache clearing.

mod packs_crud;

pub use self::packs_crud::{
    delete_custom_niche_pack, get_niche_pack, list_niche_packs, reset_builtin_niche_packs,
    reset_single_builtin_niche_pack, seed_builtin_niche_packs, set_niche_pack_pinned,
    update_builtin_niche_pack_config, upsert_custom_niche_pack,
};

use super::{
    PACK_RESULT_CACHE_PREFIX, begin_immediate_tx, now_unix, pt_date_and_seconds_until_reset,
};
use crate::{StorageError, StorageResult};
use chrono::{DateTime, Utc};
use outspike_core::models::{QuotaSpendEntry, RadarMode, VideoOutlier};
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

// -- Pack Scan Snapshot Commits & Dual-Pool Saved Outliers (`saved_outliers`) --

fn is_non_discovery_pack_tag(tag: &str) -> bool {
    let t = tag.trim();
    t.is_empty()
        || t == "direct_inspect"
        || t.starts_with("channel:")
        || t.starts_with("watchlist_")
        || t.starts_with("creator_lab:")
        || t.starts_with("direct_lookup")
}

fn prepare_outlier_payload_preserving_discovery(
    conn: &Connection,
    incoming: &VideoOutlier,
    incoming_last_pack_id: &str,
    preserve_existing_discovery: bool,
) -> StorageResult<(String, String)> {
    if !preserve_existing_discovery {
        return Ok((
            serde_json::to_string(incoming)?,
            incoming_last_pack_id.to_owned(),
        ));
    }

    let existing_row: Option<(String, Option<String>, i64, i64)> = {
        let mut sel = conn.prepare_cached(
            "SELECT payload_json, last_pack_id, in_outlier_pool, in_fresh_pool
             FROM saved_outliers WHERE video_id = ?1",
        )?;
        sel.query_row(params![incoming.video_id.trim()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?
    };

    let Some((raw_json, prev_last_pack, in_out, in_fresh)) = existing_row else {
        return Ok((
            serde_json::to_string(incoming)?,
            incoming_last_pack_id.to_owned(),
        ));
    };

    let Ok(existing) = serde_json::from_str::<VideoOutlier>(&raw_json) else {
        return Ok((
            serde_json::to_string(incoming)?,
            incoming_last_pack_id.to_owned(),
        ));
    };

    let has_discovery_membership =
        in_out != 0 || in_fresh != 0 || !is_non_discovery_pack_tag(&existing.pack_id);
    if !has_discovery_membership {
        return Ok((
            serde_json::to_string(incoming)?,
            incoming_last_pack_id.to_owned(),
        ));
    }

    let mut merged = incoming.clone();
    if !is_non_discovery_pack_tag(&existing.pack_id) {
        merged.pack_id = existing.pack_id;
        merged.lane_label = existing.lane_label;
        merged.matched_query = existing.matched_query;
        merged.source_mode = existing.source_mode;
    }
    if merged.subs == 0 && existing.subs > 0 {
        merged.subs = existing.subs;
        merged.views_to_subs =
            outspike_core::scoring::round2(merged.views as f64 / merged.subs as f64);
    }
    if merged.channel_video_count == 0 && existing.channel_video_count > 0 {
        merged.channel_video_count = existing.channel_video_count;
    }
    if existing.recent_uploads.len() > merged.recent_uploads.len() && existing.median_views > 0 {
        merged.median_views = existing.median_views;
        merged.recent_longform_count = existing.recent_longform_count;
        merged.recent_uploads = existing.recent_uploads;
        merged.is_consistent_winner = existing.is_consistent_winner;
        merged.outlier_multiplier = outspike_core::scoring::round2(
            merged.views as f64 / merged.median_views.max(100) as f64,
        );
        let ref_utc = outspike_core::scoring::derive_snapshot_reference_utc(
            &merged.published_at,
            merged.effective_age_hours(),
        )
        .unwrap_or_else(Utc::now);
        let cand_vph = if merged.views == 0 {
            0.0
        } else {
            merged.views as f64
                / merged
                    .effective_age_hours()
                    .max(outspike_core::scoring::MIN_VELOCITY_AGE_HOURS)
        };
        merged.velocity_multiplier = outspike_core::scoring::compute_velocity_multiplier(
            &merged.video_id,
            cand_vph,
            &merged.recent_uploads,
            180,
            ref_utc,
            merged.outlier_multiplier,
        );
    }
    let recomputed_eff =
        outspike_core::scoring::round2(merged.outlier_multiplier.max(merged.views_to_subs * 1.15));
    if recomputed_eff > 0.0 {
        merged.effective_outlier_score = recomputed_eff;
        merged.teardown_priority_score =
            if merged.content_style == outspike_core::models::ContentStyle::Teardown {
                outspike_core::scoring::round2(recomputed_eff * 1.15)
            } else {
                recomputed_eff
            };
    }

    let resolved_last_pack = prev_last_pack
        .filter(|lp| !is_non_discovery_pack_tag(lp))
        .unwrap_or_else(|| incoming_last_pack_id.to_owned());

    Ok((serde_json::to_string(&merged)?, resolved_last_pack))
}

fn commit_results_with_pools_at(
    conn: &Connection,
    pack_id: &str,
    pools: CachedOutlierPools,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
    now_utc: DateTime<Utc>,
) -> StorageResult<()> {
    let now_unix = now_utc.timestamp();
    let tx = begin_immediate_tx(conn)?;

    {
        let mut quota_stmt = tx.prepare_cached(
            "INSERT INTO quota_ledger (pt_date, endpoint, units, created_at_unix)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for entry in spent_entries {
            if entry.units == 0 || entry.persisted {
                continue;
            }
            let entry_dt = DateTime::from_timestamp(entry.created_at_unix, 0).unwrap_or(now_utc);
            let (pt_date, _) = pt_date_and_seconds_until_reset(entry_dt);
            quota_stmt.execute(params![
                pt_date,
                entry.endpoint,
                i64::from(entry.units),
                entry.created_at_unix
            ])?;
        }
    }

    let plain_vec: Vec<&VideoOutlier> = outliers.iter().map(Arc::as_ref).collect();
    let pack_cache_json = serde_json::to_string(&plain_vec)?;
    let cache_key = format!("{PACK_RESULT_CACHE_PREFIX}{pack_id}");
    {
        let mut cache_stmt = tx.prepare_cached(
            "INSERT INTO api_cache (cache_key, endpoint, response_json, fetched_at_unix)
             VALUES (?1, 'pack_outliers', ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET
                response_json = excluded.response_json,
                fetched_at_unix = excluded.fetched_at_unix",
        )?;
        cache_stmt.execute(params![cache_key, pack_cache_json, now_unix])?;
    }

    let in_outlier_int = i64::from(pools.in_outlier_pool);
    let in_fresh_int = i64::from(pools.in_fresh_pool);
    let preserve_discovery = pools == CachedOutlierPools::NONE;

    for item in outliers {
        let (payload_json, resolved_last_pack) =
            prepare_outlier_payload_preserving_discovery(&tx, item, pack_id, preserve_discovery)?;
        let bookmarked_int = i64::from(item.is_bookmarked);
        let mut upsert_stmt = tx.prepare_cached(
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
        )?;
        upsert_stmt.execute(params![
            item.video_id,
            item.channel_id,
            payload_json,
            bookmarked_int,
            resolved_last_pack,
            in_outlier_int,
            in_fresh_int,
            now_unix,
        ])?;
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
    let sql = match mode {
        RadarMode::Outlier => {
            "SELECT payload_json, is_bookmarked FROM saved_outliers
             WHERE in_outlier_pool = 1 ORDER BY updated_at_unix DESC, video_id ASC"
        }
        RadarMode::FreshBreakout => {
            "SELECT payload_json, is_bookmarked FROM saved_outliers
             WHERE in_fresh_pool = 1 ORDER BY updated_at_unix DESC, video_id ASC"
        }
    };
    let mut stmt = conn.prepare(sql)?;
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

/// Lists all locally persisted videos across all pools and bookmarks ordered by `updated_at_unix DESC`.
pub fn list_all_cached_outliers(conn: &Connection) -> StorageResult<Vec<Arc<VideoOutlier>>> {
    let entries = list_persisted_outlier_entries(conn)?;
    Ok(entries.into_iter().map(|e| e.outlier).collect())
}

/// Lists cached outliers belonging to a specific set of `channel_id`s (or `@handle` stubs) via
/// `idx_saved_outliers_channel` (with handle fallback for unresolved `@handle` watchlist entries).
pub fn list_cached_outliers_for_channels(
    conn: &Connection,
    channel_ids: &[String],
) -> StorageResult<Vec<Arc<VideoOutlier>>> {
    fn map_saved_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(String, i64)> {
        Ok((r.get(0)?, r.get(1)?))
    }

    if channel_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut id_stmt = conn.prepare_cached(
        "SELECT payload_json, is_bookmarked FROM saved_outliers
         WHERE channel_id = ?1
         ORDER BY updated_at_unix DESC, video_id ASC",
    )?;
    let mut handle_stmt = conn.prepare_cached(
        "SELECT payload_json, is_bookmarked FROM saved_outliers
         WHERE LOWER(json_extract(payload_json, '$.channel_handle')) = ?1
         ORDER BY updated_at_unix DESC, video_id ASC",
    )?;

    let mut list = Vec::new();
    let mut seen_channel_keys = std::collections::HashSet::with_capacity(channel_ids.len());
    let mut seen_video_ids = std::collections::HashSet::new();
    for raw_cid in channel_ids {
        let cid = raw_cid.trim();
        if cid.is_empty() || !seen_channel_keys.insert(cid.to_ascii_lowercase()) {
            continue;
        }
        let rows = if cid.starts_with('@') {
            handle_stmt.query_map(params![cid.to_ascii_lowercase()], map_saved_row)?
        } else {
            id_stmt.query_map(params![cid], map_saved_row)?
        };
        for r in rows {
            let (raw, bookmarked_int) = r?;
            let mut parsed: VideoOutlier = serde_json::from_str(&raw)?;
            parsed.is_bookmarked = bookmarked_int != 0;
            if seen_video_ids.insert(parsed.video_id.clone()) {
                list.push(Arc::new(parsed));
            }
        }
    }
    Ok(list)
}

/// Clears non-bookmarked scan history from `saved_outliers` alongside `api_cache` while preserving user bookmarks
/// (resetting pool membership flags on preserved bookmarks so discovery pools start fresh).
pub fn clear_transient_scan_cache(conn: &Connection) -> StorageResult<usize> {
    let tx = begin_immediate_tx(conn)?;
    let removed_api = tx.execute("DELETE FROM api_cache", [])?;
    let removed_unbookmarked =
        tx.execute("DELETE FROM saved_outliers WHERE is_bookmarked = 0", [])?;
    tx.execute(
        "UPDATE saved_outliers SET in_outlier_pool = 0, in_fresh_pool = 0 WHERE is_bookmarked = 1",
        [],
    )?;
    tx.commit()?;
    Ok(removed_api + removed_unbookmarked)
}

/// Persists or updates a single cached [`VideoOutlier`] in `saved_outliers`,
/// preserving any existing user `is_bookmarked` and discovery pool provenance/baselines.
pub fn save_cached_outlier(conn: &Connection, outlier: &VideoOutlier) -> StorageResult<()> {
    let vid = outlier.video_id.trim();
    if vid.is_empty() {
        return Err(StorageError::Validation(
            "Cached outlier video_id must not be empty".to_owned(),
        ));
    }
    let tx = begin_immediate_tx(conn)?;
    let preserve_discovery = is_non_discovery_pack_tag(&outlier.pack_id);
    let (payload_json, resolved_last_pack) = prepare_outlier_payload_preserving_discovery(
        &tx,
        outlier,
        &outlier.pack_id,
        preserve_discovery,
    )?;
    let now_ts = now_unix();
    let bookmarked_int = i64::from(outlier.is_bookmarked);
    tx.execute(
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
            resolved_last_pack,
            now_ts,
        ],
    )?;
    tx.commit()?;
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

    let needle = format!("\"video_id\":\"{clean_id}\"");
    let mut stmt = conn.prepare(
        "SELECT recent_uploads_json FROM channel_dna_profiles
         WHERE INSTR(recent_uploads_json, ?1) > 0",
    )?;
    let rows = stmt.query_map(params![needle], |r| r.get::<_, String>(0))?;
    for row in rows {
        let raw_uploads = row?;
        if let Ok(uploads) = serde_json::from_str::<Vec<VideoOutlier>>(&raw_uploads)
            && let Some(mut found) = uploads.into_iter().find(|u| u.video_id == clean_id)
        {
            found.is_bookmarked = is_outlier_bookmarked(conn, clean_id)?;
            return Ok(Some(Arc::new(found)));
        }
    }
    Ok(None)
}
