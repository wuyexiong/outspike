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

struct CachedAgentEntry {
    expires_at: Option<Instant>,
    agent: Agent,
}

static SYSTEM_PROXY_CACHE: LazyLock<Mutex<Option<CachedSystemProxy>>> =
    LazyLock::new(|| Mutex::new(None));

static SHARED_TLS_CONFIG: LazyLock<TlsConfig> = LazyLock::new(|| {
    TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build()
});

static SHARED_AGENT_POOL: LazyLock<Mutex<HashMap<String, CachedAgentEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::with_capacity(4)));

fn format_host_port(host: &str, port: &str) -> String {
    let clean_host = host.trim();
    if clean_host.contains(':') && !clean_host.starts_with('[') {
        format!("[{clean_host}]:{}", port.trim())
    } else {
        format!("{clean_host}:{}", port.trim())
    }
}

/// Upgrades `socks5://` / `socks://` URIs to `socks5h://` so `ureq 3` resolves target hostnames
/// remotely through the SOCKS5 proxy (`ATYP=DOMAINNAME`) instead of leaking/poisoning via local OS DNS.
fn upgrade_socks_to_remote_dns(uri: &str) -> String {
    let trimmed = uri.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() > 9 && bytes[..9].eq_ignore_ascii_case(b"socks5://") {
        format!("socks5h://{}", &trimmed[9..])
    } else if bytes.len() > 8 && bytes[..8].eq_ignore_ascii_case(b"socks://") {
        format!("socks5h://{}", &trimmed[8..])
    } else {
        trimmed.to_owned()
    }
}

/// Masks `user:password@` authority credentials inside a proxy URI before logging or surfacing in UI/errors.
pub fn redact_proxy_uri(uri: &str) -> String {
    let trimmed = uri.trim();
    let Some(scheme_sep) = trimmed.find("://") else {
        return trimmed.to_owned();
    };
    let after_scheme = &trimmed[scheme_sep + 3..];
    let authority_end = after_scheme.find('/').unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    let Some(at_pos) = authority.rfind('@') else {
        return trimmed.to_owned();
    };
    format!(
        "{}://[REDACTED]@{}",
        &trimmed[..scheme_sep],
        &after_scheme[at_pos + 1..]
    )
}

/// Redacts any embedded `scheme://user:password@host` proxy credentials inside arbitrary
/// subprocess stderr or diagnostic error messages before logging or returning to callers.
pub fn redact_proxy_credentials_in_text(text: &str) -> String {
    if !text.contains("://") || !text.contains('@') {
        return text.to_owned();
    }
    text.split_whitespace()
        .map(|tok| {
            let trimmed_punct = tok.trim_matches(['\'', '"', ',', ';', '(', ')', '[', ']']);
            if trimmed_punct.contains("://") && trimmed_punct.contains('@') {
                tok.replace(trimmed_punct, &redact_proxy_uri(trimmed_punct))
            } else {
                tok.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn run_probe_command_with_timeout(
    cmd: &mut std::process::Command,
    timeout: Duration,
) -> Option<std::process::Output> {
    use std::io::Read as _;
    use std::process::Stdio;

    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let mut stdout_pipe = child.stdout.take();

    std::thread::scope(|scope| {
        let reader = scope.spawn(move || {
            let mut buf = Vec::new();
            if let Some(ref mut pipe) = stdout_pipe {
                let _ = pipe.take(64 * 1024).read_to_end(&mut buf);
            }
            buf
        });

        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        let stdout = reader.join().ok()?;
        Some(std::process::Output {
            status,
            stdout,
            stderr: Vec::new(),
        })
    })
}

/// Parses `scutil --proxy` dictionary output into a proxy URI (`http://...` or `socks5h://...`).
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
        return Some(format!("http://{}", format_host_port(host, port)));
    }

    if map.get("HTTPEnable").copied() == Some("1")
        && let (Some(host), Some(port)) = (map.get("HTTPProxy"), map.get("HTTPPort"))
        && !host.is_empty()
        && !port.is_empty()
    {
        return Some(format!("http://{}", format_host_port(host, port)));
    }

    if map.get("SOCKSEnable").copied() == Some("1")
        && let (Some(host), Some(port)) = (map.get("SOCKSProxy"), map.get("SOCKSPort"))
        && !host.is_empty()
        && !port.is_empty()
    {
        return Some(format!("socks5h://{}", format_host_port(host, port)));
    }

    None
}

fn normalize_wininet_proxy_entry(raw_entry: &str, default_scheme: &str) -> Option<String> {
    let trimmed = raw_entry.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("://") {
        return Some(upgrade_socks_to_remote_dns(trimmed));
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
                    "socks" | "socks5" | "socks5h" | "socks4" | "socks4a" => {
                        socks_proxy = Some(addr_clean);
                    }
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
            return normalize_wininet_proxy_entry(val, "socks5h");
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
    let mut cmd = std::process::Command::new("/usr/sbin/scutil");
    crate::configure_hidden_command(&mut cmd);
    cmd.arg("--proxy");
    run_probe_command_with_timeout(&mut cmd, Duration::from_secs(3))
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| parse_scutil_proxy_output(&text))
        .map(|uri| ("macos-scutil", uri))
}

#[cfg(target_os = "windows")]
fn probe_os_system_proxy() -> Option<(&'static str, String)> {
    let reg_bin = std::env::var_os("SystemRoot").map_or_else(
        || std::path::PathBuf::from(r"C:\Windows\System32\reg.exe"),
        |root| std::path::PathBuf::from(root).join(r"System32\reg.exe"),
    );
    let mut cmd = std::process::Command::new(reg_bin);
    crate::configure_hidden_command(&mut cmd);
    cmd.args([
        "query",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
    ]);
    run_probe_command_with_timeout(&mut cmd, Duration::from_secs(3))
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

fn invalidate_system_proxy_cache() {
    if let Ok(mut guard) = SYSTEM_PROXY_CACHE.lock() {
        *guard = None;
    }
    if let Ok(mut pool) = SHARED_AGENT_POOL.lock() {
        pool.clear();
    }
}

fn detect_system_proxy() -> Option<(&'static str, String)> {
    let mut guard = SYSTEM_PROXY_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(ref entry) = *guard
        && entry.checked_at.elapsed() < SYSTEM_PROXY_CACHE_TTL
    {
        return entry.proxy.clone();
    }

    // Hold `SYSTEM_PROXY_CACHE` across the OS probe so concurrent cold-start threads coalesce
    // onto a single `/usr/sbin/scutil --proxy` or `reg.exe` subprocess execution.
    let detected = probe_os_system_proxy();
    *guard = Some(CachedSystemProxy {
        checked_at: Instant::now(),
        proxy: detected.clone(),
    });
    detected
}

type ResolvedProxyConfig = (Option<Proxy>, String, String, bool, Option<String>);

fn resolve_proxy_setting_internal(proxy_setting: &str) -> CoreResult<ResolvedProxyConfig> {
    let trimmed = proxy_setting.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Ok((
            None,
            "direct (forced)".to_owned(),
            "direct:forced".to_owned(),
            false,
            Some(String::new()),
        ));
    }
    if !trimmed.is_empty() {
        let effective = upgrade_socks_to_remote_dns(trimmed);
        let redacted = redact_proxy_uri(&effective);
        let proxy = Proxy::new(&effective)
            .map_err(|e| CoreError::InvalidProxy(format!("{redacted}: {e}")))?;
        return Ok((
            Some(proxy),
            format!("config ({redacted})"),
            format!("config:{effective}"),
            false,
            Some(effective),
        ));
    }
    for env_key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(val) = std::env::var(env_key) {
            let clean_val = val.trim();
            if !clean_val.is_empty() {
                let effective = upgrade_socks_to_remote_dns(clean_val);
                if let Ok(env_proxy) = Proxy::new(&effective) {
                    return Ok((
                        Some(env_proxy),
                        "environment".to_owned(),
                        format!("env:{effective}"),
                        true,
                        Some(effective),
                    ));
                }
            }
        }
    }
    if let Some(env_proxy) = Proxy::try_from_env() {
        return Ok((
            Some(env_proxy),
            "environment".to_owned(),
            "env:ureq_auto".to_owned(),
            true,
            None,
        ));
    }
    if let Some((source, sys_uri)) = detect_system_proxy() {
        let effective = upgrade_socks_to_remote_dns(&sys_uri);
        let redacted = redact_proxy_uri(&effective);
        let proxy = Proxy::new(&effective)
            .map_err(|e| CoreError::InvalidProxy(format!("{redacted}: {e}")))?;
        return Ok((
            Some(proxy),
            format!("{source} ({redacted})"),
            format!("sys:{source}:{effective}"),
            true,
            Some(effective),
        ));
    }
    Ok((
        None,
        "direct".to_owned(),
        "direct:auto".to_owned(),
        true,
        None,
    ))
}

/// Resolves the effective CLI `--proxy` URI across all 3 Outspike proxy tiers (explicit setting,
/// environment variables, and macOS `scutil` / Windows WinINET system proxy) with `socks5h://`
/// remote-DNS upgrade so external subprocesses (`yt-dlp`) share 1:1 proxy parity with `ureq`.
pub fn resolve_effective_proxy_uri(proxy_setting: &str) -> CoreResult<Option<String>> {
    let (_, _, _, _, effective_uri) = resolve_proxy_setting_internal(proxy_setting)?;
    Ok(effective_uri)
}

/// Resolves proxy across 3 priority tiers:
/// 1. Explicit user setting (`"none"` forces direct; non-empty URI uses explicit proxy)
/// 2. Environment variables (`HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY`)
/// 3. OS system proxy fallback with 60s TTL cache (macOS `scutil --proxy` / Windows WinINET registry)
pub fn resolve_proxy_setting(proxy_setting: &str) -> CoreResult<(Option<Proxy>, String)> {
    let (proxy, source, _, _, _) = resolve_proxy_setting_internal(proxy_setting)?;
    Ok((proxy, source))
}

/// Returns a process-shared `ureq 3` keep-alive connection pool `Agent` with `PlatformVerifier` TLS
/// and 3-tier proxy fallback, preserving warm TCP/TLS sockets across background jobs and CLI stages.
pub fn build_proxied_agent(proxy_setting: &str) -> CoreResult<Agent> {
    let (proxy, source, pool_key, is_dynamic, _) = resolve_proxy_setting_internal(proxy_setting)?;
    let now = Instant::now();
    {
        let pool = SHARED_AGENT_POOL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = pool.get(&pool_key)
            && entry.expires_at.is_none_or(|exp| now < exp)
        {
            return Ok(entry.agent.clone());
        }
    }

    tracing::debug!(proxy_source = %source, "Initialized Outspike ureq 3 keep-alive agent");
    let config = Agent::config_builder()
        .user_agent(concat!("outspike/", env!("CARGO_PKG_VERSION")))
        .proxy(proxy)
        .http_status_as_error(false)
        .tls_config(SHARED_TLS_CONFIG.clone())
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(GLOBAL_TIMEOUT))
        .build();
    let agent = config.new_agent();
    let expires_at = is_dynamic.then(|| now + SYSTEM_PROXY_CACHE_TTL);

    let mut pool = SHARED_AGENT_POOL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if pool.len() >= 16 {
        pool.clear();
    }
    pool.insert(
        pool_key,
        CachedAgentEntry {
            expires_at,
            agent: agent.clone(),
        },
    );
    Ok(agent)
}

/// Tests proxy reachability and round-trip latency (0 YouTube API quota when `api_key` is `None`).
pub fn ping_youtube_proxy(
    proxy_setting: &str,
    api_key: Option<&str>,
) -> CoreResult<ProxyPingReport> {
    if proxy_setting.trim().is_empty() {
        invalidate_system_proxy_cache();
    }
    let (proxy, resolved_via) = resolve_proxy_setting(proxy_setting)?;
    let config = Agent::config_builder()
        .user_agent(concat!("outspike/", env!("CARGO_PKG_VERSION")))
        .proxy(proxy)
        .http_status_as_error(false)
        .tls_config(SHARED_TLS_CONFIG.clone())
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(12)))
        .build();
    let agent = config.new_agent();

    let clean_key = api_key.map(str::trim).filter(|k| !k.is_empty());
    let target_url = match clean_key {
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
        .map_err(|e| {
            let mut msg = e.to_string();
            if let Some(key) = clean_key {
                msg = msg.replace(key, "[REDACTED]");
            }
            CoreError::Http {
                endpoint: "ping".to_owned(),
                message: msg,
            }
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
