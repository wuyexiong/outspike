use super::client::{
    ApiCacheStore, ChannelsListResponse, PlaylistItemsListResponse, SearchListResponse,
    YouTubeApiClient, YtChannelItem, build_api_cache_key, is_global_youtube_api_failure,
    normalize_relevance_lang,
};
use crate::{
    CoreError, CoreResult,
    models::{QuotaSpendEntry, SearchOrder},
};
use chrono::Utc;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

const MAX_SEARCH_WORKERS: usize = 6;
const MAX_PLAYLIST_WORKERS: usize = 8;
const MAX_HANDLE_WORKERS: usize = 8;
const MAX_BATCH_CHUNK_WORKERS: usize = 6;

type SearchBatchOutput = (Vec<(String, String)>, Vec<QuotaSpendEntry>);
type PlaylistBatchOutput = (HashMap<String, Vec<String>>, Vec<QuotaSpendEntry>);
type HandleLookupMap = HashMap<String, CoreResult<Option<YtChannelItem>>>;

struct SearchJob<'a> {
    job_ix: usize,
    query: &'a str,
    vdur: &'a str,
}

impl YouTubeApiClient<'_> {
    pub(super) fn fetch_id_batches_parallel(
        &self,
        endpoint: &str,
        part: &str,
        batches: &[String],
    ) -> CoreResult<Vec<String>> {
        if batches.is_empty() {
            return Ok(Vec::new());
        }
        if batches.len() == 1 {
            let params = [("part", part), ("id", batches[0].as_str())];
            return Ok(vec![self.fetch_raw_validated(endpoint, &params)?]);
        }

        let worker_count = batches.len().min(MAX_BATCH_CHUNK_WORKERS);
        let next_idx = AtomicUsize::new(0);
        let abort_flag = AtomicBool::new(false);
        let out_mutex: Mutex<Vec<(usize, CoreResult<String>)>> =
            Mutex::new(Vec::with_capacity(batches.len()));

        std::thread::scope(|scope| {
            for _ in 0..worker_count {
                let next_ref = &next_idx;
                let abort_ref = &abort_flag;
                let out_ref = &out_mutex;
                scope.spawn(move || {
                    loop {
                        if abort_ref.load(Ordering::Relaxed) {
                            break;
                        }
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        let Some(joined) = batches.get(idx) else {
                            break;
                        };
                        let params = [("part", part), ("id", joined.as_str())];
                        let res = self.fetch_raw_validated(endpoint, &params);
                        if res.is_err() {
                            abort_ref.store(true, Ordering::Relaxed);
                        }
                        let mut guard = out_ref
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        guard.push((idx, res));
                    }
                });
            }
        });

        let mut slots: Vec<Option<CoreResult<String>>> = (0..batches.len()).map(|_| None).collect();
        for (idx, res) in out_mutex
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            slots[idx] = Some(res);
        }

        let mut bodies = Vec::with_capacity(batches.len());
        for (idx, slot) in slots.into_iter().enumerate() {
            if let Some(res) = slot {
                bodies.push(res?);
            } else {
                let params = [("part", part), ("id", batches[idx].as_str())];
                bodies.push(self.fetch_raw_validated(endpoint, &params)?);
            }
        }
        Ok(bodies)
    }
    /// Executes Stage 1 `(seed_query x duration)` `search.list` lookups with 24h cache pre-filtering
    /// and bounded `std::thread::scope` HTTP concurrency on cache misses (zero Tokio), preserving
    /// deterministic seed ordering and quota spend accounting.
    #[expect(
        clippy::too_many_arguments,
        reason = "Explicitly binds active seed queries, duration buckets, publishedAfter, language, cap, SearchOrder, cache, and progress callback."
    )]
    pub(super) fn search_list_batch<F>(
        &self,
        active_queries: &[String],
        durations: &[&str],
        published_after_rfc3339: &str,
        lang: &str,
        max_results: u32,
        search_order: SearchOrder,
        cache: &mut dyn ApiCacheStore,
        mut on_seed_progress: F,
    ) -> CoreResult<SearchBatchOutput>
    where
        F: FnMut(usize, usize),
    {
        let total_seeds = active_queries.len();
        if total_seeds == 0 || durations.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }

        let capped = max_results.clamp(1, 50).to_string();
        let norm_lang = lang.trim().to_ascii_lowercase();
        let rel_lang = normalize_relevance_lang(&norm_lang);
        let order_param = search_order.as_api_param();

        let total_jobs = total_seeds * durations.len();
        let mut resolved_bodies: Vec<Option<CoreResult<(String, bool)>>> =
            (0..total_jobs).map(|_| None).collect();
        let mut uncached_jobs: Vec<SearchJob<'_>> = Vec::new();
        let mut job_meta: Vec<(&str, String)> = Vec::with_capacity(total_jobs);

        for (seed_ix, q) in active_queries.iter().enumerate() {
            for (dur_ix, &vdur) in durations.iter().enumerate() {
                let job_ix = seed_ix * durations.len() + dur_ix;
                let params = [
                    ("part", "id"),
                    ("q", q.as_str()),
                    ("type", "video"),
                    ("videoDuration", vdur),
                    ("relevanceLanguage", rel_lang),
                    ("publishedAfter", published_after_rfc3339),
                    ("maxResults", capped.as_str()),
                    ("order", order_param),
                ];
                let cache_key = build_api_cache_key("search", &params);
                if let Some(cached_body) = cache.get_cached(&cache_key)
                    && serde_json::from_str::<SearchListResponse>(&cached_body).is_ok()
                {
                    resolved_bodies[job_ix] = Some(Ok((cached_body, true)));
                } else {
                    uncached_jobs.push(SearchJob {
                        job_ix,
                        query: q.as_str(),
                        vdur,
                    });
                }
                job_meta.push((q.as_str(), cache_key));
            }
        }

        if uncached_jobs.len() == 1 {
            on_seed_progress(1, total_seeds);
            let job = &uncached_jobs[0];
            let params = [
                ("part", "id"),
                ("q", job.query),
                ("type", "video"),
                ("videoDuration", job.vdur),
                ("relevanceLanguage", rel_lang),
                ("publishedAfter", published_after_rfc3339),
                ("maxResults", capped.as_str()),
                ("order", order_param),
            ];
            let res = self
                .fetch_raw_validated("search", &params)
                .map(|body| (body, false));
            resolved_bodies[job.job_ix] = Some(res);
        } else if uncached_jobs.len() > 1 {
            let worker_count = uncached_jobs.len().min(MAX_SEARCH_WORKERS);
            let next_idx = AtomicUsize::new(0);
            let abort_flag = AtomicBool::new(false);
            let live_results: Mutex<Vec<(usize, CoreResult<String>)>> =
                Mutex::new(Vec::with_capacity(uncached_jobs.len()));
            let capped_str = capped.as_str();
            let jobs_ref = uncached_jobs.as_slice();

            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    let next_ref = &next_idx;
                    let abort_ref = &abort_flag;
                    let out_ref = &live_results;
                    scope.spawn(move || {
                        loop {
                            if abort_ref.load(Ordering::Relaxed) {
                                break;
                            }
                            let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                            let Some(job) = jobs_ref.get(idx) else {
                                break;
                            };
                            let params = [
                                ("part", "id"),
                                ("q", job.query),
                                ("type", "video"),
                                ("videoDuration", job.vdur),
                                ("relevanceLanguage", rel_lang),
                                ("publishedAfter", published_after_rfc3339),
                                ("maxResults", capped_str),
                                ("order", order_param),
                            ];
                            let outcome = self.fetch_raw_validated("search", &params);
                            if outcome.is_err() {
                                abort_ref.store(true, Ordering::Relaxed);
                            }
                            let mut guard = out_ref
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            guard.push((job.job_ix, outcome));
                        }
                    });
                }
            });

            let collected = live_results
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (job_ix, res) in collected {
                let _ = &uncached_jobs;
                resolved_bodies[job_ix] = Some(res.map(|b| (b, false)));
            }
        }

        let mut spent_entries: Vec<QuotaSpendEntry> = Vec::new();
        let mut vid_to_query: Vec<(String, String)> = Vec::new();
        let mut seen_search_vids: HashSet<String> = HashSet::new();

        for seed_ix in 0..total_seeds {
            if uncached_jobs.len() != 1 {
                on_seed_progress(seed_ix + 1, total_seeds);
            }
            for dur_ix in 0..durations.len() {
                let job_ix = seed_ix * durations.len() + dur_ix;
                let (query_str, ref cache_key) = job_meta[job_ix];
                let Some(outcome) = resolved_bodies[job_ix].take() else {
                    // An earlier job aborted the parallel worker pool; re-run sequentially to return its exact error.
                    let vdur = durations[dur_ix];
                    let (ids, spend) = self.search_list(
                        query_str,
                        vdur,
                        published_after_rfc3339,
                        lang,
                        max_results,
                        search_order,
                        cache,
                    )?;
                    if let Some(s) = spend {
                        spent_entries.push(s);
                    }
                    for vid in ids {
                        if seen_search_vids.insert(vid.clone()) {
                            vid_to_query.push((vid, query_str.to_owned()));
                        }
                    }
                    continue;
                };

                let (body, from_cache) = outcome?;
                let parsed: SearchListResponse = if from_cache {
                    serde_json::from_str(&body)?
                } else {
                    let mut spend = QuotaSpendEntry {
                        endpoint: "search".to_owned(),
                        units: 100,
                        created_at_unix: Utc::now().timestamp(),
                        persisted: false,
                    };
                    cache.record_live_spend(&mut spend);
                    let parsed: SearchListResponse = serde_json::from_str(&body)?;
                    cache.put_cached(cache_key, "search", &body);
                    spent_entries.push(spend);
                    parsed
                };
                for vid in parsed
                    .items
                    .into_iter()
                    .filter_map(|it| it.id.and_then(|id| id.video_id))
                    .filter(|id| !id.is_empty())
                {
                    if seen_search_vids.insert(vid.clone()) {
                        vid_to_query.push((vid, query_str.to_owned()));
                    }
                }
            }
        }

        Ok((vid_to_query, spent_entries))
    }

    /// Executes batched `playlistItems.list` requests across multiple channels concurrently
    /// (`std::thread::scope`, zero Tokio) after pre-filtering `ApiCacheStore` hits, degrading
    /// per-channel 400/403/404 restrictions while propagating global quota/auth errors immediately.
    pub(super) fn playlist_items_list_for_channels(
        &self,
        channel_playlists: &[(String, String)],
        max_results: u32,
        now_unix: i64,
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<PlaylistBatchOutput> {
        if channel_playlists.is_empty() {
            return Ok((HashMap::new(), Vec::new()));
        }

        let capped = max_results.clamp(1, 50).to_string();
        let mut cid_to_vids: HashMap<String, Vec<String>> =
            HashMap::with_capacity(channel_playlists.len());
        let mut uncached: Vec<(usize, &str, &str, String)> = Vec::new();

        for (ix, (cid, playlist_id)) in channel_playlists.iter().enumerate() {
            let clean_pl = playlist_id.trim();
            if clean_pl.is_empty() {
                continue;
            }
            let params = [
                ("part", "contentDetails"),
                ("playlistId", clean_pl),
                ("maxResults", capped.as_str()),
            ];
            let cache_key = build_api_cache_key("playlistItems", &params);
            if let Some(cached_body) = cache.get_cached(&cache_key)
                && let Ok(parsed) = serde_json::from_str::<PlaylistItemsListResponse>(&cached_body)
            {
                let vids = extract_playlist_video_ids(parsed);
                cid_to_vids.insert(cid.clone(), vids);
            } else {
                uncached.push((ix, cid.as_str(), clean_pl, cache_key));
            }
        }

        let mut spends = Vec::new();
        if uncached.is_empty() {
            return Ok((cid_to_vids, spends));
        }

        let mut live_outcomes: Vec<(usize, Option<CoreResult<String>>)> =
            (0..uncached.len()).map(|i| (i, None)).collect();

        if uncached.len() == 1 {
            let (_, _, pl_id, _) = &uncached[0];
            let params = [
                ("part", "contentDetails"),
                ("playlistId", *pl_id),
                ("maxResults", capped.as_str()),
            ];
            live_outcomes[0].1 = Some(self.fetch_raw_validated("playlistItems", &params));
        } else {
            let worker_count = uncached.len().min(MAX_PLAYLIST_WORKERS);
            let next_idx = AtomicUsize::new(0);
            let abort_flag = AtomicBool::new(false);
            let results_mutex: Mutex<Vec<(usize, CoreResult<String>)>> =
                Mutex::new(Vec::with_capacity(uncached.len()));
            let capped_str = capped.as_str();
            let uncached_slice = uncached.as_slice();

            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    let next_ref = &next_idx;
                    let abort_ref = &abort_flag;
                    let out_ref = &results_mutex;
                    scope.spawn(move || {
                        loop {
                            if abort_ref.load(Ordering::Relaxed) {
                                break;
                            }
                            let slot_ix = next_ref.fetch_add(1, Ordering::Relaxed);
                            let Some((_, _, pl_id, _)) = uncached_slice.get(slot_ix) else {
                                break;
                            };
                            let params = [
                                ("part", "contentDetails"),
                                ("playlistId", *pl_id),
                                ("maxResults", capped_str),
                            ];
                            let outcome = self.fetch_raw_validated("playlistItems", &params);
                            if let Err(ref err) = outcome
                                && is_fatal_playlist_error(err)
                            {
                                abort_ref.store(true, Ordering::Relaxed);
                            }
                            let mut guard = out_ref
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            guard.push((slot_ix, outcome));
                        }
                    });
                }
            });

            let collected = results_mutex
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (slot_ix, res) in collected {
                live_outcomes[slot_ix].1 = Some(res);
            }
        }

        for (slot_ix, maybe_res) in live_outcomes {
            let (_, cid, pl_id, ref cache_key) = uncached[slot_ix];
            let outcome = if let Some(res) = maybe_res {
                res
            } else {
                let params = [
                    ("part", "contentDetails"),
                    ("playlistId", pl_id),
                    ("maxResults", capped.as_str()),
                ];
                self.fetch_raw_validated("playlistItems", &params)
            };

            match outcome {
                Ok(body) => {
                    let mut spend = QuotaSpendEntry {
                        endpoint: "playlistItems".to_owned(),
                        units: 1,
                        created_at_unix: now_unix,
                        persisted: false,
                    };
                    cache.record_live_spend(&mut spend);
                    let parsed: PlaylistItemsListResponse = serde_json::from_str(&body)?;
                    cache.put_cached(cache_key, "playlistItems", &body);
                    spends.push(spend);
                    cid_to_vids.insert(cid.to_owned(), extract_playlist_video_ids(parsed));
                }
                Err(CoreError::YoutubeApi {
                    status, ref reason, ..
                }) if matches!(status, 400 | 403 | 404)
                    && !is_global_youtube_api_failure(status, reason) =>
                {
                    if is_cacheable_empty_playlist_status(status, reason) {
                        cache.put_cached(cache_key, "playlistItems", r#"{"items":[]}"#);
                    }
                    let mut degraded_spend = QuotaSpendEntry {
                        endpoint: "playlistItems".to_owned(),
                        units: 1,
                        created_at_unix: now_unix,
                        persisted: false,
                    };
                    cache.record_live_spend(&mut degraded_spend);
                    spends.push(degraded_spend);
                    cid_to_vids.insert(cid.to_owned(), Vec::new());
                }
                Err(err) => return Err(err),
            }
        }

        Ok((cid_to_vids, spends))
    }

    /// Resolves multiple `@handle` channel lookups concurrently via bounded `std::thread::scope`
    /// workers after pre-checking `ApiCacheStore` (`1` unit per uncached unique handle).
    pub(super) fn channels_list_by_handles_batch(
        &self,
        handles: &[String],
        cache: &mut dyn ApiCacheStore,
    ) -> (HandleLookupMap, Vec<QuotaSpendEntry>) {
        if handles.is_empty() {
            return (HashMap::new(), Vec::new());
        }

        let mut unique_handles: Vec<(String, String, String)> = Vec::new();
        let mut seen_lower: HashSet<String> = HashSet::new();
        let mut results_by_lower: HashMap<String, CoreResult<Option<YtChannelItem>>> =
            HashMap::new();

        for raw in handles {
            let trimmed = raw.trim();
            let normalized = if trimmed.starts_with('@') {
                trimmed.to_owned()
            } else {
                format!("@{trimmed}")
            };
            let lower = normalized.to_ascii_lowercase();
            if normalized.len() <= 1 || !seen_lower.insert(lower.clone()) {
                continue;
            }
            let params = [
                ("part", "snippet,statistics,contentDetails"),
                ("forHandle", normalized.as_str()),
            ];
            let cache_key = build_api_cache_key("channels", &params);
            if let Some(cached_body) = cache.get_cached(&cache_key)
                && let Ok(parsed) = serde_json::from_str::<ChannelsListResponse>(&cached_body)
            {
                results_by_lower.insert(lower, Ok(parsed.items.into_iter().next()));
            } else {
                unique_handles.push((lower, normalized, cache_key));
            }
        }

        let mut spends = Vec::new();
        if unique_handles.is_empty() {
            return (results_by_lower, spends);
        }

        let mut live_bodies: Vec<Option<CoreResult<String>>> =
            (0..unique_handles.len()).map(|_| None).collect();
        let abort_err_slot: Mutex<Option<CoreError>> = Mutex::new(None);

        if unique_handles.len() == 1 {
            let (_, ref normalized, _) = unique_handles[0];
            let params = [
                ("part", "snippet,statistics,contentDetails"),
                ("forHandle", normalized.as_str()),
            ];
            live_bodies[0] = Some(self.fetch_raw_validated("channels", &params));
        } else {
            let worker_count = unique_handles.len().min(MAX_HANDLE_WORKERS);
            let next_idx = AtomicUsize::new(0);
            let abort_flag = AtomicBool::new(false);
            let consecutive_transport_errs = AtomicUsize::new(0);
            let out_mutex: Mutex<Vec<(usize, CoreResult<String>)>> =
                Mutex::new(Vec::with_capacity(unique_handles.len()));
            let slice_ref = unique_handles.as_slice();

            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    let next_ref = &next_idx;
                    let abort_ref = &abort_flag;
                    let transport_err_ref = &consecutive_transport_errs;
                    let abort_slot_ref = &abort_err_slot;
                    let out_ref = &out_mutex;
                    scope.spawn(move || {
                        loop {
                            if abort_ref.load(Ordering::Relaxed) {
                                break;
                            }
                            let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                            let Some((_, normalized, _)) = slice_ref.get(idx) else {
                                break;
                            };
                            let params = [
                                ("part", "snippet,statistics,contentDetails"),
                                ("forHandle", normalized.as_str()),
                            ];
                            let res = self.fetch_raw_validated("channels", &params);
                            match &res {
                                Ok(_) => {
                                    transport_err_ref.store(0, Ordering::Relaxed);
                                }
                                Err(CoreError::YoutubeApi {
                                    status,
                                    reason,
                                    message,
                                }) => {
                                    transport_err_ref.store(0, Ordering::Relaxed);
                                    if is_global_youtube_api_failure(*status, reason) {
                                        let mut slot = abort_slot_ref
                                            .lock()
                                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                                        if slot.is_none() {
                                            *slot = Some(CoreError::YoutubeApi {
                                                status: *status,
                                                reason: reason.clone(),
                                                message: message.clone(),
                                            });
                                        }
                                        abort_ref.store(true, Ordering::Relaxed);
                                    }
                                }
                                Err(CoreError::Http { endpoint, message }) => {
                                    let streak =
                                        transport_err_ref.fetch_add(1, Ordering::Relaxed) + 1;
                                    if streak >= 4 {
                                        let mut slot = abort_slot_ref
                                            .lock()
                                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                                        if slot.is_none() {
                                            *slot = Some(CoreError::Http {
                                                endpoint: endpoint.clone(),
                                                message: message.clone(),
                                            });
                                        }
                                        abort_ref.store(true, Ordering::Relaxed);
                                    }
                                }
                                Err(_) => {}
                            }
                            let mut guard = out_ref
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            guard.push((idx, res));
                        }
                    });
                }
            });

            let collected = out_mutex
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (idx, res) in collected {
                live_bodies[idx] = Some(res);
            }
        }

        let captured_abort = abort_err_slot
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let now_unix = Utc::now().timestamp();
        for (idx, (lower, _, cache_key)) in unique_handles.into_iter().enumerate() {
            let Some(outcome) = live_bodies[idx].take() else {
                if let Some(ref abort_err) = captured_abort {
                    results_by_lower.insert(lower, Err(clone_abort_core_error(abort_err)));
                }
                continue;
            };
            match outcome {
                Ok(body) => {
                    let mut spend = QuotaSpendEntry {
                        endpoint: "channels".to_owned(),
                        units: 1,
                        created_at_unix: now_unix,
                        persisted: false,
                    };
                    cache.record_live_spend(&mut spend);
                    match serde_json::from_str::<ChannelsListResponse>(&body) {
                        Ok(parsed) => {
                            cache.put_cached(&cache_key, "channels", &body);
                            let first = parsed.items.into_iter().next();
                            if let Some(ref item) = first
                                && !item.id.is_empty()
                                && let Ok(item_json) = serde_json::to_string(item)
                            {
                                cache.put_cached(
                                    &format!("item:channel:{}", item.id),
                                    "channel_item",
                                    &item_json,
                                );
                            }
                            spends.push(spend);
                            results_by_lower.insert(lower, Ok(first));
                        }
                        Err(err) => {
                            spends.push(spend);
                            results_by_lower.insert(lower, Err(CoreError::from(err)));
                        }
                    }
                }
                Err(err) => {
                    results_by_lower.insert(lower, Err(err));
                }
            }
        }

        (results_by_lower, spends)
    }
}

fn clone_abort_core_error(err: &CoreError) -> CoreError {
    match err {
        CoreError::YoutubeApi {
            status,
            reason,
            message,
        } => CoreError::YoutubeApi {
            status: *status,
            reason: reason.clone(),
            message: message.clone(),
        },
        CoreError::Http { endpoint, message } => CoreError::Http {
            endpoint: endpoint.clone(),
            message: message.clone(),
        },
        other => CoreError::Http {
            endpoint: "channels".to_owned(),
            message: other.to_string(),
        },
    }
}

pub(super) fn is_cacheable_empty_playlist_status(status: u16, reason: &str) -> bool {
    (status == 404 && reason != "http_error")
        || (status == 400 && reason == "playlistOperationUnsupported")
        || (status == 403 && !is_global_youtube_api_failure(status, reason))
}

fn is_fatal_playlist_error(err: &CoreError) -> bool {
    match err {
        CoreError::YoutubeApi { status, reason, .. } => {
            !matches!(*status, 400 | 403 | 404) || is_global_youtube_api_failure(*status, reason)
        }
        _ => true,
    }
}

fn extract_playlist_video_ids(parsed: PlaylistItemsListResponse) -> Vec<String> {
    parsed
        .items
        .into_iter()
        .filter_map(|it| it.content_details.and_then(|cd| cd.video_id))
        .filter(|id| !id.is_empty())
        .collect()
}
