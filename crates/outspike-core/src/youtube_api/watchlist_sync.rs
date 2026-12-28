use super::{
    client::{ApiCacheStore, YouTubeApiClient, YtVideoItem},
    direct_lookup::{
        ChannelLookupRef, DirectChannelMeta, assemble_direct_outlier,
        build_direct_upload_summaries, clean_channel_handle, extract_direct_channel_meta,
    },
    funnel::build_candidate_record_inner,
    watchlist_rss::RssChannelFailure,
};
use crate::{
    CoreResult,
    models::{QuotaSpendEntry, SourceMode, VideoOutlier, WatchedChannel, WatchlistDurationMode},
    scoring::{check_on_topic_and_organic, sort_outliers},
};
use chrono::{DateTime, Utc};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use ureq::Agent;

/// Output of an active Watchlist sync pass (deep `playlistItems.list` or 0-quota RSS fast scan).
#[derive(Clone, Debug, PartialEq)]
pub struct WatchlistRefreshResult {
    pub updated_channels: Vec<WatchedChannel>,
    pub recent_outliers: Vec<Arc<VideoOutlier>>,
    pub rss_probed_channels: usize,
    pub rss_failed_channels: Vec<RssChannelFailure>,
}

/// Output of batch-resolving `@handle` and `UC...` channel references for Watchlist import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchResolveChannelsResult {
    pub resolved: Vec<WatchedChannel>,
    pub failed_inputs: Vec<(String, String)>,
}

pub(super) struct HandleStubResolution {
    pub normalized: Vec<WatchedChannel>,
    pub failures: Vec<RssChannelFailure>,
    pub fatal_error: Option<crate::CoreError>,
}

fn clone_fatal_handle_error(err: &crate::CoreError) -> Option<crate::CoreError> {
    match err {
        crate::CoreError::YoutubeApi {
            status,
            reason,
            message,
        } if super::client::is_global_youtube_api_failure(*status, reason) => {
            Some(crate::CoreError::YoutubeApi {
                status: *status,
                reason: reason.clone(),
                message: message.clone(),
            })
        }
        crate::CoreError::Http { endpoint, message } => Some(crate::CoreError::Http {
            endpoint: endpoint.clone(),
            message: message.clone(),
        }),
        _ => None,
    }
}

pub(super) fn resolve_pending_handle_stubs_in_watchlist(
    client: &YouTubeApiClient<'_>,
    watched: &[WatchedChannel],
    cache: &mut dyn ApiCacheStore,
    spends: &mut Vec<QuotaSpendEntry>,
) -> HandleStubResolution {
    if !watched.iter().any(WatchedChannel::is_handle_stub) {
        return HandleStubResolution {
            normalized: watched.to_vec(),
            failures: Vec::new(),
            fatal_error: None,
        };
    }

    let mut normalized = Vec::with_capacity(watched.len());
    let mut failures = Vec::new();
    let mut fatal_error: Option<crate::CoreError> = None;
    let stub_handles: Vec<String> = watched
        .iter()
        .filter(|ch| ch.is_handle_stub())
        .filter_map(|ch| {
            clean_channel_handle(&ch.channel_handle)
                .or_else(|| clean_channel_handle(&ch.channel_id))
        })
        .collect();

    let (handle_outcomes, handle_spends) =
        client.channels_list_by_handles_batch(&stub_handles, cache);
    spends.extend(handle_spends);

    for ch in watched {
        if !ch.is_handle_stub() {
            normalized.push(ch.clone());
            continue;
        }
        let Some(handle) = clean_channel_handle(&ch.channel_handle)
            .or_else(|| clean_channel_handle(&ch.channel_id))
        else {
            failures.push(RssChannelFailure {
                channel_id: ch.channel_id.clone(),
                channel_title: ch.channel_title.clone(),
                error: "invalid YouTube @handle stub".to_owned(),
            });
            normalized.push(ch.clone());
            continue;
        };
        let lower_key = handle.to_ascii_lowercase();
        match handle_outcomes.get(&lower_key) {
            Some(Ok(Some(item))) => {
                let meta = extract_direct_channel_meta(item);
                normalized.push(WatchedChannel {
                    channel_id: meta.channel_id,
                    channel_title: meta.channel_title,
                    channel_handle: meta.handle,
                    subs: if meta.subs > 0 { meta.subs } else { ch.subs },
                    median_views: ch.median_views,
                    group_name: ch.group_name.clone(),
                    added_at_unix: ch.added_at_unix,
                });
            }
            Some(Ok(None)) | None => {
                failures.push(RssChannelFailure {
                    channel_id: ch.channel_id.clone(),
                    channel_title: ch.channel_title.clone(),
                    error: format!("YouTube channel handle `{handle}` not found"),
                });
                normalized.push(ch.clone());
            }
            Some(Err(err)) => {
                if fatal_error.is_none() {
                    fatal_error = clone_fatal_handle_error(err);
                }
                failures.push(RssChannelFailure {
                    channel_id: ch.channel_id.clone(),
                    channel_title: ch.channel_title.clone(),
                    error: err.to_string(),
                });
                normalized.push(ch.clone());
            }
        }
    }

    // Deduplicate if an upgraded `@handle` collided with an already-present `UC...` row.
    let mut deduped: Vec<WatchedChannel> = Vec::with_capacity(normalized.len());
    let mut idx_by_cid: HashMap<String, usize> = HashMap::with_capacity(normalized.len());
    for ch in normalized {
        let key = if ch.is_handle_stub() {
            ch.channel_id.to_ascii_lowercase()
        } else {
            ch.channel_id.clone()
        };
        if let Some(&ix) = idx_by_cid.get(&key) {
            let existing = &mut deduped[ix];
            if existing.group_name.trim().is_empty() && !ch.group_name.trim().is_empty() {
                existing.group_name = ch.group_name;
            }
            if existing.median_views == 0 && ch.median_views > 0 {
                existing.median_views = ch.median_views;
            }
            if existing.subs == 0 && ch.subs > 0 {
                existing.subs = ch.subs;
            }
        } else {
            let ix = deduped.len();
            deduped.push(ch);
            idx_by_cid.insert(key, ix);
        }
    }

    HandleStubResolution {
        normalized: deduped,
        failures,
        fatal_error,
    }
}

/// Actively refreshes tracked Watchlist channels in batched quota-saving calls
/// (`1` unit per 50 channels + `1` unit per channel `playlistItems.list(<=50)` + `1` unit per 50 videos),
/// returning updated channel stats (`subs`, `median_views`, preserving `group_name`) and freshly
/// scored uploads according to `duration_mode`.
pub fn refresh_watchlist_channels(
    agent: &Agent,
    api_key: &str,
    watched: &[WatchedChannel],
    per_channel_uploads: u32,
    duration_mode: WatchlistDurationMode,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(WatchlistRefreshResult, Vec<QuotaSpendEntry>)> {
    let client = YouTubeApiClient::new(agent, api_key)?;
    refresh_watchlist_channels_with_client(
        &client,
        watched,
        per_channel_uploads,
        duration_mode,
        Utc::now(),
        cache,
    )
}

/// Testable Watchlist active refresh pipeline accepting a custom `YouTubeApiClient` and clock.
pub fn refresh_watchlist_channels_with_client(
    client: &YouTubeApiClient<'_>,
    watched: &[WatchedChannel],
    per_channel_uploads: u32,
    duration_mode: WatchlistDurationMode,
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
        failures: stub_failures,
        fatal_error: stub_fatal_error,
    } = resolve_pending_handle_stubs_in_watchlist(client, watched, cache, &mut spends);
    if let Some(err) = stub_fatal_error {
        return Err(err);
    }
    let mut channel_ids: Vec<String> = Vec::with_capacity(normalized_watched.len());
    let mut seen_cids: HashSet<String> = HashSet::with_capacity(normalized_watched.len());
    for ch in &normalized_watched {
        if !ch.channel_id.trim().is_empty()
            && !ch.is_handle_stub()
            && seen_cids.insert(ch.channel_id.clone())
        {
            channel_ids.push(ch.channel_id.clone());
        }
    }

    let (ch_items, ch_spends) = if channel_ids.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        client.channels_list(&channel_ids, cache)?
    };
    spends.extend(ch_spends);

    let mut meta_by_cid: HashMap<String, DirectChannelMeta> =
        HashMap::with_capacity(ch_items.len());
    for item in ch_items {
        let meta = extract_direct_channel_meta(&item);
        meta_by_cid.insert(meta.channel_id.clone(), meta);
    }

    let capped_uploads = per_channel_uploads.clamp(5, 50);
    let channel_playlists: Vec<(String, String)> = channel_ids
        .iter()
        .filter_map(|cid| {
            let meta = meta_by_cid.get(cid)?;
            (!meta.uploads_playlist.is_empty())
                .then(|| (cid.clone(), meta.uploads_playlist.clone()))
        })
        .collect();
    let (cid_to_vids, pl_spends) = client.playlist_items_list_for_channels(
        &channel_playlists,
        capped_uploads,
        now_utc.timestamp(),
        cache,
    )?;
    spends.extend(pl_spends);

    let mut all_vid_ids: Vec<String> = Vec::new();
    let mut seen_video_ids: HashSet<String> = HashSet::new();
    for cid in &channel_ids {
        if let Some(vids) = cid_to_vids.get(cid) {
            for vid in vids {
                if seen_video_ids.insert(vid.clone()) {
                    all_vid_ids.push(vid.clone());
                }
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

    let mut updated_channels = Vec::with_capacity(normalized_watched.len());
    let mut recent_outliers: Vec<Arc<VideoOutlier>> = Vec::new();

    for orig in &normalized_watched {
        let Some(meta) = meta_by_cid.get(&orig.channel_id) else {
            updated_channels.push(orig.clone());
            continue;
        };
        let vids = cid_to_vids
            .get(&orig.channel_id)
            .map_or(&[][..], Vec::as_slice);
        let mut recent_summaries = build_direct_upload_summaries(vids, &video_pool, 180);
        let min_baseline_dur = if recent_summaries.is_empty()
            && duration_mode != WatchlistDurationMode::LongformOnly
        {
            let fallback_min = duration_mode.min_duration_sec().max(1);
            recent_summaries = build_direct_upload_summaries(vids, &video_pool, fallback_min);
            fallback_min
        } else {
            180
        };
        let all_views: Vec<u64> = recent_summaries.iter().map(|u| u.views).collect();
        let fresh_median =
            crate::scoring::compute_median_u64(&all_views).unwrap_or(orig.median_views);
        let baseline_15: Vec<_> = recent_summaries.into_iter().take(15).collect();

        updated_channels.push(WatchedChannel {
            channel_id: meta.channel_id.clone(),
            channel_title: meta.channel_title.clone(),
            channel_handle: meta.handle.clone(),
            subs: meta.subs,
            median_views: fresh_median,
            group_name: orig.group_name.clone(),
            added_at_unix: orig.added_at_unix,
        });

        let pack_id = format!("channel:{}", meta.channel_id);
        let matched_query = format!("watchlist:{}", meta.handle);
        for vid in vids {
            let Some(item) = video_pool.get(vid) else {
                continue;
            };
            let Some(cand) = build_candidate_record_inner(
                item,
                now_utc,
                30,
                &pack_id,
                "Watchlist",
                &matched_query,
                SourceMode::Mined,
                duration_mode.allow_shorts_tag(),
            ) else {
                continue;
            };
            if cand.views == 0 || !duration_mode.matches_video(cand.duration_sec, &cand.title) {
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
            recent_outliers.push(assemble_direct_outlier(
                cand,
                meta,
                baseline_15.clone(),
                min_baseline_dur,
                now_utc,
            ));
        }
    }

    sort_outliers(&mut recent_outliers, crate::models::SortBy::ViewsPerDay);
    Ok((
        WatchlistRefreshResult {
            updated_channels,
            recent_outliers,
            rss_probed_channels: 0,
            rss_failed_channels: stub_failures,
        },
        spends,
    ))
}

/// Resolves a batch of `@handle` and `UC...` channel references into persisted [`WatchedChannel`]
/// records (`1` unit per 50 `UC...` IDs + `1` unit per `@handle`, 24h cached).
pub fn resolve_channels_for_watchlist(
    agent: &Agent,
    api_key: &str,
    requests: &[(ChannelLookupRef, String)],
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(BatchResolveChannelsResult, Vec<QuotaSpendEntry>)> {
    let client = YouTubeApiClient::new(agent, api_key)?;
    resolve_channels_for_watchlist_with_client(&client, requests, Utc::now(), cache)
}

/// Testable batch channel resolver accepting a custom `YouTubeApiClient` and clock.
pub fn resolve_channels_for_watchlist_with_client(
    client: &YouTubeApiClient<'_>,
    requests: &[(ChannelLookupRef, String)],
    now_utc: DateTime<Utc>,
    cache: &mut dyn ApiCacheStore,
) -> CoreResult<(BatchResolveChannelsResult, Vec<QuotaSpendEntry>)> {
    if requests.is_empty() {
        return Ok((
            BatchResolveChannelsResult {
                resolved: Vec::new(),
                failed_inputs: Vec::new(),
            },
            Vec::new(),
        ));
    }

    let mut spends = Vec::new();
    let mut id_requests: Vec<(String, String)> = Vec::new();
    let mut handle_requests: Vec<(String, String)> = Vec::new();
    for (lookup, group) in requests {
        let clean_group = group.trim().to_owned();
        match lookup {
            ChannelLookupRef::Id(cid) => id_requests.push((cid.clone(), clean_group)),
            ChannelLookupRef::Handle(handle) => handle_requests.push((handle.clone(), clean_group)),
        }
    }

    let mut resolved = Vec::with_capacity(requests.len());
    let mut failed_inputs = Vec::new();
    let mut seen_cids: HashSet<String> = HashSet::new();
    let added_at_unix = now_utc.timestamp();

    if !id_requests.is_empty() {
        let batch_ids: Vec<String> = id_requests.iter().map(|(cid, _)| cid.clone()).collect();
        let (items, ch_spends) = client.channels_list(&batch_ids, cache)?;
        spends.extend(ch_spends);
        let mut by_id: HashMap<String, DirectChannelMeta> = HashMap::with_capacity(items.len());
        for item in items {
            let meta = extract_direct_channel_meta(&item);
            by_id.insert(meta.channel_id.clone(), meta);
        }
        for (cid, group_name) in id_requests {
            if let Some(meta) = by_id.get(&cid) {
                if seen_cids.insert(meta.channel_id.clone()) {
                    resolved.push(WatchedChannel {
                        channel_id: meta.channel_id.clone(),
                        channel_title: meta.channel_title.clone(),
                        channel_handle: meta.handle.clone(),
                        subs: meta.subs,
                        median_views: 0,
                        group_name,
                        added_at_unix,
                    });
                }
            } else {
                failed_inputs.push((cid, "YouTube channel not found".to_owned()));
            }
        }
    }

    if !handle_requests.is_empty() {
        let raw_handles: Vec<String> = handle_requests.iter().map(|(h, _)| h.clone()).collect();
        let (handle_outcomes, h_spends) =
            client.channels_list_by_handles_batch(&raw_handles, cache);
        spends.extend(h_spends);
        let mut fatal_handle_err: Option<crate::CoreError> = None;
        for (handle, group_name) in handle_requests {
            let trimmed = handle.trim();
            let normalized = if trimmed.starts_with('@') {
                trimmed.to_ascii_lowercase()
            } else {
                format!("@{}", trimmed.to_ascii_lowercase())
            };
            match handle_outcomes.get(&normalized) {
                Some(Ok(Some(item))) => {
                    let meta = extract_direct_channel_meta(item);
                    if seen_cids.insert(meta.channel_id.clone()) {
                        resolved.push(WatchedChannel {
                            channel_id: meta.channel_id,
                            channel_title: meta.channel_title,
                            channel_handle: meta.handle,
                            subs: meta.subs,
                            median_views: 0,
                            group_name,
                            added_at_unix,
                        });
                    }
                }
                Some(Ok(None)) | None => {
                    failed_inputs.push((handle, "YouTube channel handle not found".to_owned()));
                }
                Some(Err(err)) => {
                    if fatal_handle_err.is_none() {
                        fatal_handle_err = clone_fatal_handle_error(err);
                    }
                    failed_inputs.push((handle, err.to_string()));
                }
            }
        }
        if resolved.is_empty()
            && let Some(err) = fatal_handle_err
        {
            return Err(err);
        }
    }

    Ok((
        BatchResolveChannelsResult {
            resolved,
            failed_inputs,
        },
        spends,
    ))
}
