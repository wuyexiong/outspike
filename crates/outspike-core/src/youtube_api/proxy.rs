use super::{
    CONNECT_TIMEOUT, GLOBAL_TIMEOUT, GOOGLE_GENERATE_204_URL, SYSTEM_PROXY_CACHE_TTL,
    YOUTUBE_API_BASE, client::build_request_url,
};
use crate::{CoreError, CoreResult, models::ProxyPingReport};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use ureq::{
    Agent, Proxy,
    tls::{RootCerts, TlsConfig},
};

#[derive(Clone, Debug)]
struct CachedSystemProxy {
    checked_at: Instant,
    proxy: Option<(&'static str, String)>,
}

static SYSTEM_PROXY_CACHE: LazyLock<Mutex<Option<CachedSystemProxy>>> =
    LazyLock::new(|| Mutex::new(None));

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
