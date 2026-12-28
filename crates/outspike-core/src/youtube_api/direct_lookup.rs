use super::{
    client::{ApiCacheStore, YouTubeApiClient, YtChannelItem, YtVideoItem},
    funnel::{RawCandidateRecord, build_candidate_record_inner},
};
use crate::{
    CoreError, CoreResult,
    creator_lab::{ChannelDnaInput, ChannelDnaProfile, analyze_channel_dna},
    models::{ChannelRecentUpload, QuotaSpendEntry, SourceMode, VideoOutlier},
    scoring::{
        OutlierThresholds, classify_content_style, compute_velocity_multiplier,
        evaluate_outlier_metrics, parse_iso8601_duration, round2, sort_outliers,
    },
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};
use ureq::Agent;

// ── Step 1.3: Cmd+K Universal Input Parser & Direct Video / Channel Pipelines ──

/// Parsed intent of a `Cmd+K` / `Ctrl+K` quick-search submission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickSearchTarget {
    /// Direct YouTube video URL (`watch?v=`, `youtu.be/`, `/shorts/`, `/live/`, `/embed/`)
    /// or bare 11-character YouTube video ID.
    VideoId(String),
    /// Direct YouTube channel `@handle` or `youtube.com/@handle` URL.
    ChannelHandle(String),
    /// Direct YouTube channel ID (`UC...`) or `youtube.com/channel/UC...` URL.
    ChannelId(String),
    /// Normal keyword phrase for universal YouTube outlier blitz search.
    Keyword(String),
}

/// Target selector for direct channel upload scouting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelLookupRef {
    Handle(String),
    Id(String),
}

/// Result returned when scouting a specific creator channel by `@handle` or `channel_id`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelScoutResult {
    pub channel_id: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub channel_url: String,
    pub subs: u64,
    pub median_views: u64,
    pub outliers: Vec<Arc<VideoOutlier>>,
}

fn is_valid_youtube_video_id_chars(candidate: &str) -> bool {
    candidate.len() == 11
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_plausible_bare_video_id(candidate: &str) -> bool {
    if !is_valid_youtube_video_id_chars(candidate) {
        return false;
    }
    let has_digit = candidate.bytes().any(|b| b.is_ascii_digit());
    let has_symbol = candidate.bytes().any(|b| b == b'-' || b == b'_');
    let upper_count = candidate.bytes().filter(u8::is_ascii_uppercase).count();
    let lower_count = candidate.bytes().filter(u8::is_ascii_lowercase).count();

    // Reject plain 11-letter dictionary words ("programming", "DOCUMENTARY", "Documentary").
    if !has_digit && !has_symbol {
        if upper_count == 0 || lower_count == 0 {
            return false;
        }
        let first_is_upper = candidate.as_bytes()[0].is_ascii_uppercase();
        if upper_count == 1 && first_is_upper {
            return false;
        }
    }
    true
}

pub fn is_valid_channel_id(candidate: &str) -> bool {
    candidate.len() == 24
        && candidate.starts_with("UC")
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn clean_channel_handle(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_end_matches('/')
        .split(['?', '#', '/'])
        .next()?;
    let body = trimmed.strip_prefix('@')?;
    if !(2..=64).contains(&body.len()) {
        return None;
    }
    if !body
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return None;
    }
    Some(format!("@{body}"))
}

fn extract_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v.split('#').next().unwrap_or(v));
        }
    }
    None
}

fn parse_youtube_url_target(trimmed: &str) -> Option<QuickSearchTarget> {
    if trimmed.contains(char::is_whitespace) {
        return None;
    }
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);

    let (host_raw, rest) = without_scheme.split_once('/')?;
    let host = host_raw.to_ascii_lowercase();
    let is_short_host = matches!(host.as_str(), "youtu.be" | "www.youtu.be");
    let is_full_host = matches!(
        host.as_str(),
        "youtube.com"
            | "www.youtube.com"
            | "m.youtube.com"
            | "music.youtube.com"
            | "youtube-nocookie.com"
            | "www.youtube-nocookie.com"
    );

    if !is_short_host && !is_full_host {
        return None;
    }

    let (path_part, query_part) = rest.split_once('?').unwrap_or((rest, ""));
    let path_clean = path_part.split('#').next().unwrap_or(path_part);
    let segments: Vec<&str> = path_clean.split('/').filter(|s| !s.is_empty()).collect();

    if is_short_host {
        let candidate = segments.first()?;
        if is_valid_youtube_video_id_chars(candidate) {
            return Some(QuickSearchTarget::VideoId((*candidate).to_owned()));
        }
        return None;
    }

    match segments.first().copied() {
        Some("watch") => {
            let vid = extract_query_param(query_part, "v")?;
            if is_valid_youtube_video_id_chars(vid) {
                Some(QuickSearchTarget::VideoId(vid.to_owned()))
            } else {
                None
            }
        }
        Some("shorts" | "live" | "embed" | "v") => {
            let vid = segments.get(1)?;
            if is_valid_youtube_video_id_chars(vid) {
                Some(QuickSearchTarget::VideoId((*vid).to_owned()))
            } else {
                None
            }
        }
        Some("channel") => {
            let cid = segments.get(1)?;
            if is_valid_channel_id(cid) {
                Some(QuickSearchTarget::ChannelId((*cid).to_owned()))
            } else {
                None
            }
        }
        Some(seg) if seg.starts_with('@') => {
            clean_channel_handle(seg).map(QuickSearchTarget::ChannelHandle)
        }
        _ => None,
    }
}

/// Classifies a `Cmd+K` / `Ctrl+K` quick-search input into a direct video ID, channel `@handle`,
/// channel `UC...` ID, or normal keyword phrase.
pub fn parse_quick_search_target(raw: &str) -> Option<QuickSearchTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(url_target) = parse_youtube_url_target(trimmed) {
        return Some(url_target);
    }

    if !trimmed.contains(char::is_whitespace) {
        if let Some(handle) = clean_channel_handle(trimmed) {
            return Some(QuickSearchTarget::ChannelHandle(handle));
        }
        if is_valid_channel_id(trimmed) {
            return Some(QuickSearchTarget::ChannelId(trimmed.to_owned()));
        }
        if is_plausible_bare_video_id(trimmed) {
            return Some(QuickSearchTarget::VideoId(trimmed.to_owned()));
        }
    }

    Some(QuickSearchTarget::Keyword(trimmed.to_owned()))
}

pub(super) struct DirectChannelMeta {
    pub(super) channel_id: String,
    pub(super) channel_title: String,
    pub(super) published_at: Option<String>,
    pub(super) subs: u64,
    pub(super) video_count: u64,
    pub(super) uploads_playlist: String,
    pub(super) handle: String,
    pub(super) channel_url: String,
}

pub(super) fn extract_direct_channel_meta(ch: &YtChannelItem) -> DirectChannelMeta {
    let subs = ch
        .statistics
        .as_ref()
        .and_then(|st| st.subscriber_count.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let video_count = ch
        .statistics
        .as_ref()
        .and_then(|st| st.video_count.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let uploads_playlist = ch
        .content_details
        .as_ref()
        .and_then(|cd| cd.related_playlists.as_ref())
        .and_then(|rp| rp.uploads.clone())
        .unwrap_or_default();
    let custom_url = ch
        .snippet
        .as_ref()
        .and_then(|sn| sn.custom_url.clone())
        .unwrap_or_default();
    let published_at = ch
        .snippet
        .as_ref()
        .and_then(|sn| sn.published_at.as_deref())
        .and_then(|s| s.get(..10))
        .map(ToOwned::to_owned);
    let channel_title = ch
        .snippet
        .as_ref()
        .and_then(|sn| sn.title.clone())
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| ch.id.clone());
    let channel_url = if custom_url.starts_with('@') {
        format!("https://www.youtube.com/{custom_url}")
    } else {
        format!("https://www.youtube.com/channel/{}", ch.id)
    };
    let handle = if custom_url.is_empty() {
        ch.id.clone()
    } else {
        custom_url
    };

    DirectChannelMeta {
        channel_id: ch.id.clone(),
        channel_title,
        published_at,
        subs,
        video_count,
        uploads_playlist,
        handle,
        channel_url,
    }
}

pub(super) fn build_direct_upload_summaries(
    ordered_vids: &[String],
    video_pool: &HashMap<String, YtVideoItem>,
    min_duration_sec: u32,
) -> Vec<ChannelRecentUpload> {
    let mut uploads = Vec::with_capacity(ordered_vids.len());
    for vid in ordered_vids {
        let Some(item) = video_pool.get(vid) else {
            continue;
        };
        let dur = item
            .content_details
            .as_ref()
            .and_then(|cd| cd.duration.as_deref())
            .map_or(0, parse_iso8601_duration);
        let views = item
            .statistics
            .as_ref()
            .and_then(|st| st.view_count.as_deref())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let likes = item
            .statistics
            .as_ref()
            .and_then(|st| st.like_count.as_deref())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let title = item
            .snippet
            .as_ref()
            .and_then(|sn| sn.title.clone())
            .unwrap_or_default();
        let is_shorts_tagged =
            min_duration_sec >= 180 && title.to_ascii_lowercase().contains("#shorts");
        let is_paid_ad = likes > 0 && views >= 15_000 && (likes as f64 / views as f64) < 0.0015;
        if dur >= min_duration_sec && views > 0 && !is_shorts_tagged && !is_paid_ad {
            let published_at = item
                .snippet
                .as_ref()
                .and_then(|sn| sn.published_at.as_deref())
                .map_or("", str::trim)
                .to_owned();
            uploads.push(ChannelRecentUpload {
                video_id: vid.clone(),
                title,
                views,
                duration_sec: dur,
                published_at,
            });
        }
    }
    uploads
}

pub(super) fn assemble_direct_outlier(
    cand: RawCandidateRecord,
    ch_meta: &DirectChannelMeta,
    recent_uploads: Vec<ChannelRecentUpload>,
    min_baseline_dur: u32,
    now_utc: DateTime<Utc>,
) -> Arc<VideoOutlier> {
    let content_style = classify_content_style(&cand.title);
    let thresholds = OutlierThresholds {
        min_duration_sec: min_baseline_dur,
        min_multiplier: 0.0,
        min_views_to_subs: 0.0,
    };
    let metrics = evaluate_outlier_metrics(
        &cand.video_id,
        cand.views,
        ch_meta.subs,
        content_style,
        &recent_uploads,
        thresholds,
    )
    .unwrap_or(crate::scoring::OutlierMetrics {
        median_views: cand.views.max(1),
        recent_longform_count: recent_uploads.len(),
        outlier_multiplier: 1.0,
        views_to_subs: round2(cand.views as f64 / ch_meta.subs.max(1) as f64),
        is_consistent_winner: false,
        effective_outlier_score: 1.0,
        teardown_priority_score: 1.0,
    });
    let exact_cand_vph = if cand.views == 0 {
        0.0
    } else {
        cand.views as f64 / cand.age_hours.max(crate::scoring::MIN_VELOCITY_AGE_HOURS)
    };
    let velocity_multiplier = compute_velocity_multiplier(
        &cand.video_id,
        exact_cand_vph,
        &recent_uploads,
        min_baseline_dur,
        now_utc,
        metrics.outlier_multiplier,
    );

    Arc::new(VideoOutlier {
        video_id: cand.video_id,
        url: cand.url,
        title: cand.title,
        description: cand.description,
        channel_id: cand.channel_id,
        channel_title: if cand.channel_title.is_empty() {
            ch_meta.channel_title.clone()
        } else {
            cand.channel_title
        },
        channel_handle: ch_meta.handle.clone(),
        channel_url: ch_meta.channel_url.clone(),
        published_at: cand.published_at,
        age_days: round2(cand.age_days),
        age_hours: round2(cand.age_hours),
        duration_sec: cand.duration_sec,
        duration_fmt: cand.duration_fmt,
        views: cand.views,
        likes: cand.likes,
        comments: cand.comments,
        views_per_day: cand.views_per_day,
        views_per_hour: cand.views_per_hour,
        thumbnail_url: cand.thumbnail_url,
        local_thumb_path: None,
        pack_id: cand.pack_id,
        lane_label: cand.lane_label,
        matched_query: cand.matched_query,
        source_mode: cand.source_mode,
        content_style,
        subs: ch_meta.subs,
        channel_video_count: ch_meta.video_count,
        median_views: metrics.median_views,
        recent_longform_count: metrics.recent_longform_count,
        outlier_multiplier: metrics.outlier_multiplier,
        velocity_multiplier,
        views_to_subs: metrics.views_to_subs,
        is_consistent_winner: metrics.is_consistent_winner,
        effective_outlier_score: metrics.effective_outlier_score,
        teardown_priority_score: metrics.teardown_priority_score,
        recent_uploads,
        is_bookmarked: false,
    })
}

/// Fetches a single YouTube video plus its channel's recent 15 long-form upload baseline
/// in 2--4 quota units without rejecting by subscriber count, language, or multiplier thresholds.
pub fn inspect_single_video(
    agent: &Agent,
    api_key: &str,
    video_id: &str,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(Arc<VideoOutlier>, Vec<QuotaSpendEntry>)> {
    let client = YouTubeApiClient::new(agent, api_key)?;
    inspect_single_video_with_client(&client, video_id, Utc::now(), cache)
}

/// Testable single-video direct inspection pipeline accepting a custom `YouTubeApiClient` and clock.
pub fn inspect_single_video_with_client(
    client: &YouTubeApiClient<'_>,
    video_id: &str,
    now_utc: DateTime<Utc>,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(Arc<VideoOutlier>, Vec<QuotaSpendEntry>)> {
    let clean_vid = video_id.trim();
    if !is_valid_youtube_video_id_chars(clean_vid) {
        return Err(CoreError::InvalidInput(format!(
            "Invalid YouTube video ID: {clean_vid}"
        )));
    }

    let mut spends = Vec::new();
    let (v_items, v_spends) = client.videos_list(&[clean_vid.to_owned()], cache)?;
    spends.extend(v_spends);
    let Some(target_item) = v_items.into_iter().next() else {
        return Err(CoreError::InvalidInput(format!(
            "YouTube video '{clean_vid}' not found or private"
        )));
    };

    let matched_query = format!("video:{clean_vid}");
    let Some(cand) = build_candidate_record_inner(
        &target_item,
        now_utc,
        30,
        "direct_inspect",
        "Direct Inspect",
        &matched_query,
        SourceMode::Search,
        true,
    ) else {
        return Err(CoreError::InvalidInput(format!(
            "YouTube video '{clean_vid}' is missing required metadata"
        )));
    };

    let (ch_items, ch_spends) =
        client.channels_list(std::slice::from_ref(&cand.channel_id), cache)?;
    spends.extend(ch_spends);
    let ch_meta = ch_items.first().map_or_else(
        || DirectChannelMeta {
            channel_id: cand.channel_id.clone(),
            channel_title: cand.channel_title.clone(),
            published_at: None,
            subs: 0,
            video_count: 0,
            uploads_playlist: String::new(),
            handle: cand.channel_id.clone(),
            channel_url: format!("https://www.youtube.com/channel/{}", cand.channel_id),
        },
        extract_direct_channel_meta,
    );

    let mut video_pool: HashMap<String, YtVideoItem> = HashMap::new();
    video_pool.insert(target_item.id.clone(), target_item);

    let mut recent_vids: Vec<String> = Vec::new();
    if !ch_meta.uploads_playlist.is_empty() {
        let (ids, pl_spend) = client.playlist_items_list(&ch_meta.uploads_playlist, 15, cache)?;
        if let Some(s) = pl_spend {
            spends.push(s);
        }
        let missing: Vec<String> = ids
            .iter()
            .filter(|id| !video_pool.contains_key(*id))
            .cloned()
            .collect();
        if !missing.is_empty() {
            let (fetched, b_spends) = client.videos_list(&missing, cache)?;
            spends.extend(b_spends);
            for item in fetched {
                video_pool.insert(item.id.clone(), item);
            }
        }
        recent_vids = ids;
    }

    let mut recent_uploads = build_direct_upload_summaries(&recent_vids, &video_pool, 180);
    let min_baseline_dur = if recent_uploads.is_empty() {
        recent_uploads = build_direct_upload_summaries(&recent_vids, &video_pool, 1);
        1
    } else {
        180
    };

    let outlier =
        assemble_direct_outlier(cand, &ch_meta, recent_uploads, min_baseline_dur, now_utc);
    Ok((outlier, spends))
}

/// Fetches a specific creator's recent uploads by `@handle` or `UC...` channel ID (3 quota units)
/// and scores every long-form upload against that channel's own real median.
pub fn scout_channel_uploads(
    agent: &Agent,
    api_key: &str,
    channel_ref: &ChannelLookupRef,
    max_uploads: u32,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(ChannelScoutResult, Vec<QuotaSpendEntry>)> {
    let client = YouTubeApiClient::new(agent, api_key)?;
    scout_channel_uploads_with_client(&client, channel_ref, max_uploads, Utc::now(), cache)
}

/// Testable direct channel scout pipeline accepting a custom `YouTubeApiClient` and clock.
pub fn scout_channel_uploads_with_client(
    client: &YouTubeApiClient<'_>,
    channel_ref: &ChannelLookupRef,
    max_uploads: u32,
    now_utc: DateTime<Utc>,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(ChannelScoutResult, Vec<QuotaSpendEntry>)> {
    let mut spends = Vec::new();
    let ch_item = match channel_ref {
        ChannelLookupRef::Handle(h) => {
            let (found, spend) = client.channels_list_by_handle(h, cache)?;
            if let Some(s) = spend {
                spends.push(s);
            }
            found.ok_or_else(|| {
                CoreError::InvalidInput(format!("YouTube channel '{h}' not found"))
            })?
        }
        ChannelLookupRef::Id(cid) => {
            let (found, ch_spends) = client.channels_list(std::slice::from_ref(cid), cache)?;
            spends.extend(ch_spends);
            found.into_iter().next().ok_or_else(|| {
                CoreError::InvalidInput(format!("YouTube channel '{cid}' not found"))
            })?
        }
    };

    let ch_meta = extract_direct_channel_meta(&ch_item);
    if ch_meta.uploads_playlist.is_empty() {
        return Ok((
            ChannelScoutResult {
                channel_id: ch_meta.channel_id,
                channel_title: ch_meta.channel_title,
                channel_handle: ch_meta.handle,
                channel_url: ch_meta.channel_url,
                subs: ch_meta.subs,
                median_views: 0,
                outliers: Vec::new(),
            },
            spends,
        ));
    }

    let capped = max_uploads.clamp(10, 50);
    let (recent_vids, pl_spend) =
        client.playlist_items_list(&ch_meta.uploads_playlist, capped, cache)?;
    if let Some(s) = pl_spend {
        spends.push(s);
    }
    if recent_vids.is_empty() {
        return Ok((
            ChannelScoutResult {
                channel_id: ch_meta.channel_id,
                channel_title: ch_meta.channel_title,
                channel_handle: ch_meta.handle,
                channel_url: ch_meta.channel_url,
                subs: ch_meta.subs,
                median_views: 0,
                outliers: Vec::new(),
            },
            spends,
        ));
    }

    let (fetched, v_spends) = client.videos_list(&recent_vids, cache)?;
    spends.extend(v_spends);
    let mut video_pool: HashMap<String, YtVideoItem> = HashMap::with_capacity(fetched.len());
    for item in fetched {
        video_pool.insert(item.id.clone(), item);
    }

    let mut recent_uploads = build_direct_upload_summaries(&recent_vids, &video_pool, 180);
    let min_dur = if recent_uploads.is_empty() {
        recent_uploads = build_direct_upload_summaries(&recent_vids, &video_pool, 1);
        1
    } else {
        180
    };

    let all_views: Vec<u64> = recent_uploads.iter().map(|u| u.views).collect();
    let median_views = crate::scoring::compute_median_u64(&all_views).unwrap_or(0);
    let baseline_15: Vec<_> = recent_uploads.into_iter().take(15).collect();
    let pack_id = format!("channel:{}", ch_meta.channel_id);
    let matched_query = format!("channel:{}", ch_meta.handle);

    let mut outliers = Vec::with_capacity(baseline_15.len());
    for vid in &recent_vids {
        let Some(item) = video_pool.get(vid) else {
            continue;
        };
        let Some(cand) = build_candidate_record_inner(
            item,
            now_utc,
            30,
            &pack_id,
            "Channel Scout",
            &matched_query,
            SourceMode::Mined,
            min_dur < 180,
        ) else {
            continue;
        };
        if cand.duration_sec < min_dur || cand.views == 0 {
            continue;
        }
        outliers.push(assemble_direct_outlier(
            cand,
            &ch_meta,
            baseline_15.clone(),
            min_dur,
            now_utc,
        ));
    }

    sort_outliers(&mut outliers, crate::models::SortBy::OutlierMultiplier);

    Ok((
        ChannelScoutResult {
            channel_id: ch_meta.channel_id,
            channel_title: ch_meta.channel_title,
            channel_handle: ch_meta.handle,
            channel_url: ch_meta.channel_url,
            subs: ch_meta.subs,
            median_views,
            outliers,
        },
        spends,
    ))
}

// ── Step 2.1: Creator Lab Deep Channel DNA (50 Uploads) & Watchlist Active Refresh ──

/// Resolves a creator's channel metadata + up to 50 recent uploads in 3 quota units
/// (`channels.list` + `playlistItems.list(50)` + `videos.list(50)`), runs strict long-form
/// sample cleaning, `Top 20% vs Bottom 20%` contrast, series clustering, and breakout inflection.
pub fn fetch_channel_dna_profile(
    agent: &Agent,
    api_key: &str,
    channel_ref: &ChannelLookupRef,
    is_self_channel: bool,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(ChannelDnaProfile, Vec<QuotaSpendEntry>)> {
    let client = YouTubeApiClient::new(agent, api_key)?;
    fetch_channel_dna_profile_with_client(&client, channel_ref, is_self_channel, Utc::now(), cache)
}

/// Testable Creator Lab channel DNA fetcher accepting a custom `YouTubeApiClient` and clock.
pub fn fetch_channel_dna_profile_with_client(
    client: &YouTubeApiClient<'_>,
    channel_ref: &ChannelLookupRef,
    is_self_channel: bool,
    now_utc: DateTime<Utc>,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(ChannelDnaProfile, Vec<QuotaSpendEntry>)> {
    let mut spends = Vec::new();
    let ch_item = match channel_ref {
        ChannelLookupRef::Handle(h) => {
            let (found, spend) = client.channels_list_by_handle(h, cache)?;
            if let Some(s) = spend {
                spends.push(s);
            }
            found.ok_or_else(|| {
                CoreError::InvalidInput(format!("YouTube channel '{h}' not found"))
            })?
        }
        ChannelLookupRef::Id(cid) => {
            let (found, ch_spends) = client.channels_list(std::slice::from_ref(cid), cache)?;
            spends.extend(ch_spends);
            found.into_iter().next().ok_or_else(|| {
                CoreError::InvalidInput(format!("YouTube channel '{cid}' not found"))
            })?
        }
    };

    let ch_meta = extract_direct_channel_meta(&ch_item);
    let mut raw_uploads: Vec<VideoOutlier> = Vec::new();

    if !ch_meta.uploads_playlist.is_empty() {
        let (recent_vids, pl_spend) =
            client.playlist_items_list(&ch_meta.uploads_playlist, 50, cache)?;
        if let Some(s) = pl_spend {
            spends.push(s);
        }

        if !recent_vids.is_empty() {
            let (fetched, v_spends) = client.videos_list(&recent_vids, cache)?;
            spends.extend(v_spends);
            let mut video_pool: HashMap<String, YtVideoItem> =
                HashMap::with_capacity(fetched.len());
            for item in fetched {
                video_pool.insert(item.id.clone(), item);
            }

            let pack_id = format!("channel:{}", ch_meta.channel_id);
            let matched_query = format!("channel:{}", ch_meta.handle);
            for vid in &recent_vids {
                let Some(item) = video_pool.get(vid) else {
                    continue;
                };
                // Keep `#shorts` and `<180s` raw candidates here so `analyze_channel_dna`
                // records transparent cleaning counts before filtering them out.
                let Some(cand) = build_candidate_record_inner(
                    item,
                    now_utc,
                    30,
                    &pack_id,
                    "Creator Lab",
                    &matched_query,
                    SourceMode::Mined,
                    true,
                ) else {
                    continue;
                };
                let content_style = classify_content_style(&cand.title);
                raw_uploads.push(VideoOutlier {
                    video_id: cand.video_id,
                    url: cand.url,
                    title: cand.title,
                    description: cand.description,
                    channel_id: cand.channel_id,
                    channel_title: if cand.channel_title.is_empty() {
                        ch_meta.channel_title.clone()
                    } else {
                        cand.channel_title
                    },
                    channel_handle: ch_meta.handle.clone(),
                    channel_url: ch_meta.channel_url.clone(),
                    published_at: cand.published_at,
                    age_days: round2(cand.age_days),
                    age_hours: round2(cand.age_hours),
                    duration_sec: cand.duration_sec,
                    duration_fmt: cand.duration_fmt,
                    views: cand.views,
                    likes: cand.likes,
                    comments: cand.comments,
                    views_per_day: cand.views_per_day,
                    views_per_hour: cand.views_per_hour,
                    thumbnail_url: cand.thumbnail_url,
                    local_thumb_path: None,
                    pack_id: cand.pack_id,
                    lane_label: cand.lane_label,
                    matched_query: cand.matched_query,
                    source_mode: cand.source_mode,
                    content_style,
                    subs: ch_meta.subs,
                    channel_video_count: ch_meta.video_count,
                    median_views: 0,
                    recent_longform_count: 0,
                    outlier_multiplier: 1.0,
                    velocity_multiplier: 1.0,
                    views_to_subs: 0.0,
                    is_consistent_winner: false,
                    effective_outlier_score: 1.0,
                    teardown_priority_score: 1.0,
                    recent_uploads: Vec::new(),
                    is_bookmarked: false,
                });
            }
        }
    }

    let profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: ch_meta.channel_id,
            channel_handle: ch_meta.handle,
            channel_title: ch_meta.channel_title,
            channel_url: ch_meta.channel_url,
            channel_published_at: ch_meta.published_at,
            subs: ch_meta.subs,
            video_count: ch_meta.video_count,
            is_self_channel,
            raw_uploads,
        },
        now_utc,
    );

    Ok((profile, spends))
}
