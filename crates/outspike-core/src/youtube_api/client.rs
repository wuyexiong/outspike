use super::YOUTUBE_API_BASE;
use crate::{
    CoreError, CoreResult,
    models::{HotComment, QuotaSpendEntry, SearchOrder},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
};
use ureq::Agent;

/// Pluggable 24-hour API response cache interface so `outspike-core` stays storage-agnostic.
pub trait ApiCacheStore {
    fn get_cached(&mut self, cache_key: &str) -> Option<String>;
    fn put_cached(&mut self, cache_key: &str, endpoint: &str, response_json: &str);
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

fn parse_youtube_error(status: u16, body: &str) -> CoreError {
    if let Ok(parsed) = serde_json::from_str::<YtApiErrorEnvelope>(body)
        && let Some(err) = parsed.error
    {
        let reason = err
            .errors
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|d| d.reason.clone())
            .unwrap_or_else(|| "youtube_api_error".to_owned());
        let message = err.message.unwrap_or_else(|| body.to_owned());
        return CoreError::YoutubeApi {
            status,
            reason,
            message,
        };
    }
    CoreError::YoutubeApi {
        status,
        reason: "http_error".to_owned(),
        message: body.chars().take(300).collect(),
    }
}

// ── Strongly-Typed YouTube Data API v3 Wire Payloads ──

#[derive(Debug, Deserialize)]
struct SearchListResponse {
    #[serde(default)]
    items: Vec<SearchItem>,
}

#[derive(Debug, Deserialize)]
struct SearchItem {
    id: Option<SearchItemId>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchItemId {
    video_id: Option<String>,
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
struct PlaylistItemsListResponse {
    #[serde(default)]
    items: Vec<PlaylistItemNode>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistItemNode {
    content_details: Option<PlaylistItemContentDetails>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistItemContentDetails {
    video_id: Option<String>,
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

    fn get_json_raw(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
        quota_cost: u32,
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(String, Option<QuotaSpendEntry>)> {
        let cache_key = build_api_cache_key(endpoint, params);
        if let Some(cached_body) = cache.get_cached(&cache_key) {
            return Ok((cached_body, None));
        }

        let url = build_request_url(self.base_url, endpoint, params, self.api_key);
        let resp = self
            .agent
            .get(&url)
            .header("Accept", "application/json")
            .call()
            .map_err(|e| CoreError::Http {
                endpoint: endpoint.to_owned(),
                message: e.to_string(),
            })?;

        let status = resp.status().as_u16();
        let body = resp
            .into_body()
            .read_to_string()
            .map_err(|e| CoreError::Http {
                endpoint: endpoint.to_owned(),
                message: e.to_string(),
            })?;

        if !(200..300).contains(&status) {
            return Err(parse_youtube_error(status, &body));
        }

        cache.put_cached(&cache_key, endpoint, &body);
        let spend = QuotaSpendEntry {
            endpoint: endpoint.to_owned(),
            units: quota_cost,
            created_at_unix: Utc::now().timestamp(),
        };
        Ok((body, Some(spend)))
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
        let rel_lang = if norm_lang.is_empty() || norm_lang == "any" {
            ""
        } else {
            norm_lang.as_str()
        };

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

        let (raw, spend) = self.get_json_raw("search", &params, 100, cache)?;
        let parsed: SearchListResponse = serde_json::from_str(&raw)?;
        let ids = parsed
            .items
            .into_iter()
            .filter_map(|it| it.id.and_then(|id| id.video_id))
            .filter(|id| !id.is_empty())
            .collect();
        Ok((ids, spend))
    }

    /// `videos.list` (`part=snippet,contentDetails,statistics`), automatically batched in chunks of 50 (1 unit/batch).
    pub fn videos_list(
        &self,
        video_ids: &[String],
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Vec<YtVideoItem>, Vec<QuotaSpendEntry>)> {
        let mut all_items = Vec::with_capacity(video_ids.len());
        let mut spends = Vec::new();

        for batch in video_ids.chunks(50) {
            if batch.is_empty() {
                continue;
            }
            let joined = batch.join(",");
            let params = [
                ("part", "snippet,contentDetails,statistics"),
                ("id", joined.as_str()),
            ];
            let (raw, spend) = self.get_json_raw("videos", &params, 1, cache)?;
            if let Some(s) = spend {
                spends.push(s);
            }
            let parsed: VideosListResponse = serde_json::from_str(&raw)?;
            all_items.extend(parsed.items);
        }

        Ok((all_items, spends))
    }

    /// `channels.list` (`part=snippet,statistics,contentDetails`), automatically batched in chunks of 50 (1 unit/batch).
    pub fn channels_list(
        &self,
        channel_ids: &[String],
        cache: &mut dyn ApiCacheStore,
    ) -> CoreResult<(Vec<YtChannelItem>, Vec<QuotaSpendEntry>)> {
        let mut all_items = Vec::with_capacity(channel_ids.len());
        let mut spends = Vec::new();

        for batch in channel_ids.chunks(50) {
            if batch.is_empty() {
                continue;
            }
            let joined = batch.join(",");
            let params = [
                ("part", "snippet,statistics,contentDetails"),
                ("id", joined.as_str()),
            ];
            let (raw, spend) = self.get_json_raw("channels", &params, 1, cache)?;
            if let Some(s) = spend {
                spends.push(s);
            }
            let parsed: ChannelsListResponse = serde_json::from_str(&raw)?;
            all_items.extend(parsed.items);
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
        let (raw, spend) = self.get_json_raw("channels", &params, 1, cache)?;
        let parsed: ChannelsListResponse = serde_json::from_str(&raw)?;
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
        let (raw, spend) = match self.get_json_raw("playlistItems", &params, 1, cache) {
            Ok(res) => res,
            // Brand-new, empty, or restricted channels can advertise a `UU...` uploads playlist ID
            // on `channels.list` whose `playlistItems.list` returns `HTTP 404 playlistNotFound`.
            // Degrade cleanly to an empty upload list (recording the 1-unit call and caching the
            // empty response) so batch funnel, Watchlist, and direct lookup scans never abort.
            Err(CoreError::YoutubeApi { status: 404, .. }) => {
                let cache_key = build_api_cache_key("playlistItems", &params);
                cache.put_cached(&cache_key, "playlistItems", r#"{"items":[]}"#);
                let spend = QuotaSpendEntry {
                    endpoint: "playlistItems".to_owned(),
                    units: 1,
                    created_at_unix: Utc::now().timestamp(),
                };
                return Ok((Vec::new(), Some(spend)));
            }
            Err(err) => return Err(err),
        };
        let parsed: PlaylistItemsListResponse = serde_json::from_str(&raw)?;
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
        let (raw, spend) = self.get_json_raw("commentThreads", &params, 1, cache)?;
        let parsed: CommentThreadsListResponse = serde_json::from_str(&raw)?;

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
