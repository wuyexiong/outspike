mod yt_dlp;

use self::yt_dlp::fetch_transcript_via_yt_dlp;
#[doc(hidden)]
pub use self::yt_dlp::sort_subtitle_candidates;
pub use self::yt_dlp::{
    is_yt_dlp_available, resolve_effective_yt_dlp_proxy_arg, resolve_yt_dlp_proxy_arg,
};

use crate::{CoreError, CoreResult, models::TranscriptSegment};
use serde::Deserialize;
use std::time::Duration;
use ureq::Agent;

const YT_DLP_TIMEOUT: Duration = Duration::from_secs(30);

/// Validates a YouTube video identifier (`[A-Za-z0-9_-]{1,32}`) before URL interpolation or subprocess execution.
pub fn is_valid_youtube_video_id(video_id: &str) -> bool {
    let b = video_id.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_')
}

fn sanitize_lang_tag(preferred_lang: &str) -> Option<&str> {
    let trimmed = preferred_lang.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("any")
        || trimmed.len() > 16
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        None
    } else {
        Some(trimmed)
    }
}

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
    let mut cursor = html;
    let mut found_marker = false;
    let mut saw_empty_array = false;

    while let Some(marker_idx) = cursor.find(marker) {
        found_marker = true;
        let after_marker = &cursor[marker_idx + marker.len()..];
        cursor = after_marker;

        let after_ws = after_marker.trim_start();
        let Some(after_colon) = after_ws.strip_prefix(':') else {
            continue;
        };
        let slice = after_colon.trim_start();
        if !slice.starts_with('[') {
            continue;
        }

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
            continue;
        };

        let raw_array = &slice[..end];
        if let Ok(tracks) = serde_json::from_str::<Vec<CaptionTrackMeta>>(raw_array) {
            if tracks.is_empty() {
                saw_empty_array = true;
                continue;
            }
            return Ok(tracks);
        }
    }

    if saw_empty_array {
        Err(CoreError::TranscriptUnavailable(
            "captionTracks array is empty".to_owned(),
        ))
    } else if found_marker {
        Err(CoreError::TranscriptUnavailable(
            "Malformed captionTracks array start".to_owned(),
        ))
    } else {
        Err(CoreError::TranscriptUnavailable(
            "No captionTracks found in video player response".to_owned(),
        ))
    }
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

/// Decodes XML / HTML entities (`&amp;`, `&#39;`, `&quot;`, `&lt;`, `&gt;`, `&#10;`, `&#x27;`) and strips inline tags
/// without inserting spaces between SRV3 per-character `<s>` / `<c>` / `<b>` tags on CJK text.
pub fn decode_xml_caption_text(input: &str) -> String {
    let mut stripped = String::with_capacity(input.len());
    let mut in_tag = false;
    let mut tag_buf = String::new();
    for ch in input.chars() {
        match ch {
            '<' => {
                in_tag = true;
                tag_buf.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let tag_name = tag_buf
                    .trim()
                    .trim_start_matches('/')
                    .trim_end_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                if matches!(tag_name.to_ascii_lowercase().as_str(), "br" | "p" | "div") {
                    stripped.push(' ');
                }
                tag_buf.clear();
            }
            _ if in_tag => tag_buf.push(ch),
            _ => stripped.push(ch),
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
    mut raw_segments: Vec<(f64, f64, String)>,
) -> Vec<TranscriptSegment> {
    raw_segments.sort_by(|a, b| a.0.total_cmp(&b.0));
    let boundary = TranscriptSegment::GOLDEN_HOOK_WINDOW_SEC;
    let mut output = Vec::with_capacity(raw_segments.len());

    for idx in 0..raw_segments.len() {
        let (start_raw, dur_raw, ref text_raw) = raw_segments[idx];
        let text = normalize_caption_text(text_raw);
        if text.is_empty() {
            continue;
        }
        let start = start_raw.max(0.0);
        let next_start = raw_segments
            .get(idx + 1)
            .map(|(ns, _, _)| ns.max(0.0))
            .filter(|&ns| ns > start);
        // YouTube `timedtext` linger durations often overlap the next cue's start; clamp before
        // splitting across `45.0s` so pre-45s cues never push a `45.0s` fragment ahead of a `44.0s` cue.
        let dur = match next_start {
            Some(ns) if start < boundary && ns < boundary && start + dur_raw.max(0.0) > ns => {
                (ns - start).max(0.0)
            }
            _ => dur_raw.max(0.0),
        };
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

    let flush_vtt_cue = |window: Option<(f64, f64)>,
                         lines: &mut Vec<String>,
                         prev_lines: &mut Vec<String>,
                         raw_segments: &mut Vec<(f64, f64, String)>| {
        if let Some((s, d)) = window
            && !lines.is_empty()
        {
            let decoded_lines: Vec<String> = lines
                .iter()
                .map(|l| decode_xml_caption_text(l))
                .filter(|l| !l.is_empty())
                .collect();
            lines.clear();
            if decoded_lines.is_empty() {
                return;
            }
            // Strip rolling WebVTT karaoke overlap where the top line(s) repeat the previous cue's tail.
            let max_overlap = prev_lines.len().min(decoded_lines.len());
            let mut overlap = 0usize;
            for k in (1..=max_overlap).rev() {
                if prev_lines[prev_lines.len() - k..] == decoded_lines[..k] {
                    overlap = k;
                    break;
                }
            }
            let novel = &decoded_lines[overlap..];
            prev_lines.clone_from(&decoded_lines);
            if novel.is_empty() {
                return;
            }
            let text = normalize_caption_text(&novel.join(" "));
            if !text.is_empty() {
                raw_segments.push((s, d, text));
            }
        } else {
            lines.clear();
        }
    };

    let mut prev_cue_lines: Vec<String> = Vec::new();

    for line in raw_vtt.lines() {
        let trimmed = line.trim();
        if let Some((lhs, rhs)) = trimmed.split_once("-->") {
            flush_vtt_cue(
                current_window.take(),
                &mut current_lines,
                &mut prev_cue_lines,
                &mut raw_segments,
            );
            let rhs_time = rhs.split_whitespace().next().unwrap_or(rhs);
            if let (Some(start), Some(end)) =
                (parse_vtt_timestamp(lhs), parse_vtt_timestamp(rhs_time))
            {
                current_window = Some((start, (end - start).max(0.0)));
            }
        } else if trimmed.is_empty() {
            flush_vtt_cue(
                current_window.take(),
                &mut current_lines,
                &mut prev_cue_lines,
                &mut raw_segments,
            );
        } else if current_window.is_some() {
            current_lines.push(trimmed.to_owned());
        }
    }

    flush_vtt_cue(
        current_window.take(),
        &mut current_lines,
        &mut prev_cue_lines,
        &mut raw_segments,
    );

    // Deduplicate consecutive identical spoken cues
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

/// Strictly extracts `(authority_lower, host_lower)` from an `http://` or `https://` URL,
/// rejecting protocol-relative URLs, RFC 3986 `userinfo@` authority confusion, control bytes,
/// and invalid port suffixes.
pub(crate) fn extract_strict_http_authority_and_host(
    raw_url: &str,
) -> Result<(String, String), &'static str> {
    let trimmed = raw_url.trim();
    if trimmed.starts_with("//") {
        return Err("protocol-relative URLs are not permitted");
    }
    let lower = trimmed.to_ascii_lowercase();
    let after_scheme = if let Some(rest) = lower.strip_prefix("https://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("http://") {
        rest
    } else {
        return Err("unsupported URL scheme");
    };

    let authority = after_scheme
        .split(['/', '?', '#', '\\'])
        .next()
        .unwrap_or("");
    if authority.is_empty() {
        return Err("URL authority is empty");
    }
    if authority.contains('@') {
        return Err("URL userinfo '@' authority is forbidden");
    }
    if authority
        .bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err("URL authority contains whitespace or control bytes");
    }

    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6_host, suffix)) = after_open.split_once(']') else {
            return Err("unclosed IPv6 host bracket");
        };
        if ipv6_host.is_empty() {
            return Err("empty IPv6 host");
        }
        if let Some(port) = suffix.strip_prefix(':') {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return Err("invalid URL port");
            }
        } else if !suffix.is_empty() {
            return Err("unexpected trailing characters after IPv6 host");
        }
        format!("[{ipv6_host}]")
    } else if let Some((h, port)) = authority.split_once(':') {
        if h.is_empty() || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid host:port authority");
        }
        h.to_owned()
    } else {
        authority.to_owned()
    };

    Ok((authority.to_owned(), host))
}

pub(crate) fn is_trusted_youtube_media_host(host_lower: &str) -> bool {
    const ALLOWED_ROOTS: &[&str] = &[
        "youtube.com",
        "googlevideo.com",
        "ytimg.com",
        "ggpht.com",
        "googleusercontent.com",
    ];
    ALLOWED_ROOTS.iter().any(|root| {
        host_lower == *root
            || (host_lower.len() > root.len()
                && host_lower.ends_with(root)
                && host_lower.as_bytes()[host_lower.len() - root.len() - 1] == b'.')
    })
}

fn resolve_timedtext_url(raw_base_url: &str, watch_base_url: &str) -> CoreResult<String> {
    let trimmed = raw_base_url.trim().replace("\\u0026", "&");
    if trimmed.starts_with("//") {
        return Err(CoreError::InvalidInput(
            "protocol-relative captionTrack baseUrl is forbidden".to_owned(),
        ));
    }
    if trimmed.starts_with('/') {
        let base = watch_base_url.trim_end_matches('/');
        let _ = extract_strict_http_authority_and_host(base).map_err(|reason| {
            CoreError::InvalidInput(format!("invalid watch_base_url '{base}': {reason}"))
        })?;
        return Ok(format!("{base}{trimmed}"));
    }

    let (authority, host) = extract_strict_http_authority_and_host(&trimmed).map_err(|reason| {
        CoreError::InvalidInput(format!("rejected captionTrack baseUrl: {reason}"))
    })?;

    let watch_origin_matches = extract_strict_http_authority_and_host(watch_base_url)
        .is_ok_and(|(watch_auth, _)| watch_auth == authority);
    let is_youtube_host = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "googlevideo.com"
        || host.ends_with(".googlevideo.com");
    if !is_youtube_host && !watch_origin_matches {
        return Err(CoreError::InvalidInput(format!(
            "rejected untrusted captionTrack host '{host}'"
        )));
    }
    Ok(trimmed)
}

fn fetch_transcript_from_watch_html_with_base(
    agent: &Agent,
    html: &str,
    preferred_lang: &str,
    watch_base_url: &str,
) -> CoreResult<Vec<TranscriptSegment>> {
    let tracks = extract_caption_tracks_from_html(html)?;
    let chosen = choose_best_caption_track(&tracks, preferred_lang).ok_or_else(|| {
        CoreError::TranscriptUnavailable("No matching caption track available".to_owned())
    })?;
    let resolved_base = resolve_timedtext_url(&chosen.base_url, watch_base_url)?;

    // Try JSON3 first, then fall back to raw XML baseUrl
    let json3_url = ensure_json3_url(&resolved_base);
    let mut json3_http_err: Option<u16> = None;
    if let Ok(t_resp) = agent.get(&json3_url).call() {
        let t_status = t_resp.status().as_u16();
        if (200..300).contains(&t_status) {
            if let Ok(body) = t_resp.into_body().read_to_string()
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
        } else {
            json3_http_err = Some(t_status);
        }
    }

    let xml_resp = agent
        .get(&resolved_base)
        .call()
        .map_err(|e| CoreError::Http {
            endpoint: "timedtext".to_owned(),
            message: e.to_string(),
        })?;
    let xml_status = xml_resp.status().as_u16();
    if !(200..300).contains(&xml_status) {
        return Err(CoreError::Http {
            endpoint: "timedtext".to_owned(),
            message: format!("HTTP {xml_status}"),
        });
    }
    let xml_body = xml_resp
        .into_body()
        .read_to_string()
        .map_err(|e| CoreError::Http {
            endpoint: "timedtext".to_owned(),
            message: e.to_string(),
        })?;
    if xml_body.trim().is_empty() {
        // When `captionTracks` explicitly advertised a track, an empty 0-byte response indicates
        // transient rate-limiting / token enforcement rather than a permanently captionless video.
        let status_note =
            json3_http_err.map_or_else(|| "empty body".to_owned(), |s| format!("HTTP {s} / empty"));
        return Err(CoreError::Http {
            endpoint: "timedtext".to_owned(),
            message: format!("timedtext returned {status_note} despite active captionTracks"),
        });
    }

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

/// Zero-quota YouTube timeline transcript extractor using an explicit watch-page base URL
/// (enabling deterministic local HTTP server tests without hitting live `youtube.com`).
pub fn fetch_video_transcript_with_watch_base(
    agent: &Agent,
    watch_base_url: &str,
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
    allow_yt_dlp_fallback: bool,
) -> TranscriptWithWatchHtml {
    let clean_id = video_id.trim();
    if !is_valid_youtube_video_id(clean_id) {
        let msg = "invalid YouTube video_id format".to_owned();
        return TranscriptWithWatchHtml {
            transcript: Err(CoreError::InvalidInput(msg.clone())),
            watch_html: None,
            watch_page_error: Some(msg),
        };
    }

    let (watch_html, watch_page_error, primary_res) =
        match crate::retention::fetch_watch_page_html_from_base(agent, watch_base_url, clean_id) {
            Ok(html) => {
                let parsed = fetch_transcript_from_watch_html_with_base(
                    agent,
                    &html,
                    preferred_lang,
                    watch_base_url,
                );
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
                fetch_transcript_via_yt_dlp(clean_id, preferred_lang, proxy_setting)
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

/// Zero-quota YouTube timeline transcript extractor that also returns the raw watch HTML
/// when fetched so Step 2.2 retention/storyboard extraction avoids a duplicate YouTube HTTP request.
pub fn fetch_video_transcript_with_watch_html(
    agent: &Agent,
    video_id: &str,
    preferred_lang: &str,
    proxy_setting: &str,
    allow_yt_dlp_fallback: bool,
) -> TranscriptWithWatchHtml {
    fetch_video_transcript_with_watch_base(
        agent,
        crate::retention::YOUTUBE_WATCH_BASE,
        video_id,
        preferred_lang,
        proxy_setting,
        allow_yt_dlp_fallback,
    )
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
