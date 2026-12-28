use super::{
    YOUTUBE_CHANNEL_RSS_BASE,
    client::{ApiCacheStore, YouTubeApiClient, YtVideoItem, percent_encode_query},
    direct_lookup::build_direct_upload_summaries,
    funnel::build_candidate_record_inner,
    watchlist_sync::{
        HandleStubResolution, WatchlistRefreshResult, resolve_pending_handle_stubs_in_watchlist,
    },
};
use crate::{
    CoreError, CoreResult,
    models::{QuotaSpendEntry, SourceMode, VideoOutlier, WatchedChannel, WatchlistDurationMode},
    scoring::{
        check_on_topic_and_organic, classify_content_style, compute_velocity_multiplier, round2,
        sort_outliers,
    },
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};
use ureq::Agent;

/// Single video entry extracted from YouTube's official 0-quota channel Atom RSS feed
/// (`https://www.youtube.com/feeds/videos.xml?channel_id=...`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RssChannelVideoEntry {
    pub video_id: String,
    pub channel_id: String,
    pub title: String,
    pub published_at: String,
}

/// Non-fatal per-channel RSS probe failure captured for graceful partial degradation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RssChannelFailure {
    pub channel_id: String,
    pub channel_title: String,
    pub error: String,
}

fn decode_xml_entity_span(span: &str, out: &mut String) {
    let mut rest = span;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_rel) = after_amp.find(';')
            && semi_rel <= 12
        {
            let entity = &after_amp[..semi_rel];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after_amp[semi_rel + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
}

fn decode_xml_entities(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut rest = trimmed;
    while let Some(cdata_start) = rest.find("<![CDATA[") {
        decode_xml_entity_span(&rest[..cdata_start], &mut out);
        let after_open = &rest[cdata_start + "<![CDATA[".len()..];
        if let Some(cdata_end) = after_open.find("]]>") {
            // CDATA sections carry literal characters without XML entity expansion.
            out.push_str(&after_open[..cdata_end]);
            rest = &after_open[cdata_end + "]]>".len()..];
        } else {
            out.push_str(after_open);
            return out.trim().to_owned();
        }
    }
    decode_xml_entity_span(rest, &mut out);
    out.trim().to_owned()
}

fn extract_xml_tag_text<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open_prefix = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let mut search = block;
    let mut base_offset = 0usize;

    while let Some(rel_idx) = search.find(&open_prefix) {
        let after_name = &search[rel_idx + open_prefix.len()..];
        let next_ch = after_name.chars().next()?;
        if next_ch == '>' {
            let content_start = base_offset + rel_idx + open_prefix.len() + 1;
            let rest = &block[content_start..];
            let end_rel = rest.find(&close_tag)?;
            return Some(rest[..end_rel].trim());
        }
        if next_ch == '/' && after_name.starts_with("/>") {
            return Some("");
        }
        if next_ch.is_ascii_whitespace()
            && let Some(gt_rel) = after_name.find('>')
        {
            if after_name[..gt_rel].trim_end().ends_with('/') {
                return Some("");
            }
            let content_start = base_offset + rel_idx + open_prefix.len() + gt_rel + 1;
            let rest = &block[content_start..];
            let end_rel = rest.find(&close_tag)?;
            return Some(rest[..end_rel].trim());
        }
        let advance = rel_idx + open_prefix.len();
        base_offset += advance;
        search = &search[advance..];
    }
    None
}

fn find_close_entry_outside_cdata(body: &str) -> Option<usize> {
    let mut pos = 0usize;
    while pos < body.len() {
        let rest = &body[pos..];
        let next_close = rest.find("</entry>")?;
        if let Some(next_cdata) = rest.find("<![CDATA[")
            && next_cdata < next_close
        {
            let after_open = pos + next_cdata + "<![CDATA[".len();
            if let Some(end_rel) = body[after_open..].find("]]>") {
                pos = after_open + end_rel + "]]>".len();
                continue;
            }
        }
        return Some(pos + next_close);
    }
    None
}

fn is_valid_rss_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Parses YouTube's official channel Atom RSS XML (`feeds/videos.xml`) into ordered video entries.
pub fn parse_channel_rss_xml(xml: &str, fallback_channel_id: &str) -> Vec<RssChannelVideoEntry> {
    let mut entries = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut cursor = xml;

    while let Some(open_idx) = cursor.find("<entry") {
        let after_open = &cursor[open_idx..];
        let after_name = &after_open["<entry".len()..];
        if !after_name
            .chars()
            .next()
            .is_some_and(|c| c == '>' || c.is_ascii_whitespace())
        {
            cursor = after_name;
            continue;
        }
        let Some(tag_end) = after_open.find('>') else {
            break;
        };
        let body_start = &after_open[tag_end + 1..];
        let Some(close_idx) = find_close_entry_outside_cdata(body_start) else {
            break;
        };
        let entry_xml = &body_start[..close_idx];
        cursor = &body_start[close_idx + "</entry>".len()..];

        let raw_vid = extract_xml_tag_text(entry_xml, "yt:videoId")
            .or_else(|| {
                extract_xml_tag_text(entry_xml, "id")
                    .and_then(|id_val| id_val.strip_prefix("yt:video:"))
            })
            .unwrap_or("")
            .trim();
        if !is_valid_rss_video_id(raw_vid) || !seen_ids.insert(raw_vid.to_owned()) {
            continue;
        }

        let ch_id = extract_xml_tag_text(entry_xml, "yt:channelId")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_channel_id.trim())
            .to_owned();
        let title = extract_xml_tag_text(entry_xml, "title").map_or_default(decode_xml_entities);
        let published_at = extract_xml_tag_text(entry_xml, "published")
            .map_or("", str::trim)
            .to_owned();

        entries.push(RssChannelVideoEntry {
            video_id: raw_vid.to_owned(),
            channel_id: ch_id,
            title,
            published_at,
        });
    }

    entries
}

/// Fetches a single channel's official YouTube Atom RSS feed at **0 YouTube API quota**,
/// reusing the shared 3-tier proxied `ureq::Agent` and strictly validating HTTP `200..300`
/// and Atom `<feed` structure so HTTP 429/5xx responses never silently pollute results.
pub fn fetch_channel_rss_entries(
    agent: &Agent,
    rss_base_url: &str,
    channel_id: &str,
) -> CoreResult<Vec<RssChannelVideoEntry>> {
    let clean_cid = channel_id.trim();
    if clean_cid.is_empty() {
        return Err(CoreError::InvalidInput(
            "YouTube channel ID must not be empty for RSS probe".to_owned(),
        ));
    }

    let separator = if rss_base_url.contains('?') { '&' } else { '?' };
    let url = format!(
        "{rss_base_url}{separator}channel_id={}",
        percent_encode_query(clean_cid)
    );

    let resp = agent
        .get(&url)
        .header(
            "Accept",
            "application/atom+xml, application/xml, text/xml;q=0.9, */*;q=0.1",
        )
        .call()
        .map_err(|e| CoreError::Http {
            endpoint: "channel_rss".to_owned(),
            message: format!("RSS request failed for {clean_cid}: {e}"),
        })?;

    let status = resp.status().as_u16();
    let body = resp
        .into_body()
        .read_to_string()
        .map_err(|e| CoreError::Http {
            endpoint: "channel_rss".to_owned(),
            message: format!("RSS body read failed for {clean_cid}: {e}"),
        })?;

    if !(200..300).contains(&status) {
        return Err(CoreError::Http {
            endpoint: "channel_rss".to_owned(),
            message: format!("HTTP {status} from channel RSS for {clean_cid}"),
        });
    }

    if !body.contains("<feed") {
        return Err(CoreError::Http {
            endpoint: "channel_rss".to_owned(),
            message: format!("Invalid Atom RSS XML payload for {clean_cid}"),
        });
    }

    Ok(parse_channel_rss_xml(&body, clean_cid))
}

/// Zero-quota RSS Today Fast Scan:
/// 1. Probes each tracked channel's official YouTube Atom RSS feed (`0` quota, graceful partial
///    degradation on per-channel HTTP 429/5xx/timeout) to discover latest video IDs;
/// 2. Optionally restricts discovered entries to `max_age_days` before hitting the Data API;
/// 3. Batch-queries `videos.list` (`1` quota unit per 50 videos; `0` units when no candidate IDs
///    fall inside the window) for real-time views, likes, duration, VPH, and channel multiplier.
pub fn fast_scan_watchlist_rss(
    agent: &Agent,
    api_key: &str,
    watched: &[WatchedChannel],
    duration_mode: WatchlistDurationMode,
    max_age_days: Option<u32>,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(WatchlistRefreshResult, Vec<QuotaSpendEntry>)> {
    let client = YouTubeApiClient::new(agent, api_key)?;
    fast_scan_watchlist_rss_with_client(
        &client,
        agent,
        YOUTUBE_CHANNEL_RSS_BASE,
        watched,
        duration_mode,
        max_age_days,
        Utc::now(),
        cache,
    )
}

/// Testable RSS fast-scan pipeline accepting a custom `YouTubeApiClient`, `ureq::Agent`,
/// RSS base URL, and clock.
#[expect(
    clippy::too_many_arguments,
    reason = "Explicit dependency injection keeps RSS fast-scan deterministic in local mock HTTP tests."
)]
pub fn fast_scan_watchlist_rss_with_client(
    client: &YouTubeApiClient<'_>,
    rss_agent: &Agent,
    rss_base_url: &str,
    watched: &[WatchedChannel],
    duration_mode: WatchlistDurationMode,
    max_age_days: Option<u32>,
    now_utc: DateTime<Utc>,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(WatchlistRefreshResult, Vec<QuotaSpendEntry>)> {
    if watched.is_empty() {
        return Ok((
            WatchlistRefreshResult {
                updated_channels: Vec::new(),
                recent_outliers: Vec::new(),
                rss_probed_channels: 0,
                rss_failed_channels: Vec::new(),
            },
            Vec::new(),
        ));
    }

    let mut spends = Vec::new();
    let HandleStubResolution {
        normalized: normalized_watched,
        failures: mut rss_failed_channels,
        fatal_error: stub_fatal_error,
    } = resolve_pending_handle_stubs_in_watchlist(client, watched, cache, &mut spends);

    let mut unique_channels: Vec<&WatchedChannel> = Vec::with_capacity(normalized_watched.len());
    let mut seen_cids: HashSet<&str> = HashSet::with_capacity(normalized_watched.len());
    for ch in &normalized_watched {
        let cid = ch.channel_id.trim();
        if !cid.is_empty() && !ch.is_handle_stub() && seen_cids.insert(cid) {
            unique_channels.push(ch);
        }
    }
    if unique_channels.is_empty()
        && let Some(err) = stub_fatal_error
    {
        return Err(err);
    }

    let worker_count = unique_channels.len().clamp(1, 8);
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let probe_results: Mutex<Vec<(usize, CoreResult<Vec<RssChannelVideoEntry>>)>> =
        Mutex::new(Vec::with_capacity(unique_channels.len()));

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let channels_ref = &unique_channels;
            let next_ref = &next_idx;
            let results_ref = &probe_results;
            scope.spawn(move || {
                loop {
                    let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(ch) = channels_ref.get(idx) else {
                        break;
                    };
                    let outcome =
                        fetch_channel_rss_entries(rss_agent, rss_base_url, &ch.channel_id);
                    if let Ok(mut guard) = results_ref.lock() {
                        guard.push((idx, outcome));
                    }
                }
            });
        }
    });

    let mut ordered_probes = probe_results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    ordered_probes.sort_by_key(|(idx, _)| *idx);

    let mut rss_probed_channels = 0usize;
    let mut cid_to_vids: HashMap<String, Vec<String>> =
        HashMap::with_capacity(unique_channels.len());
    let mut all_vid_ids: Vec<String> = Vec::new();
    let mut seen_video_ids: HashSet<String> = HashSet::new();

    // Small 1h pre-filter grace margin before hitting videos.list so clock skew never drops a 23.9h hit.
    let prefilter_max_hours = max_age_days.map(|d| f64::from(d.max(1)) * 24.0 + 1.0);

    for (idx, outcome) in ordered_probes {
        let ch = unique_channels[idx];
        match outcome {
            Ok(entries) => {
                rss_probed_channels += 1;
                let mut kept = Vec::new();
                for entry in entries {
                    if let Some(limit_h) = prefilter_max_hours
                        && let Ok(dt) = DateTime::parse_from_rfc3339(entry.published_at.trim())
                    {
                        let elapsed_h = (now_utc - dt.with_timezone(&Utc)).num_seconds().max(0)
                            as f64
                            / 3_600.0;
                        if elapsed_h > limit_h {
                            continue;
                        }
                    }
                    kept.push(entry.video_id.clone());
                    if seen_video_ids.insert(entry.video_id.clone()) {
                        all_vid_ids.push(entry.video_id);
                    }
                }
                cid_to_vids.insert(ch.channel_id.clone(), kept);
            }
            Err(err) => {
                rss_failed_channels.push(RssChannelFailure {
                    channel_id: ch.channel_id.clone(),
                    channel_title: ch.channel_title.clone(),
                    error: err.to_string(),
                });
            }
        }
    }

    let mut video_pool: HashMap<String, YtVideoItem> = HashMap::new();
    if !all_vid_ids.is_empty() {
        let (fetched, v_spends) = client.videos_list(&all_vid_ids, cache)?;
        spends.extend(v_spends);
        for item in fetched {
            video_pool.insert(item.id.clone(), item);
        }
    }

    let exact_max_hours = max_age_days.map(|d| f64::from(d.max(1)) * 24.0);
    let mut updated_channels = Vec::with_capacity(normalized_watched.len());
    let mut recent_outliers: Vec<Arc<VideoOutlier>> = Vec::new();

    for orig in &normalized_watched {
        let vids = cid_to_vids
            .get(&orig.channel_id)
            .map_or(&[][..], Vec::as_slice);
        let mut recent_summaries = build_direct_upload_summaries(vids, &video_pool, 180);
        if recent_summaries.is_empty() && duration_mode != WatchlistDurationMode::LongformOnly {
            recent_summaries = build_direct_upload_summaries(
                vids,
                &video_pool,
                duration_mode.min_duration_sec().max(1),
            );
        }
        let rss_views: Vec<u64> = recent_summaries.iter().map(|u| u.views).collect();
        let rss_median = crate::scoring::compute_median_u64(&rss_views).unwrap_or(0);
        let effective_median = if orig.median_views > 0 {
            orig.median_views
        } else {
            rss_median
        };

        let inferred_title = vids
            .iter()
            .filter_map(|vid| video_pool.get(vid))
            .filter_map(|item| item.snippet.as_ref()?.channel_title.as_deref())
            .map(str::trim)
            .find(|t| !t.is_empty())
            .map(ToOwned::to_owned);

        let resolved_title =
            if orig.channel_title.trim().is_empty() || orig.channel_title == orig.channel_id {
                inferred_title.unwrap_or_else(|| orig.channel_title.clone())
            } else {
                orig.channel_title.clone()
            };
        let resolved_handle = if orig.channel_handle.trim().is_empty() {
            orig.channel_id.clone()
        } else {
            orig.channel_handle.clone()
        };
        let channel_url = if resolved_handle.starts_with('@') {
            format!("https://www.youtube.com/{resolved_handle}")
        } else {
            format!("https://www.youtube.com/channel/{}", orig.channel_id)
        };

        // Never persist a window-truncated (e.g. 24h 1-upload) RSS sample onto `WatchedChannel.median_views`,
        // which would permanently poison future outlier multipliers for curated seeds (`median_views == 0`).
        let persisted_median = if orig.median_views > 0 {
            orig.median_views
        } else if max_age_days.is_none() && recent_summaries.len() >= 5 {
            rss_median
        } else {
            0
        };

        updated_channels.push(WatchedChannel {
            channel_id: orig.channel_id.clone(),
            channel_title: resolved_title.clone(),
            channel_handle: resolved_handle.clone(),
            subs: orig.subs,
            median_views: persisted_median,
            group_name: orig.group_name.clone(),
            added_at_unix: orig.added_at_unix,
        });

        let pack_id = format!("channel:{}", orig.channel_id);
        let matched_query = format!("watchlist_rss:{resolved_handle}");
        for vid in vids {
            let Some(item) = video_pool.get(vid) else {
                continue;
            };
            let Some(cand) = build_candidate_record_inner(
                item,
                now_utc,
                1,
                &pack_id,
                "Watchlist RSS",
                &matched_query,
                SourceMode::Mined,
                duration_mode.allow_shorts_tag(),
            ) else {
                continue;
            };
            if cand.views == 0 || !duration_mode.matches_video(cand.duration_sec, &cand.title) {
                continue;
            }
            if let Some(limit_h) = exact_max_hours
                && cand.age_hours > limit_h
            {
                continue;
            }
            if check_on_topic_and_organic(
                &cand.title,
                &cand.description,
                &cand.channel_title,
                cand.views,
                cand.likes,
                "",
                false,
            )
            .is_err()
            {
                continue;
            }

            let content_style = classify_content_style(&cand.title);
            let safe_median = if effective_median > 0 {
                effective_median.max(100)
            } else {
                cand.views.max(100)
            };
            let outlier_multiplier = round2(cand.views as f64 / safe_median as f64);
            let views_to_subs = if orig.subs > 0 {
                round2(cand.views as f64 / orig.subs as f64)
            } else {
                0.0
            };
            let is_consistent_winner = orig.subs > 0
                && (effective_median as f64 / orig.subs as f64) >= 2.0
                && recent_summaries.len() >= 3;
            let effective_outlier_score = round2(outlier_multiplier.max(views_to_subs * 1.15));
            let teardown_priority_score = if content_style == crate::models::ContentStyle::Teardown
            {
                round2(effective_outlier_score * 1.15)
            } else {
                effective_outlier_score
            };

            let exact_cand_vph = if cand.views == 0 {
                0.0
            } else {
                cand.views as f64 / cand.age_hours.max(crate::scoring::MIN_VELOCITY_AGE_HOURS)
            };
            let velocity_multiplier = compute_velocity_multiplier(
                &cand.video_id,
                exact_cand_vph,
                &recent_summaries,
                duration_mode.min_duration_sec().max(1),
                now_utc,
                outlier_multiplier,
            );

            recent_outliers.push(Arc::new(VideoOutlier {
                video_id: cand.video_id,
                url: cand.url,
                title: cand.title,
                description: cand.description,
                channel_id: orig.channel_id.clone(),
                channel_title: if cand.channel_title.is_empty() {
                    resolved_title.clone()
                } else {
                    cand.channel_title
                },
                channel_handle: resolved_handle.clone(),
                channel_url: channel_url.clone(),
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
                subs: orig.subs,
                channel_video_count: 0,
                median_views: effective_median,
                recent_longform_count: recent_summaries.len(),
                outlier_multiplier,
                velocity_multiplier,
                views_to_subs,
                is_consistent_winner,
                effective_outlier_score,
                teardown_priority_score,
                recent_uploads: recent_summaries.clone(),
                is_bookmarked: false,
            }));
        }
    }

    sort_outliers(&mut recent_outliers, crate::models::SortBy::ViewsPerHour);
    Ok((
        WatchlistRefreshResult {
            updated_channels,
            recent_outliers,
            rss_probed_channels,
            rss_failed_channels,
        },
        spends,
    ))
}
