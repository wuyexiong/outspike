use crate::{
    CoreError, CoreResult,
    creator_lab::{ChannelDnaInput, ChannelDnaProfile, analyze_channel_dna},
    models::{
        ChannelRecentUpload, HIGH_SUBS_GUARDRAIL_THRESHOLD, HotComment, NichePack, ProxyPingReport,
        QuotaSpendEntry, STAGE4_MAX_BASELINE_CHANNELS, ScanParams, SearchOrder, SourceMode,
        UNLIMITED_MAX_SUBS, VideoOutlier, WatchedChannel, WatchlistDurationMode,
    },
    niche_presets::find_builtin_pack,
    scoring::{
        OutlierThresholds, check_on_topic_and_organic, classify_content_style,
        compute_velocity_multiplier, compute_video_velocity, evaluate_outlier_metrics,
        format_duration, is_english_video, parse_iso8601_duration, round2, sort_outliers,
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
pub const YOUTUBE_CHANNEL_RSS_BASE: &str = "https://www.youtube.com/feeds/videos.xml";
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
    age_hours: f64,
    duration_sec: u32,
    duration_fmt: String,
    views: u64,
    likes: u64,
    comments: u64,
    views_per_day: u64,
    views_per_hour: u64,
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
fn build_candidate_record_inner(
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
            disabled_queries: Vec::new(),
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

struct DirectChannelMeta {
    channel_id: String,
    channel_title: String,
    published_at: Option<String>,
    subs: u64,
    video_count: u64,
    uploads_playlist: String,
    handle: String,
    channel_url: String,
}

fn extract_direct_channel_meta(ch: &YtChannelItem) -> DirectChannelMeta {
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

fn build_direct_upload_summaries(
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
        if dur >= min_duration_sec && views > 0 {
            let title = item
                .snippet
                .as_ref()
                .and_then(|sn| sn.title.clone())
                .unwrap_or_default();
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

fn assemble_direct_outlier(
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
    let pack_id = format!("channel:{}", ch_meta.channel_id);
    let matched_query = format!("channel:{}", ch_meta.handle);

    let mut outliers = Vec::with_capacity(recent_uploads.len());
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
            recent_uploads.clone(),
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

fn decode_xml_entities(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(raw)
        .trim();

    let mut out = String::with_capacity(trimmed.len());
    let mut rest = trimmed;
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
    out
}

fn extract_xml_tag_text<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open_exact = format!("<{tag}>");
    let open_attr = format!("<{tag} ");
    let close_tag = format!("</{tag}>");

    let start_pos = block
        .find(&open_exact)
        .map(|idx| idx + open_exact.len())
        .or_else(|| {
            let idx = block.find(&open_attr)?;
            let after = &block[idx + open_attr.len()..];
            let gt = after.find('>')?;
            Some(idx + open_attr.len() + gt + 1)
        })?;
    let rest = &block[start_pos..];
    let end_rel = rest.find(&close_tag)?;
    Some(rest[..end_rel].trim())
}

/// Parses YouTube's official channel Atom RSS XML (`feeds/videos.xml`) into ordered video entries.
pub fn parse_channel_rss_xml(xml: &str, fallback_channel_id: &str) -> Vec<RssChannelVideoEntry> {
    let mut entries = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut cursor = xml;

    while let Some(open_idx) = cursor.find("<entry") {
        let after_open = &cursor[open_idx..];
        let Some(tag_end) = after_open.find('>') else {
            break;
        };
        let body_start = &after_open[tag_end + 1..];
        let Some(close_idx) = body_start.find("</entry>") else {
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
        if raw_vid.is_empty() || !seen_ids.insert(raw_vid.to_owned()) {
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

fn resolve_pending_handle_stubs_in_watchlist(
    client: &YouTubeApiClient<'_>,
    watched: &[WatchedChannel],
    cache: &mut dyn ApiCacheStore,
    spends: &mut Vec<QuotaSpendEntry>,
) -> (Vec<WatchedChannel>, Vec<RssChannelFailure>) {
    if !watched.iter().any(WatchedChannel::is_handle_stub) {
        return (watched.to_vec(), Vec::new());
    }

    let mut normalized = Vec::with_capacity(watched.len());
    let mut failures = Vec::new();
    let mut resolved_by_handle: HashMap<String, DirectChannelMeta> = HashMap::new();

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
        if let Some(meta) = resolved_by_handle.get(&lower_key) {
            normalized.push(WatchedChannel {
                channel_id: meta.channel_id.clone(),
                channel_title: meta.channel_title.clone(),
                channel_handle: meta.handle.clone(),
                subs: if meta.subs > 0 { meta.subs } else { ch.subs },
                median_views: ch.median_views,
                group_name: ch.group_name.clone(),
                added_at_unix: ch.added_at_unix,
            });
            continue;
        }

        match client.channels_list_by_handle(&handle, cache) {
            Ok((Some(item), spend)) => {
                if let Some(s) = spend {
                    spends.push(s);
                }
                let meta = extract_direct_channel_meta(&item);
                let upgraded = WatchedChannel {
                    channel_id: meta.channel_id.clone(),
                    channel_title: meta.channel_title.clone(),
                    channel_handle: meta.handle.clone(),
                    subs: if meta.subs > 0 { meta.subs } else { ch.subs },
                    median_views: ch.median_views,
                    group_name: ch.group_name.clone(),
                    added_at_unix: ch.added_at_unix,
                };
                resolved_by_handle.insert(lower_key, meta);
                normalized.push(upgraded);
            }
            Ok((None, spend)) => {
                if let Some(s) = spend {
                    spends.push(s);
                }
                failures.push(RssChannelFailure {
                    channel_id: ch.channel_id.clone(),
                    channel_title: ch.channel_title.clone(),
                    error: format!("YouTube channel handle `{handle}` not found"),
                });
                normalized.push(ch.clone());
            }
            Err(err) => {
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

    (deduped, failures)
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
    let (normalized_watched, mut rss_failed_channels) =
        resolve_pending_handle_stubs_in_watchlist(client, watched, cache, &mut spends);

    let mut unique_channels: Vec<&WatchedChannel> = Vec::with_capacity(normalized_watched.len());
    let mut seen_cids: HashSet<&str> = HashSet::with_capacity(normalized_watched.len());
    for ch in &normalized_watched {
        let cid = ch.channel_id.trim();
        if !cid.is_empty() && !ch.is_handle_stub() && seen_cids.insert(cid) {
            unique_channels.push(ch);
        }
    }

    let worker_count = unique_channels.len().clamp(1, 4);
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

        updated_channels.push(WatchedChannel {
            channel_id: orig.channel_id.clone(),
            channel_title: resolved_title.clone(),
            channel_handle: resolved_handle.clone(),
            subs: orig.subs,
            median_views: effective_median,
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
    let (normalized_watched, _) =
        resolve_pending_handle_stubs_in_watchlist(client, watched, cache, &mut spends);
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
    let mut cid_to_vids: HashMap<String, Vec<String>> = HashMap::with_capacity(channel_ids.len());
    let mut all_vid_ids: Vec<String> = Vec::new();
    let mut seen_video_ids: HashSet<String> = HashSet::new();

    for cid in &channel_ids {
        let Some(meta) = meta_by_cid.get(cid) else {
            continue;
        };
        if meta.uploads_playlist.is_empty() {
            continue;
        }
        let (vids, pl_spend) =
            client.playlist_items_list(&meta.uploads_playlist, capped_uploads, cache)?;
        if let Some(s) = pl_spend {
            spends.push(s);
        }
        for vid in &vids {
            if seen_video_ids.insert(vid.clone()) {
                all_vid_ids.push(vid.clone());
            }
        }
        cid_to_vids.insert(cid.clone(), vids);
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
                recent_summaries.clone(),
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
            rss_failed_channels: Vec::new(),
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

    for (handle, group_name) in handle_requests {
        match client.channels_list_by_handle(&handle, cache) {
            Ok((Some(item), spend)) => {
                if let Some(s) = spend {
                    spends.push(s);
                }
                let meta = extract_direct_channel_meta(&item);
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
            Ok((None, spend)) => {
                if let Some(s) = spend {
                    spends.push(s);
                }
                failed_inputs.push((handle, "YouTube channel handle not found".to_owned()));
            }
            Err(err) => {
                failed_inputs.push((handle, err.to_string()));
            }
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
