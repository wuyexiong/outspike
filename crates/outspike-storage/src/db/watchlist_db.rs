//! Watchlist (`watched_channels`) group CRUD, atomic batch merge, and `@handle` stub cleanup.

use crate::{StorageError, StorageResult};
use outspike_core::{models::WatchedChannel, niche_presets::contains_forbidden_emoji};
use rusqlite::{Connection, OptionalExtension, params};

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

/// Inserts or updates a single tracked Watchlist channel in `watched_channels`.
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

/// Removes a tracked channel from `watched_channels`. Returns `true` if a row was deleted.
pub fn remove_watched_channel(conn: &Connection, channel_id: &str) -> StorageResult<bool> {
    let removed = conn.execute(
        "DELETE FROM watched_channels WHERE channel_id = ?1",
        params![channel_id],
    )?;
    Ok(removed > 0)
}

/// Atomically deletes a batch of tracked Watchlist channels inside a single SQLite `SAVEPOINT`,
/// returning the exact count of deleted rows (`0` when `channel_ids` is empty).
///
/// Rolls back the entire savepoint if any entry in `channel_ids` is blank after trimming.
pub fn remove_watched_channels_batch(
    conn: &Connection,
    channel_ids: &[String],
) -> StorageResult<usize> {
    if channel_ids.is_empty() {
        return Ok(0);
    }
    conn.execute_batch("SAVEPOINT sp_watchlist_remove_batch;")?;
    let mut removed = 0usize;
    let res: StorageResult<()> = (|| {
        for raw_id in channel_ids {
            let clean_id = raw_id.trim();
            if clean_id.is_empty() {
                return Err(StorageError::Validation(
                    "Watched channel ID must not be empty".to_owned(),
                ));
            }
            removed += conn.execute(
                "DELETE FROM watched_channels WHERE channel_id = ?1",
                params![clean_id],
            )?;
        }
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("RELEASE SAVEPOINT sp_watchlist_remove_batch;")?;
            Ok(removed)
        }
        Err(err) => {
            let _ = conn.execute_batch(
                "ROLLBACK TO SAVEPOINT sp_watchlist_remove_batch; RELEASE SAVEPOINT sp_watchlist_remove_batch;",
            );
            Err(err)
        }
    }
}

/// Returns `true` if `channel_id` is currently tracked in `watched_channels`.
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

/// Lists all tracked Watchlist channels ordered by `added_at_unix DESC, channel_id ASC`.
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
