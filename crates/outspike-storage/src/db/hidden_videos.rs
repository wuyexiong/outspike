//! Persistent user-hidden video IDs (`hidden_videos`) that remain filtered across rescans and views.

use super::now_unix;
use crate::{StorageError, StorageResult};
use rusqlite::{Connection, OptionalExtension, params};

/// Marks `video_id` as hidden in `hidden_videos`. Returns `true` if newly hidden (`false` if already hidden).
pub fn hide_video(conn: &Connection, video_id: &str) -> StorageResult<bool> {
    let clean = video_id.trim();
    if clean.is_empty() {
        return Err(StorageError::Validation(
            "Hidden video_id must not be empty".to_owned(),
        ));
    }
    let inserted = conn.execute(
        "INSERT OR IGNORE INTO hidden_videos (video_id, hidden_at_unix)
         VALUES (?1, ?2)",
        params![clean, now_unix()],
    )?;
    Ok(inserted > 0)
}

/// Restores (un-hides) a single `video_id` from `hidden_videos`. Returns `true` if removed.
pub fn unhide_video(conn: &Connection, video_id: &str) -> StorageResult<bool> {
    let clean = video_id.trim();
    if clean.is_empty() {
        return Ok(false);
    }
    let deleted = conn.execute(
        "DELETE FROM hidden_videos WHERE video_id = ?1",
        params![clean],
    )?;
    Ok(deleted > 0)
}

/// Restores (un-hides) a batch of `video_ids` inside one transaction. Returns count removed.
pub fn unhide_videos_batch(conn: &Connection, video_ids: &[String]) -> StorageResult<usize> {
    if video_ids.is_empty() {
        return Ok(0);
    }
    let tx = super::begin_immediate_tx(conn)?;
    let mut removed = 0usize;
    {
        let mut stmt = tx.prepare_cached("DELETE FROM hidden_videos WHERE video_id = ?1")?;
        for raw in video_ids {
            let clean = raw.trim();
            if !clean.is_empty() {
                removed += stmt.execute(params![clean])?;
            }
        }
    }
    tx.commit()?;
    Ok(removed)
}

/// Lists all hidden `video_id`s ordered by `hidden_at_unix DESC, video_id ASC`.
pub fn list_hidden_video_ids(conn: &Connection) -> StorageResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT video_id FROM hidden_videos
         ORDER BY hidden_at_unix DESC, video_id ASC",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut ids = Vec::new();
    for r in rows {
        ids.push(r?);
    }
    Ok(ids)
}

/// Clears all entries from `hidden_videos` (Restore All Hidden). Returns count restored.
pub fn clear_hidden_videos(conn: &Connection) -> StorageResult<usize> {
    let deleted = conn.execute("DELETE FROM hidden_videos", [])?;
    Ok(deleted)
}

/// Returns `true` if `video_id` is currently in `hidden_videos`.
pub fn is_video_hidden(conn: &Connection, video_id: &str) -> StorageResult<bool> {
    let clean = video_id.trim();
    if clean.is_empty() {
        return Ok(false);
    }
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM hidden_videos WHERE video_id = ?1",
            params![clean],
            |r| r.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}
