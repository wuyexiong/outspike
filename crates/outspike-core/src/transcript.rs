use crate::{CoreError, CoreResult, models::TranscriptSegment};
use serde::Deserialize;
use std::{
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use ureq::Agent;

/// Metadata of a single YouTube public caption track embedded in watch page `captionTracks`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackMeta {
    pub base_url: String,
    #[serde(default)]
    pub language_code: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub is_translatable: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct TimedTextJson3 {
    #[serde(default)]
    events: Vec<Json3Event>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Json3Event {
    t_start_ms: Option<u64>,
    d_duration_ms: Option<u64>,
    #[serde(default)]
    segs: Vec<Json3Seg>,
}

#[derive(Debug, Deserialize)]
struct Json3Seg {
    utf8: Option<String>,
}

/// Extracts balanced JSON array slice following `"captionTracks":` from YouTube watch HTML or player JSON.
pub fn extract_caption_tracks_from_html(html: &str) -> CoreResult<Vec<CaptionTrackMeta>> {
    let marker = "\"captionTracks\"";
    let Some(marker_idx) = html.find(marker) else {
        return Err(CoreError::TranscriptUnavailable(
            "No captionTracks found in video player response".to_owned(),
        ));
    };
    let after_marker = &html[marker_idx + marker.len()..];
    let Some(open_rel) = after_marker.find('[') else {
        return Err(CoreError::TranscriptUnavailable(
            "Malformed captionTracks array start".to_owned(),
        ));
    };

    let slice = &after_marker[open_rel..];
    let mut depth: usize = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut end_idx: Option<usize> = None;

    for (idx, ch) in slice.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end_idx = Some(idx + ch.len_utf8());
                    break;
                }
            }
            _ => {}
        }
    }

    let Some(end) = end_idx else {
        return Err(CoreError::TranscriptUnavailable(
            "Unterminated captionTracks JSON array".to_owned(),
        ));
    };

    let raw_array = &slice[..end];
    let tracks: Vec<CaptionTrackMeta> = serde_json::from_str(raw_array)?;
    if tracks.is_empty() {
        return Err(CoreError::TranscriptUnavailable(
            "captionTracks array is empty".to_owned(),
        ));
    }
    Ok(tracks)
}

/// Chooses the highest-quality caption track matching `preferred_lang` (manual > ASR, preferred_lang > English > first).
pub fn choose_best_caption_track<'a>(
    tracks: &'a [CaptionTrackMeta],
    preferred_lang: &str,
) -> Option<&'a CaptionTrackMeta> {
    if tracks.is_empty() {
        return None;
    }
    let pref = preferred_lang.trim().to_ascii_lowercase();
    let matches_lang = |code: &str, target: &str| {
        !target.is_empty()
            && target != "any"
            && code.trim().to_ascii_lowercase().starts_with(target)
    };
    let is_manual = |t: &CaptionTrackMeta| t.kind.as_deref() != Some("asr");

    if let Some(t) = tracks
        .iter()
        .find(|t| is_manual(t) && matches_lang(&t.language_code, &pref))
    {
        return Some(t);
    }
    if let Some(t) = tracks
        .iter()
        .find(|t| matches_lang(&t.language_code, &pref))
    {
        return Some(t);
    }
    if let Some(t) = tracks
        .iter()
        .find(|t| is_manual(t) && matches_lang(&t.language_code, "en"))
    {
        return Some(t);
    }
    if let Some(t) = tracks.iter().find(|t| matches_lang(&t.language_code, "en")) {
        return Some(t);
    }
    tracks
        .iter()
        .find(|t| is_manual(t))
        .or_else(|| tracks.first())
}

fn normalize_caption_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_owned()
}

/// Decodes XML / HTML entities (`&amp;`, `&#39;`, `&quot;`, `&lt;`, `&gt;`, `&#10;`, `&#x27;`) and strips inline tags.
pub fn decode_xml_caption_text(input: &str) -> String {
    let mut stripped = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => {
                in_tag = true;
                stripped.push(' ');
            }
            '>' => {
                in_tag = false;
            }
            _ if !in_tag => stripped.push(ch),
            _ => {}
        }
    }

    let mut decoded = String::with_capacity(stripped.len());
    let mut rest = stripped.as_str();
    while let Some(amp_idx) = rest.find('&') {
        decoded.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_rel) = after_amp.find(';')
            && semi_rel <= 12
        {
            let entity = &after_amp[..semi_rel];
            let replacement = match entity {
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
            if let Some(ch) = replacement {
                decoded.push(ch);
                rest = &after_amp[semi_rel + 1..];
                continue;
            }
        }
        decoded.push('&');
        rest = after_amp;
    }
    decoded.push_str(rest);
    normalize_caption_text(&decoded)
}

/// Splits segments straddling the `45.0s` boundary and marks `is_golden_hook` for `00:00 - 00:45`.
pub fn finalize_and_split_golden_hook(
    raw_segments: Vec<(f64, f64, String)>,
) -> Vec<TranscriptSegment> {
    let boundary = TranscriptSegment::GOLDEN_HOOK_WINDOW_SEC;
    let mut output = Vec::with_capacity(raw_segments.len());

    for (start_raw, dur_raw, text_raw) in raw_segments {
        let text = normalize_caption_text(&text_raw);
        if text.is_empty() {
            continue;
        }
        let start = start_raw.max(0.0);
        let dur = dur_raw.max(0.0);
        let end = start + dur;

        if start < boundary && end > boundary && dur > 0.2 {
            let words: Vec<&str> = text.split_whitespace().collect();
            if words.len() >= 2 {
                let ratio = ((boundary - start) / dur).clamp(0.1, 0.9);
                let split_idx =
                    ((words.len() as f64 * ratio).round() as usize).clamp(1, words.len() - 1);
                let first_text = words[..split_idx].join(" ");
                let second_text = words[split_idx..].join(" ");

                output.push(TranscriptSegment::new(start, boundary - start, first_text));
                output.push(TranscriptSegment::new(
                    boundary,
                    end - boundary,
                    second_text,
                ));
                continue;
            }
        }

        output.push(TranscriptSegment::new(start, dur, text));
    }

    output
}

/// Partitions transcript segments into `([00:00 - 00:45) Golden Hook, [00:45 - End] Body)`.
pub fn partition_golden_hook(
    segments: &[TranscriptSegment],
) -> (Vec<&TranscriptSegment>, Vec<&TranscriptSegment>) {
    segments.iter().partition(|seg| seg.is_golden_hook)
}

/// Parses YouTube `timedtext` `fmt=json3` payload into timeline segments with `00:00 - 00:45` Golden Hook marking.
pub fn parse_timedtext_json3(raw_json: &str) -> CoreResult<Vec<TranscriptSegment>> {
    let parsed: TimedTextJson3 = serde_json::from_str(raw_json)?;
    let mut raw_segments = Vec::with_capacity(parsed.events.len());

    for ev in parsed.events {
        let Some(start_ms) = ev.t_start_ms else {
            continue;
        };
        if ev.segs.is_empty() {
            continue;
        }
        let mut combined = String::new();
        for seg in ev.segs {
            if let Some(s) = seg.utf8 {
                combined.push_str(&s);
            }
        }
        let clean = normalize_caption_text(&combined);
        if clean.is_empty() {
            continue;
        }
        let start_sec = start_ms as f64 / 1_000.0;
        let dur_sec = ev.d_duration_ms.unwrap_or(0) as f64 / 1_000.0;
        raw_segments.push((start_sec, dur_sec, clean));
    }

    let segments = finalize_and_split_golden_hook(raw_segments);
    if segments.is_empty() {
        return Err(CoreError::TranscriptUnavailable(
            "JSON3 timedtext contained zero spoken segments".to_owned(),
        ));
    }
    Ok(segments)
}

fn extract_xml_attr<'a>(tag_header: &'a str, attr_name: &str) -> Option<&'a str> {
    let mut search = tag_header;
    while let Some(pos) = search.find(attr_name) {
        let before_ok = pos == 0
            || search[..pos]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        let after = &search[pos + attr_name.len()..].trim_start();
        if before_ok && let Some(after_eq) = after.strip_prefix('=') {
            let trimmed = after_eq.trim_start();
            if let Some(quote) = trimmed.chars().next()
                && (quote == '"' || quote == '\'')
            {
                let inner = &trimmed[1..];
                if let Some(end_q) = inner.find(quote) {
                    return Some(&inner[..end_q]);
                }
            }
        }
        search = &search[pos + attr_name.len()..];
    }
    None
}

/// Parses YouTube `timedtext` XML (`<text start="1.2" dur="3.4">...` or `<p t="1200" d="3400">...`).
pub fn parse_timedtext_xml(raw_xml: &str) -> CoreResult<Vec<TranscriptSegment>> {
    let mut raw_segments: Vec<(f64, f64, String)> = Vec::new();

    for (tag_name, start_attr, dur_attr, scale) in [
        ("text", "start", "dur", 1.0_f64),
        ("p", "t", "d", 0.001_f64),
    ] {
        let open_pat = format!("<{tag_name}");
        let close_pat = format!("</{tag_name}>");
        let mut cursor = raw_xml;

        while let Some(open_idx) = cursor.find(&open_pat) {
            let after_open = &cursor[open_idx + open_pat.len()..];
            let Some(first_ch) = after_open.chars().next() else {
                break;
            };
            if !first_ch.is_whitespace() && first_ch != '>' {
                cursor = after_open;
                continue;
            }
            let Some(gt_idx) = after_open.find('>') else {
                break;
            };
            let header = &after_open[..gt_idx];
            if header.trim_end().ends_with('/') {
                cursor = &after_open[gt_idx + 1..];
                continue;
            }
            let body_and_rest = &after_open[gt_idx + 1..];
            let Some(close_idx) = body_and_rest.find(&close_pat) else {
                break;
            };
            let inner_xml = &body_and_rest[..close_idx];

            if let Some(start_str) = extract_xml_attr(header, start_attr)
                && let Ok(start_val) = start_str.parse::<f64>()
            {
                let dur_val = extract_xml_attr(header, dur_attr)
                    .and_then(|d| d.parse::<f64>().ok())
                    .unwrap_or(0.0);
                let text = decode_xml_caption_text(inner_xml);
                if !text.is_empty() {
                    raw_segments.push((start_val * scale, dur_val * scale, text));
                }
            }

            cursor = &body_and_rest[close_idx + close_pat.len()..];
        }

        if !raw_segments.is_empty() {
            break;
        }
    }

    let segments = finalize_and_split_golden_hook(raw_segments);
    if segments.is_empty() {
        return Err(CoreError::TranscriptUnavailable(
            "XML timedtext contained zero spoken segments".to_owned(),
        ));
    }
    Ok(segments)
}

fn parse_vtt_timestamp(ts: &str) -> Option<f64> {
    let clean = ts.trim().replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => {
            let hours = h.parse::<f64>().ok()?;
            let mins = m.parse::<f64>().ok()?;
            let secs = s.parse::<f64>().ok()?;
            Some(hours * 3_600.0 + mins * 60.0 + secs)
        }
        [m, s] => {
            let mins = m.parse::<f64>().ok()?;
            let secs = s.parse::<f64>().ok()?;
            Some(mins * 60.0 + secs)
        }
        _ => None,
    }
}

/// Parses WebVTT / SRT subtitle content (used by `yt-dlp` local fallback).
pub fn parse_webvtt(raw_vtt: &str) -> CoreResult<Vec<TranscriptSegment>> {
    let mut raw_segments: Vec<(f64, f64, String)> = Vec::new();
    let mut current_window: Option<(f64, f64)> = None;
    let mut current_lines: Vec<String> = Vec::new();

    for line in raw_vtt.lines() {
        let trimmed = line.trim();
        if let Some((lhs, rhs)) = trimmed.split_once("-->") {
            if let Some((s, d)) = current_window.take()
                && !current_lines.is_empty()
            {
                let text = decode_xml_caption_text(&current_lines.join(" "));
                if !text.is_empty() {
                    raw_segments.push((s, d, text));
                }
                current_lines.clear();
            }
            let rhs_time = rhs.split_whitespace().next().unwrap_or(rhs);
            if let (Some(start), Some(end)) =
                (parse_vtt_timestamp(lhs), parse_vtt_timestamp(rhs_time))
            {
                current_window = Some((start, (end - start).max(0.0)));
            }
        } else if trimmed.is_empty() {
            if let Some((s, d)) = current_window.take()
                && !current_lines.is_empty()
            {
                let text = decode_xml_caption_text(&current_lines.join(" "));
                if !text.is_empty() {
                    raw_segments.push((s, d, text));
                }
                current_lines.clear();
            }
        } else if current_window.is_some() {
            current_lines.push(trimmed.to_owned());
        }
    }

    if let Some((s, d)) = current_window.take()
        && !current_lines.is_empty()
    {
        let text = decode_xml_caption_text(&current_lines.join(" "));
        if !text.is_empty() {
            raw_segments.push((s, d, text));
        }
    }

    // Deduplicate rolling WebVTT lines where consecutive cues repeat identical text
    let mut deduped: Vec<(f64, f64, String)> = Vec::with_capacity(raw_segments.len());
    for (s, d, text) in raw_segments {
        if deduped.last().is_some_and(|(_, _, prev)| prev == &text) {
            continue;
        }
        deduped.push((s, d, text));
    }

    let segments = finalize_and_split_golden_hook(deduped);
    if segments.is_empty() {
        return Err(CoreError::TranscriptUnavailable(
            "WebVTT subtitle contained zero spoken segments".to_owned(),
        ));
    }
    Ok(segments)
}

fn ensure_json3_url(base_url: &str) -> String {
    if base_url.contains("fmt=json3") {
        base_url.to_owned()
    } else if base_url.contains('?') {
        format!("{base_url}&fmt=json3")
    } else {
        format!("{base_url}?fmt=json3")
    }
}

fn fetch_transcript_from_watch_html(
    agent: &Agent,
    html: &str,
    preferred_lang: &str,
) -> CoreResult<Vec<TranscriptSegment>> {
    let tracks = extract_caption_tracks_from_html(html)?;
    let chosen = choose_best_caption_track(&tracks, preferred_lang).ok_or_else(|| {
        CoreError::TranscriptUnavailable("No matching caption track available".to_owned())
    })?;

    // Try JSON3 first, then fall back to raw XML baseUrl
    let json3_url = ensure_json3_url(&chosen.base_url);
    if let Ok(t_resp) = agent.get(&json3_url).call()
        && let Ok(body) = t_resp.into_body().read_to_string()
        && !body.trim().is_empty()
    {
        if body.trim_start().starts_with('{')
            && let Ok(segs) = parse_timedtext_json3(&body)
        {
            return Ok(segs);
        }
        if body.trim_start().starts_with('<')
            && let Ok(segs) = parse_timedtext_xml(&body)
        {
            return Ok(segs);
        }
    }

    let xml_resp = agent
        .get(&chosen.base_url)
        .call()
        .map_err(|e| CoreError::Http {
            endpoint: "timedtext".to_owned(),
            message: e.to_string(),
        })?;
    let xml_body = xml_resp
        .into_body()
        .read_to_string()
        .map_err(|e| CoreError::Http {
            endpoint: "timedtext".to_owned(),
            message: e.to_string(),
        })?;

    if xml_body.trim_start().starts_with('{') {
        parse_timedtext_json3(&xml_body)
    } else {
        parse_timedtext_xml(&xml_body)
    }
}

/// Combined outcome from a single YouTube watch-page fetch so callers can reuse the HTML
/// for `Most Replayed` heatmap and Storyboard parsing without issuing a second request.
pub struct TranscriptWithWatchHtml {
    pub transcript: CoreResult<Vec<TranscriptSegment>>,
    pub watch_html: Option<String>,
    pub watch_page_error: Option<String>,
}

/// Maps Outspike's `proxy_setting` into the `--proxy <val>` argument for `yt-dlp`:
/// - `"none"` -> `Some("")` (explicitly disables OS/env proxy inside `yt-dlp`)
/// - non-empty URI -> `Some(uri)` (explicit proxy)
/// - empty -> `None` (omit `--proxy` so `yt-dlp` inherits env/OS proxy)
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

/// Checks if `yt-dlp` CLI is installed and executable on the host machine.
pub fn is_yt_dlp_available() -> bool {
    let mut cmd = Command::new("yt-dlp");
    crate::configure_hidden_command(&mut cmd);
    cmd.arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

fn fetch_transcript_via_yt_dlp(
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
) -> CoreResult<Vec<TranscriptSegment>> {
    if !is_yt_dlp_available() {
        return Err(CoreError::TranscriptUnavailable(
            "Pure-Rust timedtext unavailable and yt-dlp is not installed on PATH".to_owned(),
        ));
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp_dir = std::env::temp_dir().join(format!(
        "outspike_sub_{}_{}_{}",
        std::process::id(),
        video_id,
        nonce
    ));
    std::fs::create_dir_all(&temp_dir)?;

    let result = run_yt_dlp_in_dir(&temp_dir, video_id, preferred_lang, proxy_setting);
    let _ = std::fs::remove_dir_all(&temp_dir);
    result
}

fn run_yt_dlp_in_dir(
    temp_dir: &Path,
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
) -> CoreResult<Vec<TranscriptSegment>> {
    let lang_pattern = if preferred_lang.trim().is_empty() || preferred_lang == "any" {
        "en.*,en".to_owned()
    } else {
        format!("{0}.*,{0},en.*,en", preferred_lang.trim())
    };
    let out_tpl = temp_dir.join("sub.%(ext)s");
    let url = format!("https://www.youtube.com/watch?v={video_id}");

    let mut cmd = Command::new("yt-dlp");
    crate::configure_hidden_command(&mut cmd);
    cmd.args([
        "--skip-download",
        "--no-playlist",
        "--write-subs",
        "--write-auto-subs",
        "--sub-langs",
        &lang_pattern,
        "--sub-format",
        "json3/vtt",
    ]);

    if let Some(proxy_arg) = resolve_yt_dlp_proxy_arg(proxy_setting) {
        cmd.args(["--proxy", proxy_arg]);
    }

    cmd.arg("-o").arg(&out_tpl).arg(&url);
    let output = cmd.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CoreError::TranscriptUnavailable(format!(
            "yt-dlp subtitle extraction failed: {}",
            stderr.chars().take(240).collect::<String>()
        )));
    }

    let entries = std::fs::read_dir(temp_dir)?;
    for entry in entries.flatten() {
        let path = entry.path();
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

/// Zero-quota YouTube timeline transcript extractor that also returns the raw watch HTML
/// when fetched so Step 2.2 retention/storyboard extraction avoids a duplicate YouTube HTTP request.
pub fn fetch_video_transcript_with_watch_html(
    agent: &Agent,
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
    allow_yt_dlp_fallback: bool,
) -> TranscriptWithWatchHtml {
    let (watch_html, watch_page_error, primary_res) =
        match crate::retention::fetch_watch_page_html_from_base(
            agent,
            crate::retention::YOUTUBE_WATCH_BASE,
            video_id,
        ) {
            Ok(html) => {
                let parsed = fetch_transcript_from_watch_html(agent, &html, preferred_lang);
                (Some(html), None, parsed)
            }
            Err(err) => {
                let err_msg = err.to_string();
                (None, Some(err_msg), Err(err))
            }
        };

    let transcript = match primary_res {
        Ok(segments) => Ok(segments),
        Err(primary_err) => {
            if allow_yt_dlp_fallback {
                fetch_transcript_via_yt_dlp(video_id, preferred_lang, proxy_setting)
                    .or(Err(primary_err))
            } else {
                Err(primary_err)
            }
        }
    };

    TranscriptWithWatchHtml {
        transcript,
        watch_html,
        watch_page_error,
    }
}

/// Zero-quota YouTube timeline transcript extractor:
/// Attempts pure-Rust `captionTracks` / `timedtext` (JSON3 + XML) first, with optional local `yt-dlp` fallback.
pub fn fetch_video_transcript(
    agent: &Agent,
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
    allow_yt_dlp_fallback: bool,
) -> CoreResult<Vec<TranscriptSegment>> {
    fetch_video_transcript_with_watch_html(
        agent,
        video_id,
        preferred_lang,
        proxy_setting,
        allow_yt_dlp_fallback,
    )
    .transcript
}
