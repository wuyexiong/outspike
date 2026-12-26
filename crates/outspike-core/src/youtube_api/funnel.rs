use super::client::{ApiCacheStore, NoopApiCache, YouTubeApiClient, YtThumbnails, YtVideoItem};
use crate::{
    CoreResult,
    models::{
        ChannelRecentUpload, HIGH_SUBS_GUARDRAIL_THRESHOLD, NichePack, QuotaSpendEntry,
        STAGE4_MAX_BASELINE_CHANNELS, ScanParams, SourceMode, UNLIMITED_MAX_SUBS, VideoOutlier,
    },
    niche_presets::find_builtin_pack,
    scoring::{
        OutlierThresholds, check_on_topic_and_organic, classify_content_style,
        compute_velocity_multiplier, compute_video_velocity, evaluate_outlier_metrics,
        format_duration, is_english_video, parse_iso8601_duration, round2, sort_outliers,
    },
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use ureq::Agent;

fn select_best_thumbnail(video_id: &str, thumbs: Option<&YtThumbnails>) -> String {
    if let Some(t) = thumbs {
        for candidate in [&t.maxres, &t.standard, &t.high, &t.medium, &t.default] {
            if let Some(node) = candidate
                && let Some(ref url) = node.url
                && !url.trim().is_empty()
            {
                return url.clone();
            }
        }
    }
    format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")
}

#[derive(Clone, Debug)]
pub(super) struct RawCandidateRecord {
    pub(super) video_id: String,
    pub(super) url: String,
    pub(super) title: String,
    pub(super) description: String,
    pub(super) channel_id: String,
    pub(super) channel_title: String,
    pub(super) published_at: String,
    pub(super) age_days: f64,
    pub(super) age_hours: f64,
    pub(super) duration_sec: u32,
    pub(super) duration_fmt: String,
    pub(super) views: u64,
    pub(super) likes: u64,
    pub(super) comments: u64,
    pub(super) views_per_day: u64,
    pub(super) views_per_hour: u64,
    pub(super) thumbnail_url: String,
    pub(super) pack_id: String,
    pub(super) lane_label: String,
    pub(super) matched_query: String,
    pub(super) source_mode: SourceMode,
}

fn build_candidate_record(
    item: &YtVideoItem,
    now_utc: DateTime<Utc>,
    default_days: u32,
    pack_id: &str,
    lane_label: &str,
    matched_query: &str,
    source_mode: SourceMode,
) -> Option<RawCandidateRecord> {
    build_candidate_record_inner(
        item,
        now_utc,
        default_days,
        pack_id,
        lane_label,
        matched_query,
        source_mode,
        false,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "Shared internal record builder used by both discovery funnel and direct video/channel inspection."
)]
pub(super) fn build_candidate_record_inner(
    item: &YtVideoItem,
    now_utc: DateTime<Utc>,
    default_days: u32,
    pack_id: &str,
    lane_label: &str,
    matched_query: &str,
    source_mode: SourceMode,
    allow_shorts_tag: bool,
) -> Option<RawCandidateRecord> {
    let sn = item.snippet.as_ref()?;
    let title = sn.title.as_deref()?.trim();
    if title.is_empty() || (!allow_shorts_tag && title.to_ascii_lowercase().contains("#shorts")) {
        return None;
    }
    let channel_id = sn.channel_id.as_deref()?.trim();
    if channel_id.is_empty() {
        return None;
    }

    let views = item
        .statistics
        .as_ref()
        .and_then(|s| s.view_count.as_deref())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let likes = item
        .statistics
        .as_ref()
        .and_then(|s| s.like_count.as_deref())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let comments = item
        .statistics
        .as_ref()
        .and_then(|s| s.comment_count.as_deref())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    let duration_sec = item
        .content_details
        .as_ref()
        .and_then(|cd| cd.duration.as_deref())
        .map_or(0, parse_iso8601_duration);

    let pub_raw = sn.published_at.as_deref().unwrap_or("");
    let velocity = compute_video_velocity(pub_raw, now_utc, default_days, views);
    // Preserve up to 5,000 chars (YouTube's description limit) so official chapters at the bottom stay intact.
    let description: String = sn
        .description
        .as_deref()
        .unwrap_or("")
        .chars()
        .take(5_000)
        .collect();
    let published_at = pub_raw.get(..10).unwrap_or(pub_raw).to_owned();

    Some(RawCandidateRecord {
        video_id: item.id.clone(),
        url: format!("https://www.youtube.com/watch?v={}", item.id),
        title: title.to_owned(),
        description,
        channel_id: channel_id.to_owned(),
        channel_title: sn.channel_title.clone().unwrap_or_default(),
        published_at,
        age_days: velocity.age_days,
        age_hours: velocity.age_hours,
        duration_sec,
        duration_fmt: format_duration(duration_sec),
        views,
        likes,
        comments,
        views_per_day: velocity.views_per_day,
        views_per_hour: velocity.views_per_hour,
        thumbnail_url: select_best_thumbnail(&item.id, sn.thumbnails.as_ref()),
        pack_id: pack_id.to_owned(),
        lane_label: lane_label.to_owned(),
        matched_query: matched_query.to_owned(),
        source_mode,
    })
}

#[derive(Clone, Debug)]
struct QualifyingSmallChannel {
    subs: u64,
    video_count: u64,
    uploads_playlist: String,
    handle: String,
    channel_url: String,
}

/// Convenience entry point for pack or ad-hoc query discovery:
/// Resolves a built-in `pack_id` (or treats unknown `pack_id` as an ad-hoc custom keyword query)
/// and runs the 4-stage quota-saving funnel.
pub fn run_four_stage_funnel(
    agent: &Agent,
    api_key: &str,
    pack_id: &str,
) -> CoreResult<(Vec<Arc<VideoOutlier>>, Vec<QuotaSpendEntry>)> {
    let mut noop_cache = NoopApiCache;
    if let Some(pack) = find_builtin_pack(pack_id) {
        let params = ScanParams::for_pack(&pack);
        run_four_stage_funnel_with_params(agent, api_key, &pack, &params, &mut noop_cache)
    } else {
        let adhoc_pack = NichePack {
            id: "custom_query".to_owned(),
            name_en: "Custom Search".to_owned(),
            name_zh: "自定义搜索".to_owned(),
            icon: "Search".to_owned(),
            queries: vec![pack_id.to_owned()],
            disabled_queries: Vec::new(),
            fresh_queries: Vec::new(),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: false,
            sort_order: 999,
        };
        let params = ScanParams::for_custom_query("en");
        run_four_stage_funnel_with_params(agent, api_key, &adhoc_pack, &params, &mut noop_cache)
    }
}

/// Real-time stage progress emitted during a 4-stage YouTube Data API v3 scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanStage {
    SearchingSeeds { current: usize, total: usize },
    AuditingVideos { candidate_count: usize },
    FilteringChannels { channel_count: usize },
    MiningBaselines { small_channel_count: usize },
}

/// Executes the full 4-stage quota-saving YouTube Data API v3 outlier funnel (1:1 port of `outlier_hunter.py` v2.1).
pub fn run_four_stage_funnel_with_params(
    agent: &Agent,
    api_key: &str,
    pack: &NichePack,
    params: &ScanParams,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(Vec<Arc<VideoOutlier>>, Vec<QuotaSpendEntry>)> {
    run_four_stage_funnel_with_progress(agent, api_key, pack, params, cache, |_| {})
}

/// Executes the 4-stage YouTube Data API v3 outlier funnel while reporting live `ScanStage` milestones.
pub fn run_four_stage_funnel_with_progress(
    agent: &Agent,
    api_key: &str,
    pack: &NichePack,
    params: &ScanParams,
    cache: &mut dyn ApiCacheStore,
    on_progress: impl FnMut(ScanStage),
) -> CoreResult<(Vec<Arc<VideoOutlier>>, Vec<QuotaSpendEntry>)> {
    let client = YouTubeApiClient::new(agent, api_key)?;
    run_four_stage_funnel_with_client_and_progress(
        &client,
        pack,
        params,
        Utc::now(),
        cache,
        on_progress,
    )
}

/// Inner testable 4-stage funnel accepting a `YouTubeApiClient` and explicit `now_utc` reference clock.
pub fn run_four_stage_funnel_with_client(
    client: &YouTubeApiClient<'_>,
    pack: &NichePack,
    params: &ScanParams,
    now_utc: DateTime<Utc>,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(Vec<Arc<VideoOutlier>>, Vec<QuotaSpendEntry>)> {
    run_four_stage_funnel_with_client_and_progress(client, pack, params, now_utc, cache, |_| {})
}

/// Constructs the RFC 3339 `publishedAfter` query value passed to YouTube `search.list`.
///
/// - For `days <= 1` (`24h` rolling window), retains UTC hour precision (`YYYY-MM-DDTHH:00:00Z`)
///   so short-window scans do not accidentally widen up to 47 hours.
/// - For multi-day windows (`5d / 7d / 14d / 30d / 90d / 180d / 365d`), snaps to UTC midnight
///   (`YYYY-MM-DDT00:00:00Z`) to maximize same-day 24h SQLite cache reuse.
pub fn build_published_after_rfc3339(now_utc: DateTime<Utc>, days: u32) -> String {
    let clamped_days = days.max(1);
    let cutoff = now_utc - ChronoDuration::days(i64::from(clamped_days));
    if clamped_days == 1 {
        cutoff.format("%Y-%m-%dT%H:00:00Z").to_string()
    } else {
        cutoff.format("%Y-%m-%dT00:00:00Z").to_string()
    }
}

/// Inner testable 4-stage funnel with real-time `ScanStage` callback support.
pub fn run_four_stage_funnel_with_client_and_progress(
    client: &YouTubeApiClient<'_>,
    pack: &NichePack,
    params: &ScanParams,
    now_utc: DateTime<Utc>,
    cache: &mut dyn ApiCacheStore,
    mut on_progress: impl FnMut(ScanStage),
) -> CoreResult<(Vec<Arc<VideoOutlier>>, Vec<QuotaSpendEntry>)> {
    let mut spent_entries: Vec<QuotaSpendEntry> = Vec::new();
    let published_after = build_published_after_rfc3339(now_utc, params.days);
    let durations: &[&str] = if params.include_long {
        &["medium", "long"]
    } else {
        &["medium"]
    };
    let allow_non_en = params.allow_non_en || !params.lang.eq_ignore_ascii_case("en");

    // Stage 1: Search candidate video IDs (maxResults=50 costs the same 100 units as smaller counts)
    // Strictly skip any seed query marked paused in `pack.disabled_queries`.
    let mut vid_to_query: Vec<(String, String)> = Vec::new();
    let mut seen_search_vids: HashSet<String> = HashSet::new();
    let active_queries = pack.enabled_queries();
    let total_seeds = active_queries.len();

    for (seed_ix, q) in active_queries.iter().enumerate() {
        on_progress(ScanStage::SearchingSeeds {
            current: seed_ix + 1,
            total: total_seeds,
        });
        for &vdur in durations {
            let (ids, spend) = client.search_list(
                q,
                vdur,
                &published_after,
                &params.lang,
                params.per_query.min(50),
                params.search_order,
                cache,
            )?;
            if let Some(s) = spend {
                spent_entries.push(s);
            }
            for vid in ids {
                if seen_search_vids.insert(vid.clone()) {
                    vid_to_query.push((vid, q.clone()));
                }
            }
        }
    }

    if vid_to_query.is_empty() {
        return Ok((Vec::new(), spent_entries));
    }

    // Stage 2: Batch fetch video details (50 per request) + Hard English & Shorts (<180s) filter
    on_progress(ScanStage::AuditingVideos {
        candidate_count: vid_to_query.len(),
    });
    let ordered_vids: Vec<String> = vid_to_query.iter().map(|(id, _)| id.clone()).collect();
    let query_by_vid: HashMap<&str, &str> = vid_to_query
        .iter()
        .map(|(id, q)| (id.as_str(), q.as_str()))
        .collect();

    let (stage2_items, stage2_spends) = client.videos_list(&ordered_vids, cache)?;
    spent_entries.extend(stage2_spends);

    let mut video_item_pool: HashMap<String, YtVideoItem> = HashMap::new();
    let mut candidates_by_vid: HashMap<String, RawCandidateRecord> = HashMap::new();
    let mut candidate_order: Vec<String> = Vec::new();
    let mut channel_ids_vec: Vec<String> = Vec::new();
    let mut seen_channel_ids: HashSet<String> = HashSet::new();

    for item in stage2_items {
        let vid = item.id.clone();
        if let Some(ref sn) = item.snippet {
            let title = sn.title.as_deref().unwrap_or("");
            if !is_english_video(
                title,
                sn.default_audio_language.as_deref(),
                sn.default_language.as_deref(),
                allow_non_en,
            ) {
                video_item_pool.insert(vid, item);
                continue;
            }
        }

        let matched_q = query_by_vid.get(vid.as_str()).copied().unwrap_or("");
        if let Some(rec) = build_candidate_record(
            &item,
            now_utc,
            params.days,
            &pack.id,
            &pack.name_en,
            matched_q,
            SourceMode::Search,
        ) && rec.views >= params.min_views
            && rec.duration_sec >= params.min_duration_sec
            && check_on_topic_and_organic(
                &rec.title,
                &rec.description,
                &rec.channel_title,
                rec.views,
                rec.likes,
                &pack.id,
                params.enforce_domain_anchor,
            )
            .is_ok()
        {
            if seen_channel_ids.insert(rec.channel_id.clone()) {
                channel_ids_vec.push(rec.channel_id.clone());
            }
            candidate_order.push(vid.clone());
            candidates_by_vid.insert(vid.clone(), rec);
        }
        video_item_pool.insert(vid, item);
    }

    if candidates_by_vid.is_empty() {
        return Ok((Vec::new(), spent_entries));
    }

    // Stage 3: Batch fetch channel subscriber counts & uploads playlist IDs (50 per request)
    on_progress(ScanStage::FilteringChannels {
        channel_count: channel_ids_vec.len(),
    });
    let (channel_items, stage3_spends) = client.channels_list(&channel_ids_vec, cache)?;
    spent_entries.extend(stage3_spends);

    let unlimited_subs = params.max_subs == UNLIMITED_MAX_SUBS;
    let mut small_channels: HashMap<String, QualifyingSmallChannel> = HashMap::new();
    for ch in channel_items {
        let Some(ref st) = ch.statistics else {
            continue;
        };
        let hidden_subs = st.hidden_subscriber_count.unwrap_or(false);
        if hidden_subs && !unlimited_subs {
            continue;
        }
        let subs = if hidden_subs {
            0
        } else {
            st.subscriber_count
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0)
        };
        if !unlimited_subs && (subs == 0 || subs > params.max_subs) {
            continue;
        }
        let video_count = st
            .video_count
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let uploads_pl = ch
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

        small_channels.insert(
            ch.id,
            QualifyingSmallChannel {
                subs,
                video_count,
                uploads_playlist: uploads_pl,
                handle,
                channel_url,
            },
        );
    }

    if small_channels.is_empty() {
        return Ok((Vec::new(), spent_entries));
    }

    // Stage 4 Top-N High-VPH Channel Smart Quota Guardrail (Step 5.1):
    // When `max_subs` is unlimited or raised above the low-sub cap (`> 50K`), rank qualifying
    // unique channels by their strongest Stage 2 candidate `(views_per_hour DESC, views DESC, cid ASC)`
    // and cap Stage 4 `playlistItems.list(15)` baseline pulls to the Top 45 channels (~650--700 units total).
    let enforce_top_channel_guardrail =
        unlimited_subs || params.max_subs > HIGH_SUBS_GUARDRAIL_THRESHOLD;
    let mut qualifying_cids: Vec<String> = small_channels.keys().cloned().collect();
    if enforce_top_channel_guardrail && qualifying_cids.len() > STAGE4_MAX_BASELINE_CHANNELS {
        let mut best_signal_by_cid: HashMap<&str, (u64, u64)> =
            HashMap::with_capacity(qualifying_cids.len());
        for cand in candidates_by_vid.values() {
            if small_channels.contains_key(&cand.channel_id) {
                let entry = best_signal_by_cid
                    .entry(cand.channel_id.as_str())
                    .or_insert((0, 0));
                if (cand.views_per_hour, cand.views) > *entry {
                    *entry = (cand.views_per_hour, cand.views);
                }
            }
        }
        qualifying_cids.sort_by(|a, b| {
            let (a_vph, a_views) = best_signal_by_cid
                .get(a.as_str())
                .copied()
                .unwrap_or((0, 0));
            let (b_vph, b_views) = best_signal_by_cid
                .get(b.as_str())
                .copied()
                .unwrap_or((0, 0));
            b_vph
                .cmp(&a_vph)
                .then_with(|| b_views.cmp(&a_views))
                .then_with(|| a.cmp(b))
        });
        qualifying_cids.truncate(STAGE4_MAX_BASELINE_CHANNELS);
        let retained_set: HashSet<&str> = qualifying_cids.iter().map(String::as_str).collect();
        small_channels.retain(|cid, _| retained_set.contains(cid.as_str()));
    }
    qualifying_cids.sort();

    // Stage 4: Fetch latest 15 uploads per qualifying small channel (true long-form median + 0-quota deep-mining)
    on_progress(ScanStage::MiningBaselines {
        small_channel_count: qualifying_cids.len(),
    });
    let mut cid_to_recent_vids: HashMap<String, Vec<String>> = HashMap::new();
    let mut missing_baseline_vids: Vec<String> = Vec::new();
    let mut seen_missing_baseline: HashSet<String> = HashSet::new();

    for cid in &qualifying_cids {
        let Some(ch_info) = small_channels.get(cid) else {
            continue;
        };
        if ch_info.uploads_playlist.is_empty() {
            continue;
        }
        let (vids, spend) = match client.playlist_items_list(&ch_info.uploads_playlist, 15, cache) {
            Ok(res) => res,
            Err(crate::CoreError::YoutubeApi {
                status, ref reason, ..
            }) if matches!(status, 400 | 403 | 404)
                && !super::client::is_global_youtube_api_failure(status, reason) =>
            {
                let mut degraded_spend = QuotaSpendEntry {
                    endpoint: "playlistItems".to_owned(),
                    units: 1,
                    created_at_unix: now_utc.timestamp(),
                    persisted: false,
                };
                cache.record_live_spend(&mut degraded_spend);
                (Vec::new(), Some(degraded_spend))
            }
            Err(err) => return Err(err),
        };
        if let Some(s) = spend {
            spent_entries.push(s);
        }
        for vid in &vids {
            if !video_item_pool.contains_key(vid) && seen_missing_baseline.insert(vid.clone()) {
                missing_baseline_vids.push(vid.clone());
            }
        }
        cid_to_recent_vids.insert(cid.clone(), vids);
    }

    if !missing_baseline_vids.is_empty() {
        missing_baseline_vids.sort();
        let (baseline_fetched, stage4_spends) =
            client.videos_list(&missing_baseline_vids, cache)?;
        spent_entries.extend(stage4_spends);
        for item in baseline_fetched {
            video_item_pool.insert(item.id.clone(), item);
        }
    }

    // Piggyback Deep-Mining: rescue sibling viral videos on qualifying small channels at 0 extra quota
    for cid in &qualifying_cids {
        let Some(recent_vids) = cid_to_recent_vids.get(cid) else {
            continue;
        };
        for vid in recent_vids {
            if candidates_by_vid.contains_key(vid) {
                continue;
            }
            let Some(raw_item) = video_item_pool.get(vid) else {
                continue;
            };
            if let Some(ref sn) = raw_item.snippet {
                let title = sn.title.as_deref().unwrap_or("");
                if !is_english_video(
                    title,
                    sn.default_audio_language.as_deref(),
                    sn.default_language.as_deref(),
                    allow_non_en,
                ) {
                    continue;
                }
            }
            if let Some(rec) = build_candidate_record(
                raw_item,
                now_utc,
                params.mine_days,
                &pack.id,
                &pack.name_en,
                "[Channel Deep-Mined]",
                SourceMode::Mined,
            ) && rec.views >= params.min_views
                && rec.duration_sec >= params.min_duration_sec
                && rec.age_hours <= f64::from(params.mine_days.max(1)) * 24.0
            {
                candidate_order.push(vid.clone());
                candidates_by_vid.insert(vid.clone(), rec);
            }
        }
    }

    // Build recent upload summaries per channel once
    let mut cid_to_recent_summaries: HashMap<String, Vec<ChannelRecentUpload>> = HashMap::new();
    for (cid, vids) in &cid_to_recent_vids {
        let mut uploads = Vec::with_capacity(vids.len());
        for vid in vids {
            let Some(b_item) = video_item_pool.get(vid) else {
                continue;
            };
            let dur = b_item
                .content_details
                .as_ref()
                .and_then(|cd| cd.duration.as_deref())
                .map_or(0, parse_iso8601_duration);
            let views = b_item
                .statistics
                .as_ref()
                .and_then(|st| st.view_count.as_deref())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let likes = b_item
                .statistics
                .as_ref()
                .and_then(|st| st.like_count.as_deref())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let title = b_item
                .snippet
                .as_ref()
                .and_then(|sn| sn.title.clone())
                .unwrap_or_default();
            let is_shorts_tagged = title.to_ascii_lowercase().contains("#shorts");
            let is_paid_ad = likes > 0 && views >= 15_000 && (likes as f64 / views as f64) < 0.0015;
            if dur >= params.min_duration_sec && views > 0 && !is_shorts_tagged && !is_paid_ad {
                let published_at = b_item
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
        cid_to_recent_summaries.insert(cid.clone(), uploads);
    }

    // Final outlier scoring + paid-ad / off-topic filtering
    let mut outliers: Vec<Arc<VideoOutlier>> = Vec::new();
    for vid in candidate_order {
        let Some(cand) = candidates_by_vid.remove(&vid) else {
            continue;
        };
        let Some(ch_info) = small_channels.get(&cand.channel_id) else {
            continue;
        };

        if check_on_topic_and_organic(
            &cand.title,
            &cand.description,
            &cand.channel_title,
            cand.views,
            cand.likes,
            &pack.id,
            params.enforce_domain_anchor,
        )
        .is_err()
        {
            continue;
        }

        let content_style = classify_content_style(&cand.title);
        let recent_uploads = cid_to_recent_summaries
            .get(&cand.channel_id)
            .cloned()
            .unwrap_or_default();

        let thresholds = OutlierThresholds {
            min_duration_sec: params.min_duration_sec,
            min_multiplier: params.min_multiplier,
            min_views_to_subs: params.min_views_to_subs,
        };
        let Some(metrics) = evaluate_outlier_metrics(
            &cand.video_id,
            cand.views,
            ch_info.subs,
            content_style,
            &recent_uploads,
            thresholds,
        ) else {
            continue;
        };
        let exact_cand_vph = if cand.views == 0 {
            0.0
        } else {
            cand.views as f64 / cand.age_hours.max(crate::scoring::MIN_VELOCITY_AGE_HOURS)
        };
        let velocity_multiplier = compute_velocity_multiplier(
            &cand.video_id,
            exact_cand_vph,
            &recent_uploads,
            params.min_duration_sec,
            now_utc,
            metrics.outlier_multiplier,
        );

        outliers.push(Arc::new(VideoOutlier {
            video_id: cand.video_id,
            url: cand.url,
            title: cand.title,
            description: cand.description,
            channel_id: cand.channel_id,
            channel_title: cand.channel_title,
            channel_handle: ch_info.handle.clone(),
            channel_url: ch_info.channel_url.clone(),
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
            subs: ch_info.subs,
            channel_video_count: ch_info.video_count,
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
        }));
    }

    sort_outliers(&mut outliers, crate::models::SortBy::TeardownPriority);
    Ok((outliers, spent_entries))
}
