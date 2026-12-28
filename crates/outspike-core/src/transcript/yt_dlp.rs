//! Optional local `yt-dlp` subtitle extraction fallback with strict `video_id` / language allowlists,
//! PID-isolated RAII temp directories, bounded 30s subprocess timeouts, and deterministic track ranking.

use super::{
    YT_DLP_TIMEOUT, is_valid_youtube_video_id, parse_timedtext_json3, parse_webvtt,
    sanitize_lang_tag,
};
use crate::{CoreError, CoreResult, models::TranscriptSegment};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

static SUB_TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Maximum subtitle file size accepted from `yt-dlp` scratch output (16 MiB).
const MAX_SUBTITLE_FILE_BYTES: u64 = 16 * 1024 * 1024;

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn create_exclusive_sub_temp_dir() -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir();
    let pid = std::process::id();
    for attempt in 0..16_u64 {
        let seq = SUB_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let nonce = (nanos as u64)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .rotate_left(17)
            ^ seq.wrapping_add(attempt);
        let candidate = base.join(format!("outspike_sub_{pid}_{nonce:016x}"));
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt as _;
            let mut b = std::fs::DirBuilder::new();
            b.mode(0o700);
            b
        };
        #[cfg(not(unix))]
        let builder = std::fs::DirBuilder::new();
        match builder.create(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "failed to allocate exclusive yt-dlp subtitle scratch directory",
    ))
}

/// Maps Outspike's raw `proxy_setting` string into a direct `--proxy <val>` override:
/// - `"none"` -> `Some("")` (explicitly disables OS/env proxy inside `yt-dlp`)
/// - non-empty URI -> `Some(uri)` (explicit proxy)
/// - empty -> `None`
pub fn resolve_yt_dlp_proxy_arg(proxy_setting: &str) -> Option<&str> {
    let trimmed = proxy_setting.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        Some("")
    } else if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Resolves the effective `--proxy <val>` argument for `yt-dlp` across all 3 Outspike proxy tiers
/// (explicit setting, environment variables, and macOS `scutil` / Windows WinINET system proxy),
/// upgrading `socks5://` / `socks://` to `socks5h://` remote-DNS resolution for 1:1 parity with `ureq`.
pub fn resolve_effective_yt_dlp_proxy_arg(proxy_setting: &str) -> CoreResult<Option<String>> {
    crate::youtube_api::resolve_effective_proxy_uri(proxy_setting)
}

fn run_command_with_timeout_opts(
    cmd: &mut Command,
    timeout: Duration,
    capture_stdout: bool,
) -> std::io::Result<std::process::Output> {
    use std::io::Read as _;

    if capture_stdout {
        cmd.stdout(Stdio::piped());
    } else {
        cmd.stdout(Stdio::null());
    }
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    std::thread::scope(|scope| {
        let out_reader = scope.spawn(move || {
            let mut buf = Vec::new();
            if let Some(ref mut pipe) = stdout_pipe {
                let _ = pipe.take(512 * 1024).read_to_end(&mut buf);
            }
            buf
        });
        let err_reader = scope.spawn(move || {
            let mut buf = Vec::new();
            if let Some(ref mut pipe) = stderr_pipe {
                let _ = pipe.take(512 * 1024).read_to_end(&mut buf);
            }
            buf
        });

        let deadline = Instant::now() + timeout;
        let mut sleep_ms = 5_u64;
        let status = loop {
            if let Some(st) = child.try_wait()? {
                break st;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "yt-dlp subprocess timed out",
                ));
            }
            std::thread::sleep(Duration::from_millis(sleep_ms));
            sleep_ms = (sleep_ms * 2).min(40);
        };

        let stdout = out_reader.join().unwrap_or_default();
        let stderr = err_reader.join().unwrap_or_default();
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    })
}

fn run_command_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> std::io::Result<std::process::Output> {
    run_command_with_timeout_opts(cmd, timeout, true)
}

/// Checks if `yt-dlp` CLI is installed and executable on the host machine (cached per process).
pub fn is_yt_dlp_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let mut cmd = Command::new("yt-dlp");
        crate::configure_hidden_command(&mut cmd);
        cmd.arg("--version");
        run_command_with_timeout(&mut cmd, Duration::from_secs(5))
            .is_ok_and(|out| out.status.success())
    })
}

pub(super) fn fetch_transcript_via_yt_dlp(
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
) -> CoreResult<Vec<TranscriptSegment>> {
    let clean_id = video_id.trim();
    if !is_valid_youtube_video_id(clean_id) {
        return Err(CoreError::InvalidInput(
            "invalid YouTube video_id format".to_owned(),
        ));
    }
    if !is_yt_dlp_available() {
        return Err(CoreError::TranscriptUnavailable(
            "Pure-Rust timedtext unavailable and yt-dlp is not installed on PATH".to_owned(),
        ));
    }

    let temp_dir = create_exclusive_sub_temp_dir()?;
    let _cleanup = TempDirGuard(temp_dir.clone());

    run_yt_dlp_in_dir(&temp_dir, clean_id, preferred_lang, proxy_setting)
}

pub fn sort_subtitle_candidates(candidate_paths: &mut [PathBuf], pref_lower: &str) {
    candidate_paths.sort_by(|a, b| {
        let rank_path = |p: &Path| {
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let matches_pref = name.contains(&format!(".{pref_lower}"));
            let matches_en = name.contains(".en");
            let is_json3 = ext == "json3";
            let is_not_orig_auto = !name.contains("auto") && !name.contains("-orig");
            (
                std::cmp::Reverse(matches_pref),
                std::cmp::Reverse(matches_en),
                std::cmp::Reverse(is_json3),
                std::cmp::Reverse(is_not_orig_auto),
                name,
            )
        };
        rank_path(a).cmp(&rank_path(b))
    });
}

fn run_yt_dlp_in_dir(
    temp_dir: &Path,
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
) -> CoreResult<Vec<TranscriptSegment>> {
    let clean_pref = sanitize_lang_tag(preferred_lang);
    let lang_pattern = match clean_pref {
        Some(pref) => format!("{pref}.*,{pref},en.*,en"),
        None => "en.*,en".to_owned(),
    };
    let out_tpl = temp_dir.join("sub.%(ext)s");
    let url = format!("https://www.youtube.com/watch?v={video_id}");

    let mut cmd = Command::new("yt-dlp");
    crate::configure_hidden_command(&mut cmd);
    cmd.args([
        "--ignore-config",
        "--skip-download",
        "--no-playlist",
        "--no-progress",
        "--no-warnings",
        "--socket-timeout",
        "15",
        "--retries",
        "2",
        "--write-subs",
        "--write-auto-subs",
        "--sub-langs",
        &lang_pattern,
        "--sub-format",
        "json3/vtt",
    ]);

    if let Some(proxy_arg) = resolve_effective_yt_dlp_proxy_arg(proxy_setting)? {
        cmd.args(["--proxy", &proxy_arg]);
    }

    cmd.arg("-o").arg(&out_tpl).arg("--").arg(&url);
    let output = run_command_with_timeout_opts(&mut cmd, YT_DLP_TIMEOUT, false)?;
    if !output.status.success() {
        let raw_stderr = String::from_utf8_lossy(&output.stderr);
        let redacted = crate::youtube_api::redact_proxy_credentials_in_text(&raw_stderr);
        return Err(CoreError::TranscriptUnavailable(format!(
            "yt-dlp subtitle extraction failed: {}",
            redacted.chars().take(240).collect::<String>()
        )));
    }

    let pref_lower = clean_pref.unwrap_or("en").to_ascii_lowercase();
    let mut candidate_paths: Vec<PathBuf> = std::fs::read_dir(temp_dir)?
        .flatten()
        .filter(|entry| {
            entry.file_type().is_ok_and(|ft| ft.is_file())
                && entry
                    .metadata()
                    .is_ok_and(|m| m.len() <= MAX_SUBTITLE_FILE_BYTES)
        })
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|s| s.to_str()).is_some_and(|ext| {
                ext.eq_ignore_ascii_case("json3")
                    || ext.eq_ignore_ascii_case("vtt")
                    || ext.eq_ignore_ascii_case("srt")
            })
        })
        .collect();

    sort_subtitle_candidates(&mut candidate_paths, &pref_lower);

    for path in candidate_paths {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if ext.eq_ignore_ascii_case("json3")
            && let Ok(content) = std::fs::read_to_string(&path)
            && let Ok(segs) = parse_timedtext_json3(&content)
        {
            return Ok(segs);
        }
        if (ext.eq_ignore_ascii_case("vtt") || ext.eq_ignore_ascii_case("srt"))
            && let Ok(content) = std::fs::read_to_string(&path)
            && let Ok(segs) = parse_webvtt(&content)
        {
            return Ok(segs);
        }
    }

    Err(CoreError::TranscriptUnavailable(
        "yt-dlp completed without producing subtitle files".to_owned(),
    ))
}
