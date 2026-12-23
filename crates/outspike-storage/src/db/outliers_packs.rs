//! Niche Packs (`niche_packs`), saved outlier snapshots & bookmarks (`saved_outliers`),
//! and transient scan cache clearing.

use super::{
    PACK_RESULT_CACHE_PREFIX, clear_all_api_cache, list_channel_dna_profiles, now_unix,
    pt_date_and_seconds_until_reset,
};
use crate::{StorageError, StorageResult};
use chrono::{DateTime, Utc};
use outspike_core::{
    models::{NichePack, QuotaSpendEntry, VideoOutlier},
    niche_presets::{builtin_niche_packs, contains_forbidden_emoji},
};
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::Arc;

// -- Niche Packs (`niche_packs`) Seeding & CRUD --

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

// -- Pack Scan Snapshot Commits & Saved Outliers (`saved_outliers`) --

/// Atomically commits a scan's outlier list, 24h pack cache, and Pacific Time quota ledger entries.
pub fn commit_scan_results(
    conn: &Connection,
    pack_id: &str,
    outliers: &[Arc<VideoOutlier>],
    spent_entries: &[QuotaSpendEntry],
) -> StorageResult<()> {
    commit_scan_results_at(conn, pack_id, outliers, spent_entries, Utc::now())
}

/// Atomically commits a scan's outlier list, pack cache, and quota ledger entries at an explicit `now_utc`.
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
    let now_ts = now_unix();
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
    let now_ts = now_unix();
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
