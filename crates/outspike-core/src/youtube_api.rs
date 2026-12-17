use crate::{
    CoreError, CoreResult,
    models::{
        ChannelRecentUpload, HotComment, NichePack, ProxyPingReport, QuotaSpendEntry, ScanParams,
        SourceMode, VideoOutlier,
    },
    niche_presets::find_builtin_pack,
    scoring::{
        OutlierThresholds, check_on_topic_and_organic, classify_content_style,
        evaluate_outlier_metrics, format_duration, is_english_video, parse_iso8601_duration,
        round2, sort_outliers,
    },
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use ureq::{
    Agent, Proxy,
    tls::{RootCerts, TlsConfig},
};

pub const YOUTUBE_API_BASE: &str = "https://www.googleapis.com/youtube/v3";
pub const GOOGLE_GENERATE_204_URL: &str = "https://www.googleapis.com/generate_204";
pub const DEFAULT_LOCAL_PROXY: &str = "http://127.0.0.1:7897";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const GLOBAL_TIMEOUT: Duration = Duration::from_secs(25);
const SYSTEM_PROXY_CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
struct CachedSystemProxy {
    checked_at: Instant,
    proxy: Option<(&'static str, String)>,
}

static SYSTEM_PROXY_CACHE: LazyLock<Mutex<Option<CachedSystemProxy>>> =
    LazyLock::new(|| Mutex::new(None));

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

/// Parses `scutil --proxy` dictionary output into a proxy URI (`http://...` or `socks5://...`).
pub fn parse_scutil_proxy_output(output: &str) -> Option<String> {
    let mut map: HashMap<&str, &str> = HashMap::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            map.insert(k.trim(), v.trim());
        }
    }

    if map.get("HTTPSEnable").copied() == Some("1")
        && let (Some(host), Some(port)) = (map.get("HTTPSProxy"), map.get("HTTPSPort"))
        && !host.is_empty()
        && !port.is_empty()
    {
        return Some(format!("http://{host}:{port}"));
    }

    if map.get("HTTPEnable").copied() == Some("1")
        && let (Some(host), Some(port)) = (map.get("HTTPProxy"), map.get("HTTPPort"))
        && !host.is_empty()
        && !port.is_empty()
    {
        return Some(format!("http://{host}:{port}"));
    }

    if map.get("SOCKSEnable").copied() == Some("1")
        && let (Some(host), Some(port)) = (map.get("SOCKSProxy"), map.get("SOCKSPort"))
        && !host.is_empty()
        && !port.is_empty()
    {
        return Some(format!("socks5://{host}:{port}"));
    }

    None
}

fn normalize_wininet_proxy_entry(raw_entry: &str, default_scheme: &str) -> Option<String> {
    let trimmed = raw_entry.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("://") {
        return Some(trimmed.to_owned());
    }
    Some(format!("{default_scheme}://{trimmed}"))
}

/// Parses a Windows WinINET `ProxyServer` registry value into a canonical proxy URI.
///
/// Supports both unified values (`127.0.0.1:7897`, `http://...`, `socks5://...`) and
/// per-protocol semicolon pairs (`http=...;https=...;socks=...`), preferring
/// `https=` > `http=` > `socks=` without double-prepending schemes (`WIN-BC-06`).
pub fn parse_wininet_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.contains('=') {
        let mut secure_proxy: Option<&str> = None;
        let mut plain_http_proxy: Option<&str> = None;
        let mut socks_proxy: Option<&str> = None;

        for segment in trimmed.split(';') {
            let entry = segment.trim();
            if let Some((proto, addr)) = entry.split_once('=') {
                let addr_clean = addr.trim();
                if addr_clean.is_empty() {
                    continue;
                }
                match proto.trim().to_ascii_lowercase().as_str() {
                    "https" => secure_proxy = Some(addr_clean),
                    "http" => plain_http_proxy = Some(addr_clean),
                    "socks" | "socks5" => socks_proxy = Some(addr_clean),
                    _ => {}
                }
            }
        }

        if let Some(val) = secure_proxy {
            return normalize_wininet_proxy_entry(val, "http");
        }
        if let Some(val) = plain_http_proxy {
            return normalize_wininet_proxy_entry(val, "http");
        }
        if let Some(val) = socks_proxy {
            return normalize_wininet_proxy_entry(val, "socks5");
        }
        return None;
    }

    normalize_wininet_proxy_entry(trimmed, "http")
}

fn parse_reg_dword_nonzero(raw: &str) -> bool {
    let token = raw.trim();
    let parsed = if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        token.parse::<u32>().ok()
    };
    parsed.is_some_and(|value| value != 0)
}

fn split_reg_query_line(line: &str) -> Option<(&str, &str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key_end = trimmed.find(char::is_whitespace)?;
    let key = &trimmed[..key_end];
    let after_key = trimmed[key_end..].trim_start();
    let type_end = after_key.find(char::is_whitespace)?;
    let reg_type = &after_key[..type_end];
    let value = after_key[type_end..].trim();
    Some((key, reg_type, value))
}

/// Parses `reg query "HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings"` output.
///
/// Tolerates lossy UTF-8 replacement characters from non-ASCII Windows registry keys,
/// accepts any non-zero `ProxyEnable` integer/hex value (`0x1`, `0x00000001`, `1`),
/// and delegates `ProxyServer` normalization to [`parse_wininet_proxy_server`].
pub fn parse_windows_reg_proxy_output(output: &str) -> Option<String> {
    let mut proxy_enabled = false;
    let mut proxy_server: Option<&str> = None;

    for line in output.lines() {
        let Some((key, reg_type, value)) = split_reg_query_line(line) else {
            continue;
        };
        if key.eq_ignore_ascii_case("ProxyEnable") && reg_type.eq_ignore_ascii_case("REG_DWORD") {
            proxy_enabled = parse_reg_dword_nonzero(value);
        } else if key.eq_ignore_ascii_case("ProxyServer")
            && (reg_type.eq_ignore_ascii_case("REG_SZ")
                || reg_type.eq_ignore_ascii_case("REG_EXPAND_SZ"))
        {
            proxy_server = Some(value);
        }
    }

    if !proxy_enabled {
        return None;
    }
    proxy_server.and_then(parse_wininet_proxy_server)
}

#[cfg(target_os = "macos")]
fn probe_os_system_proxy() -> Option<(&'static str, String)> {
    std::process::Command::new("scutil")
        .arg("--proxy")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| parse_scutil_proxy_output(&text))
        .map(|uri| ("macos-scutil", uri))
}

#[cfg(target_os = "windows")]
fn probe_os_system_proxy() -> Option<(&'static str, String)> {
    let mut cmd = std::process::Command::new("reg");
    crate::configure_hidden_command(&mut cmd);
    cmd.args([
        "query",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
    ]);
    cmd.output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| {
            let text = String::from_utf8_lossy(&out.stdout);
            parse_windows_reg_proxy_output(&text)
        })
        .map(|uri| ("windows-inet", uri))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn probe_os_system_proxy() -> Option<(&'static str, String)> {
    None
}

fn detect_system_proxy() -> Option<(&'static str, String)> {
    if let Ok(guard) = SYSTEM_PROXY_CACHE.lock()
        && let Some(ref entry) = *guard
        && entry.checked_at.elapsed() < SYSTEM_PROXY_CACHE_TTL
    {
        return entry.proxy.clone();
    }

    let detected = probe_os_system_proxy();

    if let Ok(mut guard) = SYSTEM_PROXY_CACHE.lock() {
        *guard = Some(CachedSystemProxy {
            checked_at: Instant::now(),
            proxy: detected.clone(),
        });
    }
    detected
}

/// Resolves proxy across 3 priority tiers:
/// 1. Explicit user setting (`"none"` forces direct; non-empty URI uses explicit proxy)
/// 2. Environment variables (`HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY`)
/// 3. OS system proxy fallback with 60s TTL cache (macOS `scutil --proxy` / Windows WinINET registry)
pub fn resolve_proxy_setting(proxy_setting: &str) -> CoreResult<(Option<Proxy>, String)> {
    let trimmed = proxy_setting.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Ok((None, "direct (forced)".to_owned()));
    }
    if !trimmed.is_empty() {
        let proxy =
            Proxy::new(trimmed).map_err(|e| CoreError::InvalidProxy(format!("{trimmed}: {e}")))?;
        return Ok((Some(proxy), format!("config ({trimmed})")));
    }
    if let Some(env_proxy) = Proxy::try_from_env() {
        return Ok((Some(env_proxy), "environment".to_owned()));
    }
    if let Some((source, sys_uri)) = detect_system_proxy() {
        let proxy =
            Proxy::new(&sys_uri).map_err(|e| CoreError::InvalidProxy(format!("{sys_uri}: {e}")))?;
        return Ok((Some(proxy), format!("{source} ({sys_uri})")));
    }
    Ok((None, "direct".to_owned()))
}

/// Builds a reusable `ureq 3` keep-alive connection pool `Agent` with `PlatformVerifier` TLS and 3-tier proxy fallback.
pub fn build_proxied_agent(proxy_setting: &str) -> CoreResult<Agent> {
    let (proxy, source) = resolve_proxy_setting(proxy_setting)?;
    tracing::debug!(proxy_source = %source, "Initialized Outspike ureq 3 keep-alive agent");
    let config = Agent::config_builder()
        .user_agent(concat!("outspike/", env!("CARGO_PKG_VERSION")))
        .proxy(proxy)
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(GLOBAL_TIMEOUT))
        .build();

    Ok(config.new_agent())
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

fn build_request_url(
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

/// Tests proxy reachability and round-trip latency (0 YouTube API quota when `api_key` is `None`).
pub fn ping_youtube_proxy(
    proxy_setting: &str,
    api_key: Option<&str>,
) -> CoreResult<ProxyPingReport> {
    let (proxy, resolved_via) = resolve_proxy_setting(proxy_setting)?;
    let config = Agent::config_builder()
        .user_agent(concat!("outspike/", env!("CARGO_PKG_VERSION")))
        .proxy(proxy)
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(12)))
        .build();
    let agent = config.new_agent();

    let target_url = match api_key.map(str::trim).filter(|k| !k.is_empty()) {
        Some(key) => build_request_url(
            YOUTUBE_API_BASE,
            "i18nRegions",
            &[("part", "snippet"), ("hl", "en")],
            key,
        ),
        None => GOOGLE_GENERATE_204_URL.to_owned(),
    };

    let started = Instant::now();
    let resp = agent
        .get(&target_url)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| CoreError::Http {
            endpoint: "ping".to_owned(),
            message: e.to_string(),
        })?;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let status = resp.status().as_u16();

    Ok(ProxyPingReport {
        reachable: (200..300).contains(&status),
        latency_ms,
        http_status: status,
        resolved_via,
    })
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
    pub fn search_list(
        &self,
        query: &str,
        video_duration: &str,
        published_after_rfc3339: &str,
        lang: &str,
        max_results: u32,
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
            ("order", "relevance"),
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
        let (raw, spend) = self.get_json_raw("playlistItems", &params, 1, cache)?;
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
struct RawCandidateRecord {
    video_id: String,
    url: String,
    title: String,
    description: String,
    channel_id: String,
    channel_title: String,
    published_at: String,
    age_days: f64,
    duration_sec: u32,
    duration_fmt: String,
    views: u64,
    likes: u64,
    comments: u64,
    views_per_day: u64,
    thumbnail_url: String,
    pack_id: String,
    lane_label: String,
    matched_query: String,
    source_mode: SourceMode,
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
    let sn = item.snippet.as_ref()?;
    let title = sn.title.as_deref()?.trim();
    if title.is_empty() || title.to_ascii_lowercase().contains("#shorts") {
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
    let age_days = DateTime::parse_from_rfc3339(pub_raw).map_or_else(
        |_| f64::from(default_days.max(1)),
        |dt| {
            let secs = (now_utc - dt.with_timezone(&Utc)).num_seconds();
            (secs as f64 / 86_400.0).max(1.0)
        },
    );
    let age_days_rounded = (age_days * 10.0).round() / 10.0;
    let views_per_day = (views as f64 / age_days).round().max(0.0) as u64;
    let description: String = sn
        .description
        .as_deref()
        .unwrap_or("")
        .chars()
        .take(320)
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
        age_days: age_days_rounded,
        duration_sec,
        duration_fmt: format_duration(duration_sec),
        views,
        likes,
        comments,
        views_per_day,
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

/// Convenience entry point matching `GPUI_ARCHITECTURE_SPEC.md` Section 5.2:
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
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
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
    let published_after = (now_utc - ChronoDuration::days(i64::from(params.days)))
        .format("%Y-%m-%dT00:00:00Z")
        .to_string();
    let durations: &[&str] = if params.include_long {
        &["medium", "long"]
    } else {
        &["medium"]
    };
    let allow_non_en = params.allow_non_en || !params.lang.eq_ignore_ascii_case("en");

    // Stage 1: Search candidate video IDs (maxResults=50 costs the same 100 units as smaller counts)
    let mut vid_to_query: Vec<(String, String)> = Vec::new();
    let mut seen_search_vids: HashSet<String> = HashSet::new();
    let active_queries: Vec<&str> = pack
        .queries
        .iter()
        .map(|q| q.trim())
        .filter(|q| !q.is_empty())
        .collect();
    let total_seeds = active_queries.len();

    for (seed_ix, q) in active_queries.into_iter().enumerate() {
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
                cache,
            )?;
            if let Some(s) = spend {
                spent_entries.push(s);
            }
            for vid in ids {
                if seen_search_vids.insert(vid.clone()) {
                    vid_to_query.push((vid, q.to_owned()));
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

    let mut small_channels: HashMap<String, QualifyingSmallChannel> = HashMap::new();
    for ch in channel_items {
        let Some(ref st) = ch.statistics else {
            continue;
        };
        if st.hidden_subscriber_count.unwrap_or(false) {
            continue;
        }
        let subs = st
            .subscriber_count
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if subs == 0 || subs > params.max_subs {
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

    let mut qualifying_cids: Vec<String> = small_channels.keys().cloned().collect();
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
        let (vids, spend) = client.playlist_items_list(&ch_info.uploads_playlist, 15, cache)?;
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
                && rec.age_days <= f64::from(params.mine_days)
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
            if dur >= params.min_duration_sec && views > 0 {
                let title = b_item
                    .snippet
                    .as_ref()
                    .and_then(|sn| sn.title.clone())
                    .unwrap_or_default();
                let published_at = b_item
                    .snippet
                    .as_ref()
                    .and_then(|sn| sn.published_at.as_deref())
                    .and_then(|s| s.get(..10))
                    .unwrap_or("")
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
            duration_sec: cand.duration_sec,
            duration_fmt: cand.duration_fmt,
            views: cand.views,
            likes: cand.likes,
            comments: cand.comments,
            views_per_day: cand.views_per_day,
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
