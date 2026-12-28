use super::YOUTUBE_API_BASE;
use crate::{
    CoreError, CoreResult,
    models::{HotComment, QuotaSpendEntry, SearchOrder},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
};
use ureq::Agent;

/// Pluggable 24-hour API response cache interface so `outspike-core` stays storage-agnostic.
pub trait ApiCacheStore {
    fn get_cached(&mut self, cache_key: &str) -> Option<String>;
    fn put_cached(&mut self, cache_key: &str, endpoint: &str, response_json: &str);
    /// Immediately records a live YouTube Data API v3 quota expenditure when backed by a persistent
    /// ledger (setting `entry.persisted = true`) so partial multi-stage failures never drop spent units.
    fn record_live_spend(&mut self, _entry: &mut QuotaSpendEntry) {}
}

/// No-op cache implementation when running statelessly without SQLite backing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopApiCache;

impl ApiCacheStore for NoopApiCache {
    fn get_cached(&mut self, _cache_key: &str) -> Option<String> {
        None
    }

    fn put_cached(&mut self, _cache_key: &str, _endpoint: &str, _response_json: &str) {}
}

/// In-memory cache store useful for deterministic unit testing of the 4-stage funnel.
#[derive(Clone, Debug, Default)]
pub struct MemoryApiCache {
    pub entries: HashMap<String, String>,
}

impl ApiCacheStore for MemoryApiCache {
    fn get_cached(&mut self, cache_key: &str) -> Option<String> {
        self.entries.get(cache_key).cloned()
    }

    fn put_cached(&mut self, cache_key: &str, _endpoint: &str, response_json: &str) {
        self.entries
            .insert(cache_key.to_owned(), response_json.to_owned());
    }
}

/// Percent-encodes a URL query component per RFC 3986.
pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Constructs a canonical cache key (excluding API key) for 24h response caching.
pub fn build_api_cache_key(endpoint: &str, params: &[(&str, &str)]) -> String {
    let mut sorted: BTreeMap<&str, &str> = BTreeMap::new();
    for &(k, v) in params {
        if k != "key" && !v.is_empty() {
            sorted.insert(k, v);
        }
    }
    let mut query = String::new();
    for (idx, (k, v)) in sorted.into_iter().enumerate() {
        if idx > 0 {
            query.push('&');
        }
        query.push_str(&percent_encode_query(k));
        query.push('=');
        query.push_str(&percent_encode_query(v));
    }
    format!("{endpoint}?{query}")
}

pub(super) fn build_request_url(
    base_url: &str,
    endpoint: &str,
    params: &[(&str, &str)],
    api_key: &str,
) -> String {
    let mut pairs: Vec<(&str, &str)> = params
        .iter()
        .copied()
        .filter(|(_, v)| !v.is_empty())
        .collect();
    pairs.push(("key", api_key));

    let mut url = format!("{}/{endpoint}?", base_url.trim_end_matches('/'));
    for (idx, (k, v)) in pairs.into_iter().enumerate() {
        if idx > 0 {
            url.push('&');
        }
        url.push_str(&percent_encode_query(k));
        url.push('=');
        url.push_str(&percent_encode_query(v));
    }
    url
}

#[derive(Debug, Deserialize)]
struct YtApiErrorEnvelope {
    error: Option<YtApiErrorBody>,
}

#[derive(Debug, Deserialize)]
struct YtApiErrorBody {
    message: Option<String>,
    errors: Option<Vec<YtApiErrorDetail>>,
}

#[derive(Debug, Deserialize)]
struct YtApiErrorDetail {
    reason: Option<String>,
}

fn redact_secret(text: &str, secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return text.to_owned();
    }
    let encoded = percent_encode_query(trimmed);
    let step1 = text.replace(trimmed, "[REDACTED]");
    if encoded == trimmed {
        step1
    } else {
        step1.replace(&encoded, "[REDACTED]")
    }
}

fn parse_youtube_error(status: u16, body: &str, api_key: &str) -> CoreError {
    if let Ok(parsed) = serde_json::from_str::<YtApiErrorEnvelope>(body)
        && let Some(err) = parsed.error
    {
        let reason = err
            .errors
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|d| d.reason.clone())
            .unwrap_or_else(|| "youtube_api_error".to_owned());
        let raw_msg = err.message.unwrap_or_else(|| body.to_owned());
        let message = redact_secret(&raw_msg, api_key);
        return CoreError::YoutubeApi {
            status,
            reason,
            message,
        };
    }
    let snippet: String = body.chars().take(300).collect();
    CoreError::YoutubeApi {
        status,
        reason: "http_error".to_owned(),
        message: redact_secret(&snippet, api_key),
    }
}

/// Returns `true` when a YouTube Data API v3 failure reflects a global key, quota, rate-limit,
/// proxy, or server error that must abort multi-channel scans immediately rather than degrading
/// a single channel's `playlistItems.list` baseline.
pub(super) fn is_global_youtube_api_failure(status: u16, reason: &str) -> bool {
    status == 401
        || status == 429
        || status >= 500
        || reason == "http_error"
        || matches!(
            reason,
            "quotaExceeded"
                | "dailyLimitExceeded"
                | "dailyLimitExceededUnreg"
                | "rateLimitExceeded"
                | "userRateLimitExceeded"
                | "concurrentLimitExceeded"
                | "keyInvalid"
                | "keyExpired"
                | "accessNotConfigured"
                | "ipRefererBlocked"
                | "sslRequired"
                | "authError"
                | "unauthorized"
                | "insufficientPermissions"
        )
}

// ── Strongly-Typed YouTube Data API v3 Wire Payloads ──

#[derive(Debug, Deserialize)]
pub(super) struct SearchListResponse {
    #[serde(default)]
    pub(super) items: Vec<SearchItem>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SearchItem {
    pub(super) id: Option<SearchItemId>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SearchItemId {
    pub(super) video_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VideosListResponse {
    #[serde(default)]
    pub items: Vec<YtVideoItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YtVideoItem {
    pub id: String,
    pub snippet: Option<YtVideoSnippet>,
    pub content_details: Option<YtVideoContentDetails>,
    pub statistics: Option<YtVideoStatistics>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YtVideoSnippet {
    pub published_at: Option<String>,
    pub channel_id: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub channel_title: Option<String>,
    pub default_language: Option<String>,
    pub default_audio_language: Option<String>,
    pub thumbnails: Option<YtThumbnails>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct YtThumbnails {
    pub maxres: Option<YtThumbUrl>,
    pub standard: Option<YtThumbUrl>,
    pub high: Option<YtThumbUrl>,
    pub medium: Option<YtThumbUrl>,
    pub default: Option<YtThumbUrl>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct YtThumbUrl {
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct YtVideoContentDetails {
    pub duration: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YtVideoStatistics {
    pub view_count: Option<String>,
    pub like_count: Option<String>,
    pub comment_count: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChannelsListResponse {
    #[serde(default)]
    pub items: Vec<YtChannelItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YtChannelItem {
    pub id: String,
    pub snippet: Option<YtChannelSnippet>,
    pub statistics: Option<YtChannelStatistics>,
    pub content_details: Option<YtChannelContentDetails>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YtChannelSnippet {
    pub title: Option<String>,
    pub custom_url: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YtChannelStatistics {
    pub subscriber_count: Option<String>,
    pub hidden_subscriber_count: Option<bool>,
    pub video_count: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YtChannelContentDetails {
    pub related_playlists: Option<YtRelatedPlaylists>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct YtRelatedPlaylists {
    pub uploads: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct PlaylistItemsListResponse {
    #[serde(default)]
    pub(super) items: Vec<PlaylistItemNode>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlaylistItemNode {
    pub(super) content_details: Option<PlaylistItemContentDetails>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlaylistItemContentDetails {
    pub(super) video_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CommentThreadsListResponse {
    #[serde(default)]
    items: Vec<CommentThreadNode>,
}

#[derive(Debug, Deserialize)]
struct CommentThreadNode {
    id: Option<String>,
    snippet: Option<CommentThreadSnippet>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommentThreadSnippet {
    total_reply_count: Option<u32>,
    top_level_comment: Option<TopLevelCommentNode>,
}

#[derive(Debug, Deserialize)]
struct TopLevelCommentNode {
    id: Option<String>,
    snippet: Option<CommentBodySnippet>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommentBodySnippet {
    author_display_name: Option<String>,
    text_display: Option<String>,
    text_original: Option<String>,
    like_count: Option<u64>,
    published_at: Option<String>,
}

pub(super) fn normalize_relevance_lang(norm_lang: &str) -> &str {
    match norm_lang {
        "" | "any" => "",
        "zh-cn" | "zh_cn" | "zh-sg" | "zh-hans" => "zh-Hans",
        "zh-tw" | "zh_tw" | "zh-hk" | "zh-mo" | "zh-hant" => "zh-Hant",
        other => other,
    }
}

fn has_top_level_error_hint(body: &str) -> bool {
    let trimmed = body.trim_start();
    match trimmed.find("\"items\"") {
        Some(items_pos) => trimmed[..items_pos].contains("\"error\""),
        None => trimmed.contains("\"error\""),
    }
}

/// High-efficiency YouTube Data API v3 client backed by a shared `ureq::Agent`.
pub struct YouTubeApiClient<'a> {
    agent: &'a Agent,
    api_key: &'a str,
    base_url: &'a str,
}

impl<'a> YouTubeApiClient<'a> {
    pub fn new(agent: &'a Agent, api_key: &'a str) -> CoreResult<Self> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidInput(
                "YouTube Data API key must not be empty".to_owned(),
            ));
        }
        Ok(Self {
            agent,
            api_key: trimmed,
            base_url: YOUTUBE_API_BASE,
        })
    }

    #[must_use]
    pub fn with_base_url(mut self, base_url: &'a str) -> Self {
        self.base_url = base_url;
        self
    }

    pub(super) fn fetch_raw_validated(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
    ) -> CoreResult<String> {
        let url = build_request_url(self.base_url, endpoint, params, self.api_key);
        let resp = self
            .agent
            .get(&url)
            .header("Accept", "application/json")
            .call()
            .map_err(|e| CoreError::Http {
                endpoint: endpoint.to_owned(),
                message: redact_secret(&e.to_string(), self.api_key),
            })?;

        let status = resp.status().as_u16();
        let body = resp
            .into_body()
            .read_to_string()
            .map_err(|e| CoreError::Http {
                endpoint: endpoint.to_owned(),
                message: redact_secret(&e.to_string(), self.api_key),
            })?;

        if !(200..300).contains(&status) {
            return Err(parse_youtube_error(status, &body, self.api_key));
        }

        // Fast header scan avoids a redundant full-document serde_json pass over 300 KB payloads
        // while catching any 2xx JSON payload carrying a top-level YouTube `"error"` object.
        if has_top_level_error_hint(&body)
            && let Ok(env) = serde_json::from_str::<YtApiErrorEnvelope>(&body)
            && env.error.is_some()
        {
            return Err(parse_youtube_error(status, &body, self.api_key));
        }

        Ok(body)
    }

    fn get_json_typed<T: serde::de::DeserializeOwned>(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
        quota_cost: u32,
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(T, Option<QuotaSpendEntry>)> {
        let cache_key = build_api_cache_key(endpoint, params);
        if let Some(cached_body) = cache.get_cached(&cache_key)
            && let Ok(parsed) = serde_json::from_str::<T>(&cached_body)
        {
            return Ok((parsed, None));
        }

        let body = self.fetch_raw_validated(endpoint, params)?;

        let mut spend = QuotaSpendEntry {
            endpoint: endpoint.to_owned(),
            units: quota_cost,
            created_at_unix: Utc::now().timestamp(),
            persisted: false,
        };
        cache.record_live_spend(&mut spend);

        let parsed: T = serde_json::from_str(&body)?;
        cache.put_cached(&cache_key, endpoint, &body);
        Ok((parsed, Some(spend)))
    }

    /// `search.list` (`part=id`, `maxResults<=50`, costs 100 units on cache miss).
    #[expect(
        clippy::too_many_arguments,
        reason = "Explicitly binds query, duration bucket, publishedAfter, language, cap, SearchOrder, and ApiCacheStore so cache keys isolate relevance vs viewCount."
    )]
    pub fn search_list(
        &self,
        query: &str,
        video_duration: &str,
        published_after_rfc3339: &str,
        lang: &str,
        max_results: u32,
        search_order: SearchOrder,
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Vec<String>, Option<QuotaSpendEntry>)> {
        let capped = max_results.clamp(1, 50).to_string();
        let norm_lang = lang.trim().to_ascii_lowercase();
        let rel_lang = normalize_relevance_lang(&norm_lang);

        let params = [
            ("part", "id"),
            ("q", query),
            ("type", "video"),
            ("videoDuration", video_duration),
            ("relevanceLanguage", rel_lang),
            ("publishedAfter", published_after_rfc3339),
            ("maxResults", capped.as_str()),
            ("order", search_order.as_api_param()),
        ];

        let (parsed, spend): (SearchListResponse, _) =
            self.get_json_typed("search", &params, 100, cache)?;
        let ids = parsed
            .items
            .into_iter()
            .filter_map(|it| it.id.and_then(|id| id.video_id))
            .filter(|id| !id.is_empty())
            .collect();
        Ok((ids, spend))
    }

    /// `videos.list` (`part=snippet,contentDetails,statistics`), automatically batched in chunks of 50 (1 unit/batch),
    /// with per-video item cache reuse across permuted batches and concurrent multi-chunk fetching.
    pub fn videos_list(
        &self,
        video_ids: &[String],
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Vec<YtVideoItem>, Vec<QuotaSpendEntry>)> {
        const PART: &str = "snippet,contentDetails,statistics";
        let mut all_items = Vec::with_capacity(video_ids.len());
        let mut spends = Vec::new();
        let mut seen_requested: HashSet<&str> = HashSet::with_capacity(video_ids.len());
        let mut missing_ids: Vec<String> = Vec::new();

        for batch in video_ids.chunks(50) {
            if batch.is_empty() {
                continue;
            }
            let joined = batch.join(",");
            let params = [("part", PART), ("id", joined.as_str())];
            let batch_key = build_api_cache_key("videos", &params);
            if let Some(cached_body) = cache.get_cached(&batch_key)
                && let Ok(parsed) = serde_json::from_str::<VideosListResponse>(&cached_body)
            {
                all_items.extend(parsed.items);
                continue;
            }

            for vid in batch {
                let clean = vid.trim();
                if clean.is_empty() || !seen_requested.insert(clean) {
                    continue;
                }
                let item_key = format!("item:video:{clean}");
                if let Some(item_body) = cache.get_cached(&item_key)
                    && let Ok(item) = serde_json::from_str::<YtVideoItem>(&item_body)
                {
                    all_items.push(item);
                } else {
                    missing_ids.push(clean.to_owned());
                }
            }
        }

        if !missing_ids.is_empty() {
            let joined_batches: Vec<String> = missing_ids.chunks(50).map(|c| c.join(",")).collect();
            let raw_bodies = self.fetch_id_batches_parallel("videos", PART, &joined_batches)?;
            let now_unix = Utc::now().timestamp();

            for (joined, body) in joined_batches.iter().zip(raw_bodies) {
                let mut spend = QuotaSpendEntry {
                    endpoint: "videos".to_owned(),
                    units: 1,
                    created_at_unix: now_unix,
                    persisted: false,
                };
                cache.record_live_spend(&mut spend);
                let parsed: VideosListResponse = serde_json::from_str(&body)?;
                let params = [("part", PART), ("id", joined.as_str())];
                let batch_key = build_api_cache_key("videos", &params);
                cache.put_cached(&batch_key, "videos", &body);
                for item in &parsed.items {
                    if !item.id.is_empty()
                        && let Ok(item_json) = serde_json::to_string(item)
                    {
                        cache.put_cached(
                            &format!("item:video:{}", item.id),
                            "video_item",
                            &item_json,
                        );
                    }
                }
                spends.push(spend);
                all_items.extend(parsed.items);
            }
        }

        Ok((all_items, spends))
    }

    /// `channels.list` (`part=snippet,statistics,contentDetails`), automatically batched in chunks of 50 (1 unit/batch),
    /// with per-channel item cache reuse across permuted batches and concurrent multi-chunk fetching.
    pub fn channels_list(
        &self,
        channel_ids: &[String],
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Vec<YtChannelItem>, Vec<QuotaSpendEntry>)> {
        const PART: &str = "snippet,statistics,contentDetails";
        let mut all_items = Vec::with_capacity(channel_ids.len());
        let mut spends = Vec::new();
        let mut seen_requested: HashSet<&str> = HashSet::with_capacity(channel_ids.len());
        let mut missing_ids: Vec<String> = Vec::new();

        for batch in channel_ids.chunks(50) {
            if batch.is_empty() {
                continue;
            }
            let joined = batch.join(",");
            let params = [("part", PART), ("id", joined.as_str())];
            let batch_key = build_api_cache_key("channels", &params);
            if let Some(cached_body) = cache.get_cached(&batch_key)
                && let Ok(parsed) = serde_json::from_str::<ChannelsListResponse>(&cached_body)
            {
                all_items.extend(parsed.items);
                continue;
            }

            for cid in batch {
                let clean = cid.trim();
                if clean.is_empty() || !seen_requested.insert(clean) {
                    continue;
                }
                let item_key = format!("item:channel:{clean}");
                if let Some(item_body) = cache.get_cached(&item_key)
                    && let Ok(item) = serde_json::from_str::<YtChannelItem>(&item_body)
                {
                    all_items.push(item);
                } else {
                    missing_ids.push(clean.to_owned());
                }
            }
        }

        if !missing_ids.is_empty() {
            let joined_batches: Vec<String> = missing_ids.chunks(50).map(|c| c.join(",")).collect();
            let raw_bodies = self.fetch_id_batches_parallel("channels", PART, &joined_batches)?;
            let now_unix = Utc::now().timestamp();

            for (joined, body) in joined_batches.iter().zip(raw_bodies) {
                let mut spend = QuotaSpendEntry {
                    endpoint: "channels".to_owned(),
                    units: 1,
                    created_at_unix: now_unix,
                    persisted: false,
                };
                cache.record_live_spend(&mut spend);
                let parsed: ChannelsListResponse = serde_json::from_str(&body)?;
                let params = [("part", PART), ("id", joined.as_str())];
                let batch_key = build_api_cache_key("channels", &params);
                cache.put_cached(&batch_key, "channels", &body);
                for item in &parsed.items {
                    if !item.id.is_empty()
                        && let Ok(item_json) = serde_json::to_string(item)
                    {
                        cache.put_cached(
                            &format!("item:channel:{}", item.id),
                            "channel_item",
                            &item_json,
                        );
                    }
                }
                spends.push(spend);
                all_items.extend(parsed.items);
            }
        }

        Ok((all_items, spends))
    }

    /// `channels.list` (`part=snippet,statistics,contentDetails`, `forHandle=@handle`, 1 unit).
    pub fn channels_list_by_handle(
        &self,
        handle: &str,
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Option<YtChannelItem>, Option<QuotaSpendEntry>)> {
        let trimmed = handle.trim();
        let normalized = if trimmed.starts_with('@') {
            trimmed.to_owned()
        } else {
            format!("@{trimmed}")
        };
        if normalized.len() <= 1 {
            return Err(CoreError::InvalidInput(
                "YouTube channel handle must not be empty".to_owned(),
            ));
        }
        let params = [
            ("part", "snippet,statistics,contentDetails"),
            ("forHandle", normalized.as_str()),
        ];
        let (parsed, spend): (ChannelsListResponse, _) =
            self.get_json_typed("channels", &params, 1, cache)?;
        Ok((parsed.items.into_iter().next(), spend))
    }

    /// `playlistItems.list` (`part=contentDetails`, fetches latest `max_results` uploads, 1 unit).
    pub fn playlist_items_list(
        &self,
        playlist_id: &str,
        max_results: u32,
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Vec<String>, Option<QuotaSpendEntry>)> {
        if playlist_id.trim().is_empty() {
            return Ok((Vec::new(), None));
        }
        let capped = max_results.clamp(1, 50).to_string();
        let params = [
            ("part", "contentDetails"),
            ("playlistId", playlist_id),
            ("maxResults", capped.as_str()),
        ];
        let (parsed, spend): (PlaylistItemsListResponse, _) =
            match self.get_json_typed("playlistItems", &params, 1, cache) {
                Ok(res) => res,
                // Brand-new, empty, or restricted channels can advertise a `UU...` uploads playlist ID
                // on `channels.list` whose `playlistItems.list` returns `HTTP 404 playlistNotFound`
                // (or `HTTP 403 playlistItemsNotAccessible` / `channelSuspended`).
                // Degrade cleanly to an empty upload list while rejecting generic proxy `http_error`
                // 404s and strictly propagating quota/key/IP-block 403 errors.
                Err(CoreError::YoutubeApi {
                    status, ref reason, ..
                }) if (status == 404 && reason != "http_error")
                    || (status == 400 && reason == "playlistOperationUnsupported")
                    || (status == 403
                        && matches!(
                            reason.as_str(),
                            "playlistItemsNotAccessible"
                                | "channelSuspended"
                                | "channelClosed"
                                | "accountSuspended"
                                | "accountClosed"
                                | "playlistForbidden"
                        )) =>
                {
                    let cache_key = build_api_cache_key("playlistItems", &params);
                    cache.put_cached(&cache_key, "playlistItems", r#"{"items":[]}"#);
                    let mut spend = QuotaSpendEntry {
                        endpoint: "playlistItems".to_owned(),
                        units: 1,
                        created_at_unix: Utc::now().timestamp(),
                        persisted: false,
                    };
                    cache.record_live_spend(&mut spend);
                    return Ok((Vec::new(), Some(spend)));
                }
                Err(err) => return Err(err),
            };
        let ids = parsed
            .items
            .into_iter()
            .filter_map(|it| it.content_details.and_then(|cd| cd.video_id))
            .filter(|id| !id.is_empty())
            .collect();
        Ok((ids, spend))
    }

    /// `commentThreads.list` (`part=snippet`, `order=relevance`, Top 20 hot comments, 1 unit).
    pub fn comment_threads_list(
        &self,
        video_id: &str,
        max_results: u32,
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Vec<HotComment>, Option<QuotaSpendEntry>)> {
        let capped = max_results.clamp(1, 20).to_string();
        let params = [
            ("part", "snippet"),
            ("videoId", video_id),
            ("order", "relevance"),
            ("textFormat", "plainText"),
            ("maxResults", capped.as_str()),
        ];
        let (parsed, spend): (CommentThreadsListResponse, _) =
            match self.get_json_typed("commentThreads", &params, 1, cache) {
                Ok(res) => res,
                Err(err @ CoreError::YoutubeApi { status: 403, .. }) => {
                    if let CoreError::YoutubeApi { ref reason, .. } = err
                        && reason == "commentsDisabled"
                    {
                        let mut live_spend = QuotaSpendEntry {
                            endpoint: "commentThreads".to_owned(),
                            units: 1,
                            created_at_unix: Utc::now().timestamp(),
                            persisted: false,
                        };
                        cache.record_live_spend(&mut live_spend);
                    }
                    return Err(err);
                }
                Err(err) => return Err(err),
            };

        let mut comments = Vec::with_capacity(parsed.items.len());
        for item in parsed.items {
            let thread_id = item.id.unwrap_or_default();
            let Some(sn) = item.snippet else {
                continue;
            };
            let reply_count = sn.total_reply_count.unwrap_or(0);
            let Some(top) = sn.top_level_comment else {
                continue;
            };
            let comment_id = top.id.unwrap_or(thread_id);
            let Some(body) = top.snippet else {
                continue;
            };
            let text = body
                .text_original
                .or(body.text_display)
                .unwrap_or_default()
                .trim()
                .to_owned();
            if text.is_empty() {
                continue;
            }
            comments.push(HotComment {
                comment_id,
                author: body
                    .author_display_name
                    .unwrap_or_else(|| "Viewer".to_owned()),
                text,
                like_count: body.like_count.unwrap_or(0),
                reply_count,
                published_at: body
                    .published_at
                    .as_deref()
                    .and_then(|s| s.get(..10))
                    .unwrap_or("")
                    .to_owned(),
            });
        }
        Ok((comments, spend))
    }
}
