//! Niche Packs (`niche_packs`) seeding, factory restore, pinning, and custom pack CRUD.

use crate::{StorageError, StorageResult};
use outspike_core::{
    models::NichePack,
    niche_presets::{builtin_niche_packs, contains_forbidden_emoji, find_builtin_pack},
};
use rusqlite::{Connection, OptionalExtension, params};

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
    let tx = crate::db::begin_immediate_tx(conn)?;
    let packs = builtin_niche_packs();
    for pack in &packs {
        let queries_json = serde_json::to_string(&pack.queries)?;
        let fresh_queries_json = serde_json::to_string(&pack.fresh_queries)?;
        tx.execute(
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
    tx.commit()?;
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

/// Deletes a user-defined custom Niche Pack (`is_builtin = 0`) and purges its transient
/// scan cache snapshots and unbookmarked discovery outliers. Returns `true` if deleted.
pub fn delete_custom_niche_pack(conn: &Connection, pack_id: &str) -> StorageResult<bool> {
    conn.execute_batch("SAVEPOINT del_custom_pack;")?;
    let res: StorageResult<bool> = (|| {
        let deleted = conn.execute(
            "DELETE FROM niche_packs WHERE id = ?1 AND is_builtin = 0",
            params![pack_id],
        )?;
        if deleted > 0 {
            let exact_key = format!("pack_outliers:{pack_id}");
            let prefix_lo = format!("pack_outliers:{pack_id}:");
            let prefix_hi = format!("pack_outliers:{pack_id};");
            let raw_prefix_lo = format!("{pack_id}:");
            let raw_prefix_hi = format!("{pack_id};");
            conn.execute(
                "DELETE FROM api_cache
                 WHERE cache_key = ?1 OR (cache_key >= ?2 AND cache_key < ?3)",
                params![exact_key, prefix_lo, prefix_hi],
            )?;
            conn.execute(
                "DELETE FROM saved_outliers
                 WHERE is_bookmarked = 0
                   AND (last_pack_id = ?1
                        OR (last_pack_id >= ?2 AND last_pack_id < ?3)
                        OR last_pack_id = ?4
                        OR (last_pack_id >= ?5 AND last_pack_id < ?6))",
                params![
                    pack_id,
                    raw_prefix_lo,
                    raw_prefix_hi,
                    exact_key,
                    prefix_lo,
                    prefix_hi
                ],
            )?;
        }
        Ok(deleted > 0)
    })();
    match res {
        Ok(deleted) => {
            conn.execute_batch("RELEASE SAVEPOINT del_custom_pack;")?;
            Ok(deleted)
        }
        Err(err) => {
            let _ = conn.execute_batch(
                "ROLLBACK TO SAVEPOINT del_custom_pack; RELEASE SAVEPOINT del_custom_pack;",
            );
            Err(err)
        }
    }
}
