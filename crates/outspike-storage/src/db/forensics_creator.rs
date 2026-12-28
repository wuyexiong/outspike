//! Teardown materials (`teardown_materials`), extended video forensics (`video_forensics_ext`),
//! Creator Lab channel DNA profiles (`channel_dna_profiles`), and recent lookups (`recent_lookups`).

use super::{now_unix, sync_bookmark_flags};
use crate::{StorageError, StorageResult};
use outspike_core::{
    creator_lab::{BreakoutInflection, ChannelCohortContrast, ChannelDnaProfile, SeriesCluster},
    forensics::{CommentInsights, VideoChapter},
    models::{
        HotComment, RecentLookup, RecentLookupKind, TeardownMaterials, TranscriptSegment,
        VideoOutlier,
    },
    retention::{
        HeatmapCurve, PacingTelemetry, ProductionHintKind, SponsorSegment, StoryboardSpec,
        VideoForensicsExt,
    },
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Default history cap for recent universal lookup entries (`recent_lookups`).
pub const DEFAULT_RECENT_LOOKUPS_LIMIT: usize = 20;

// -- Teardown Materials (`teardown_materials`) Offline Cache --

/// Saves hot comments into `teardown_materials`, preserving any previously cached transcript.
pub fn save_hot_comments(
    conn: &Connection,
    video_id: &str,
    comments: &[HotComment],
) -> StorageResult<()> {
    let comments_json = serde_json::to_string(comments)?;
    let now_ts = now_unix();
    conn.execute(
        "INSERT INTO teardown_materials (video_id, comments_json, transcript_json, fetched_at_unix)
         VALUES (?1, ?2, NULL, ?3)
         ON CONFLICT(video_id) DO UPDATE SET
            comments_json = excluded.comments_json,
            fetched_at_unix = excluded.fetched_at_unix",
        params![video_id, comments_json, now_ts],
    )?;
    Ok(())
}

/// Saves transcript segments into `teardown_materials`, preserving any previously cached comments.
pub fn save_transcript(
    conn: &Connection,
    video_id: &str,
    transcript: &[TranscriptSegment],
) -> StorageResult<()> {
    let transcript_json = serde_json::to_string(transcript)?;
    let now_ts = now_unix();
    conn.execute(
        "INSERT INTO teardown_materials (video_id, comments_json, transcript_json, fetched_at_unix)
         VALUES (?1, NULL, ?2, ?3)
         ON CONFLICT(video_id) DO UPDATE SET
            transcript_json = excluded.transcript_json,
            fetched_at_unix = excluded.fetched_at_unix",
        params![video_id, transcript_json, now_ts],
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

/// Loads raw cached comments/transcript column state for `video_id` from `teardown_materials`.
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

/// Loads combined [`TeardownMaterials`] for `video_id` from `teardown_materials`.
pub fn load_teardown_materials(
    conn: &Connection,
    video_id: &str,
) -> StorageResult<Option<TeardownMaterials>> {
    Ok(load_cached_teardown_record(conn, video_id)?.map(CachedTeardownRecord::into_materials))
}

// -- Creator Lab Channel DNA Profiles (`channel_dna_profiles`) CRUD (Step 2.1) --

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
    let now_ts = now_unix();
    let last_synced = if profile.last_synced_unix > 0 {
        profile.last_synced_unix
    } else {
        now_ts
    };
    let updated_at = if profile.updated_at_unix > 0 {
        profile.updated_at_unix
    } else {
        now_ts
    };

    let tx = super::begin_immediate_tx(conn)?;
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
    let tx = super::begin_immediate_tx(conn)?;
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
    let bookmarked_ids = super::load_bookmarked_video_ids(conn)?;
    let rows = stmt.query_map([], map_channel_dna_row)?;
    let mut out = Vec::new();
    for r in rows {
        let mut prof = r?;
        for item in &mut prof.recent_uploads {
            item.is_bookmarked = bookmarked_ids.contains(&item.video_id);
        }
        out.push(prof);
    }
    Ok(out)
}

/// Loads only `recent_uploads_json` for a specific set of `channel_id`s (or `@handle` stubs),
/// avoiding full-table `channel_dna_profiles` deserialization in `watchlist hot`.
pub fn list_channel_dna_uploads_for_channels(
    conn: &Connection,
    channel_ids: &[String],
) -> StorageResult<Vec<outspike_core::models::VideoOutlier>> {
    if channel_ids.is_empty() {
        return Ok(Vec::new());
    }
    let bookmarked_ids = super::load_bookmarked_video_ids(conn)?;
    let mut id_stmt = conn.prepare_cached(
        "SELECT recent_uploads_json FROM channel_dna_profiles WHERE channel_id = ?1",
    )?;
    let mut handle_stmt = conn.prepare_cached(
        "SELECT recent_uploads_json FROM channel_dna_profiles WHERE LOWER(channel_handle) = ?1",
    )?;
    let mut out = Vec::new();
    let mut seen_channel_keys = std::collections::HashSet::with_capacity(channel_ids.len());
    let mut seen_video_ids = std::collections::HashSet::new();
    for raw_cid in channel_ids {
        let cid = raw_cid.trim();
        if cid.is_empty() || !seen_channel_keys.insert(cid.to_ascii_lowercase()) {
            continue;
        }
        let maybe_raw = if cid.starts_with('@') {
            handle_stmt
                .query_row(params![cid.to_ascii_lowercase()], |r| r.get::<_, String>(0))
                .optional()?
        } else {
            id_stmt
                .query_row(params![cid], |r| r.get::<_, String>(0))
                .optional()?
        };
        if let Some(raw_uploads) = maybe_raw
            && let Ok(uploads) =
                serde_json::from_str::<Vec<outspike_core::models::VideoOutlier>>(&raw_uploads)
        {
            for mut item in uploads {
                if seen_video_ids.insert(item.video_id.clone()) {
                    item.is_bookmarked = bookmarked_ids.contains(&item.video_id);
                    out.push(item);
                }
            }
        }
    }
    Ok(out)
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
    let mut stmt = conn.prepare_cached(
        "SELECT channel_id, channel_handle, channel_title, is_self_channel,
                subs, sample_count, median_views,
                contrast_json, series_clusters, inflection_video_id, recent_uploads_json,
                last_synced_unix, updated_at_unix
         FROM channel_dna_profiles
         WHERE LOWER(channel_handle) = ?1
         LIMIT 1",
    )?;
    let mut found = stmt
        .query_row(params![handle_norm], map_channel_dna_row)
        .optional()?;
    if found.is_none() {
        let mut id_stmt = conn.prepare_cached(
            "SELECT channel_id, channel_handle, channel_title, is_self_channel,
                    subs, sample_count, median_views,
                    contrast_json, series_clusters, inflection_video_id, recent_uploads_json,
                    last_synced_unix, updated_at_unix
             FROM channel_dna_profiles
             WHERE channel_id = ?1 COLLATE NOCASE
             LIMIT 1",
        )?;
        found = id_stmt
            .query_row(params![trimmed], map_channel_dna_row)
            .optional()?;
    }
    if let Some(ref mut prof) = found {
        sync_bookmark_flags(conn, &mut prof.recent_uploads)?;
    }
    Ok(found)
}

// -- Universal Lookup History (`recent_lookups`) CRUD (Step 2.1) --

/// Upserts a recent universal video, channel, or keyword lookup and prunes history beyond `max_keep`.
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
        now_unix()
    };
    let cap = i64::try_from(max_keep.max(1)).unwrap_or(20);

    let tx = super::begin_immediate_tx(conn)?;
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

/// Lists recent lookups ordered newest-first (`last_used_unix DESC`).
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

// -- Single-Video Extended Forensics Cache (`video_forensics_ext`) CRUD (Step 2.2) --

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
        now_unix()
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
