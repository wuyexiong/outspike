//! Video study notes (`video_study_notes`) and atomic swipe library (`swipe_atoms`) CRUD & search.

use super::now_unix;
use crate::{StorageError, StorageResult};
use outspike_core::{
    briefing::StudyNoteSearchHit,
    models::{PLATFORM_YOUTUBE, StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, VideoStudyNote},
    niche_presets::contains_forbidden_emoji,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;

// -- Video Study Notes & Workflow Status (`video_study_notes`) CRUD --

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

    if outspike_core::niche_presets::contains_forbidden_emoji(clean_note)
        || clean_tags
            .iter()
            .any(|t| outspike_core::niche_presets::contains_forbidden_emoji(t))
    {
        return Err(StorageError::Validation(
            "Study note text or tags must not contain Unicode emoji (Zero-Emoji policy)".to_owned(),
        ));
    }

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
        now_unix()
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

/// Deletes a persisted study note for `video_id`. Returns `true` if a row was removed.
pub fn delete_video_study_note(conn: &Connection, video_id: &str) -> StorageResult<bool> {
    let removed = conn.execute(
        "DELETE FROM video_study_notes WHERE video_id = ?1",
        params![video_id],
    )?;
    Ok(removed > 0)
}

/// Fetches a single persisted [`VideoStudyNote`] by `video_id`.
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
    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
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

// -- Atomic Swipe Library (`swipe_atoms`) CRUD & Search (Step 2.3) --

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
        now_unix()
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
    outspike_core::scoring::contains_case_insensitive_fast(haystack, needle_lower)
}

fn map_swipe_atom_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SwipeAtom> {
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
    let query_lower = query.map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        if s.is_ascii() {
            s.to_ascii_lowercase()
        } else {
            s.to_lowercase()
        }
    });

    let mut stmt = if kind.is_some() {
        conn.prepare_cached(
            "SELECT id, platform, atom_kind, source_video_id, source_channel, niche_pack_id,
                    start_sec, end_sec, title_or_template, content_body, takeaway_note,
                    tags_json, outlier_multiplier, created_at_unix
             FROM swipe_atoms
             WHERE atom_kind = ?1
             ORDER BY created_at_unix DESC, id ASC",
        )?
    } else {
        conn.prepare_cached(
            "SELECT id, platform, atom_kind, source_video_id, source_channel, niche_pack_id,
                    start_sec, end_sec, title_or_template, content_body, takeaway_note,
                    tags_json, outlier_multiplier, created_at_unix
             FROM swipe_atoms
             ORDER BY created_at_unix DESC, id ASC",
        )?
    };

    let mut rows = if let Some(k) = kind {
        stmt.query(params![k.as_code()])?
    } else {
        stmt.query([])?
    };

    let mut results = Vec::new();
    while let Some(r) = rows.next()? {
        let atom = map_swipe_atom_row(r)?;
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

/// Searches local `video_study_notes` (enriched with cached `saved_outliers` scalar summary fields via
/// `json_extract` without deserializing full 5 KB descriptions or 15-upload arrays)
/// by optional workflow `status`, exact case-insensitive `tag`, and free-text `query`.
pub fn search_video_study_notes(
    conn: &Connection,
    status: Option<StudyWorkflowStatus>,
    tag: Option<&str>,
    query: Option<&str>,
    limit: usize,
) -> StorageResult<Vec<StudyNoteSearchHit>> {
    let cap = limit.max(1);
    let mut stmt = if status.is_some() {
        conn.prepare_cached(
            "SELECT n.video_id, n.workflow_status, n.takeaway_note, n.tags_json, n.updated_at_unix,
                    json_extract(o.payload_json, '$.title'),
                    json_extract(o.payload_json, '$.channel_title'),
                    json_extract(o.payload_json, '$.channel_handle'),
                    json_extract(o.payload_json, '$.url'),
                    json_extract(o.payload_json, '$.outlier_multiplier'),
                    json_extract(o.payload_json, '$.views')
             FROM video_study_notes n
             LEFT JOIN saved_outliers o ON o.video_id = n.video_id
             WHERE n.workflow_status = ?1
             ORDER BY n.updated_at_unix DESC, n.video_id ASC",
        )?
    } else {
        conn.prepare_cached(
            "SELECT n.video_id, n.workflow_status, n.takeaway_note, n.tags_json, n.updated_at_unix,
                    json_extract(o.payload_json, '$.title'),
                    json_extract(o.payload_json, '$.channel_title'),
                    json_extract(o.payload_json, '$.channel_handle'),
                    json_extract(o.payload_json, '$.url'),
                    json_extract(o.payload_json, '$.outlier_multiplier'),
                    json_extract(o.payload_json, '$.views')
             FROM video_study_notes n
             LEFT JOIN saved_outliers o ON o.video_id = n.video_id
             ORDER BY n.updated_at_unix DESC, n.video_id ASC",
        )?
    };

    let mut rows = if let Some(st) = status {
        stmt.query(params![st.as_code()])?
    } else {
        stmt.query([])?
    };

    let query_lower = query.map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        if s.is_ascii() {
            s.to_ascii_lowercase()
        } else {
            s.to_lowercase()
        }
    });
    let mut hits = Vec::new();
    while let Some(r) = rows.next()? {
        let tags_raw: String = r.get(3)?;
        let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
        if !matches_tag_filter(&tags, tag) {
            continue;
        }

        let video_id: String = r.get(0)?;
        let status_raw: String = r.get(1)?;
        let takeaway_note: String = r.get(2)?;
        let updated_at_unix: i64 = r.get(4)?;
        let video_title: Option<String> = r.get(5)?;
        let channel_title: Option<String> = r.get(6)?;
        let channel_handle: Option<String> = r.get(7)?;
        let url: Option<String> = r.get(8)?;
        let outlier_multiplier: Option<f64> = r.get(9)?;
        let views_i64: Option<i64> = r.get(10)?;
        let views = views_i64.and_then(|v| u64::try_from(v.max(0)).ok());

        if let Some(ref q) = query_lower {
            let matched = contains_ci(&video_id, q)
                || contains_ci(&takeaway_note, q)
                || tags.iter().any(|t| contains_ci(t, q))
                || video_title.as_deref().is_some_and(|t| contains_ci(t, q))
                || channel_title.as_deref().is_some_and(|c| contains_ci(c, q))
                || channel_handle.as_deref().is_some_and(|h| contains_ci(h, q));
            if !matched {
                continue;
            }
        }

        hits.push(StudyNoteSearchHit {
            platform: PLATFORM_YOUTUBE.to_owned(),
            video_id,
            workflow_status: StudyWorkflowStatus::from_code(&status_raw),
            takeaway_note,
            tags,
            updated_at_unix,
            video_title,
            channel_title,
            channel_handle,
            url,
            outlier_multiplier,
            views,
        });
        if hits.len() >= cap {
            break;
        }
    }
    Ok(hits)
}
