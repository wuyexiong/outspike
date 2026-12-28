//! On-demand single-video retention & lightweight reference signal engine (Step 2.2):
//! - Dual-path `Most Replayed` heatmap extractor (`macroMarkersListEntity` + legacy `heatMarkerRenderer`)
//! - Top 3 separated retention peak window detector cross-bound to transcript, chapters & comment anchors
//! - `playerStoryboardSpecRenderer` metadata parser & frame coordinate resolver (feeds Stage 3.2)
//! - Optional `SponsorBlock` community segment fetcher (silently skipped when absent)
//! - Offline `PacingTelemetry` neutral speaking-pace / proof-density / opening-15s reference panel
//! - Lightweight descriptive `ProductionHintKind` tags (strictly zero black-box 0..100 scoring)

mod heatmap;
mod storyboard;

use crate::{
    CoreError, CoreResult,
    forensics::{
        CommentInsights, VideoChapter, extract_comment_insights, parse_description_chapters,
        parse_timestamp_token,
    },
    i18n::{Locale, tr::inspector},
    models::{ContentStyle, HotComment, TranscriptSegment, VideoOutlier},
    scoring::round2,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ureq::Agent;

pub use heatmap::{
    HeatmapBucket, HeatmapCurve, HeatmapSource, RetentionPeakWindow, bind_retention_peaks,
    detect_retention_peaks, extract_heatmap_from_watch_html,
    extract_player_chapters_from_watch_html,
};
pub use storyboard::{
    SPONSORBLOCK_API_BASE, SponsorSegment, SponsorSummary, StoryboardFrameRef, StoryboardLevel,
    StoryboardSpec, WatchPageSignals, extract_storyboard_from_watch_html,
    extract_watch_page_signals_from_html, fetch_sponsor_segments, fetch_sponsor_segments_from_base,
    parse_sponsorblock_json, parse_storyboard_spec_string, summarize_sponsor_segments,
};

pub const YOUTUBE_WATCH_BASE: &str = "https://www.youtube.com";

/// Language-aware speaking-rate unit used by [`PacingTelemetry`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaceUnit {
    #[default]
    WordsPerMin,
    CjkCharsPerMin,
}

impl PaceUnit {
    pub const fn short_label(self, locale: Locale) -> &'static str {
        match self {
            Self::WordsPerMin => "WPM",
            Self::CjkCharsPerMin => inspector::pace_unit_cjk_per_min(locale),
        }
    }
}

/// Pure-Rust offline speaking-pace and evidence-density reference panel (neutral, never a score).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PacingTelemetry {
    pub unit: PaceUnit,
    pub hook_pace: f64,
    pub body_pace: f64,
    pub overall_pace: f64,
    pub hook_to_body_pace_ratio: Option<f64>,
    pub opening_15s_units: usize,
    pub opening_15s_excerpt: String,
    pub numeric_evidence_count: usize,
    pub numeric_density_per_min: f64,
    pub pause_count: usize,
    pub avg_gap_sec: f64,
    pub spoken_duration_sec: f64,
    pub segment_count: usize,
}

/// Lightweight descriptive production-format hint tags (zero black-box 0..100 scoring).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductionHintKind {
    ScreenCaptureOrDemo,
    CaseStudyOrDataDeck,
    TalkingHeadOrEssay,
    FieldOrHandsOnTest,
    ChapterStructured,
    ToolStackDisclosed,
}

impl ProductionHintKind {
    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::ScreenCaptureOrDemo => inspector::prod_hint_screen_demo(locale),
            Self::CaseStudyOrDataDeck => inspector::prod_hint_case_study(locale),
            Self::TalkingHeadOrEssay => inspector::prod_hint_talking_head(locale),
            Self::FieldOrHandsOnTest => inspector::prod_hint_hands_on(locale),
            Self::ChapterStructured => inspector::prod_hint_chapters(locale),
            Self::ToolStackDisclosed => inspector::prod_hint_tools(locale),
        }
    }
}

/// Unified single-video extended forensics bundle cached in SQLite `video_forensics_ext`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoForensicsExt {
    pub video_id: String,
    #[serde(default)]
    pub chapters: Vec<VideoChapter>,
    #[serde(default)]
    pub comment_insights: CommentInsights,
    #[serde(default)]
    pub heatmap: Option<HeatmapCurve>,
    #[serde(default)]
    pub storyboard: Option<StoryboardSpec>,
    #[serde(default)]
    pub sponsor_segments: Vec<SponsorSegment>,
    #[serde(default)]
    pub pacing: Option<PacingTelemetry>,
    #[serde(default)]
    pub production_hints: Vec<ProductionHintKind>,
    pub fetched_at_unix: i64,
}

/// Result returned by lazy single-video forensics extraction, reporting graceful degradation status.
#[derive(Clone, Debug, PartialEq)]
pub struct ForensicsFetchReport {
    pub forensics: VideoForensicsExt,
    pub watch_page_fetched: bool,
    pub watch_page_error: Option<String>,
}

// ── Offline Neutral `PacingTelemetry` Reference Panel ──

const fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{3040}'..='\u{309F}'
            | '\u{30A0}'..='\u{30FF}'
            | '\u{AC00}'..='\u{D7AF}'
    )
}

fn count_cjk_and_latin_units(text: &str) -> (usize, usize) {
    let mut cjk = 0usize;
    let mut latin_words = 0usize;
    let mut in_latin_word = false;

    for ch in text.chars() {
        if is_cjk_char(ch) {
            cjk += 1;
            in_latin_word = false;
        } else if ch.is_alphanumeric() || ch == '\'' || ch == '-' {
            if !in_latin_word {
                latin_words += 1;
                in_latin_word = true;
            }
        } else {
            in_latin_word = false;
        }
    }
    (cjk, latin_words)
}

fn count_spoken_units(text: &str, unit: PaceUnit) -> usize {
    let (cjk, latin_words) = count_cjk_and_latin_units(text);
    match unit {
        PaceUnit::CjkCharsPerMin => cjk + latin_words,
        PaceUnit::WordsPerMin => {
            if latin_words > 0 {
                latin_words + cjk
            } else {
                text.split_whitespace()
                    .filter(|w| w.chars().any(char::is_alphanumeric))
                    .count()
            }
        }
    }
}

fn count_numeric_evidence_tokens(text: &str) -> usize {
    let mut count = 0usize;
    for raw in text.split_whitespace() {
        let token =
            raw.trim_matches(|c: char| !c.is_alphanumeric() && c != ':' && c != '$' && c != '%');
        if token.is_empty() || !token.bytes().any(|b| b.is_ascii_digit()) {
            continue;
        }
        // Exclude pure video timestamps like 02:15 from numeric evidence counts
        let ts_candidate = token.trim_matches(|c: char| !(c.is_ascii_digit() || c == ':'));
        if ts_candidate.contains(':') && parse_timestamp_token(ts_candidate).is_some() {
            continue;
        }
        count += 1;
    }
    count
}

/// Computes offline, strictly neutral `PacingTelemetry` reference stats from `TranscriptSegment`s.
/// Never produces a good/bad heuristic score; serves purely as objective reference + Click-to-Hook context.
pub fn compute_pacing_telemetry(segments: &[TranscriptSegment]) -> Option<PacingTelemetry> {
    if segments.is_empty() {
        return None;
    }

    let mut ordered: Vec<&TranscriptSegment> = segments.iter().collect();
    ordered.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));

    let mut total_cjk = 0usize;
    let mut total_latin = 0usize;
    for seg in &ordered {
        let (cjk, latin) = count_cjk_and_latin_units(&seg.text);
        total_cjk += cjk;
        total_latin += latin;
    }
    if total_cjk + total_latin == 0 {
        return None;
    }

    let unit = if total_cjk * 4 >= (total_cjk + total_latin) {
        PaceUnit::CjkCharsPerMin
    } else {
        PaceUnit::WordsPerMin
    };

    let mut hook_units = 0usize;
    let mut hook_start = f64::INFINITY;
    let mut hook_end = 0.0_f64;

    let mut body_units = 0usize;
    let mut body_start = f64::INFINITY;
    let mut body_end = 0.0_f64;

    let mut opening_15s_units = 0usize;
    let mut opening_15s_parts: Vec<&str> = Vec::new();
    let mut numeric_evidence_count = 0usize;

    for seg in &ordered {
        let units = count_spoken_units(&seg.text, unit);
        let seg_end = seg.start_sec + seg.duration_sec.max(1.0);
        numeric_evidence_count += count_numeric_evidence_tokens(&seg.text);

        if seg.start_sec < 15.0 {
            let dur = seg.duration_sec.max(1.0);
            let within_15s = (15.0 - seg.start_sec).clamp(0.0, dur);
            let ratio = (within_15s / dur).clamp(0.0, 1.0);
            opening_15s_units += ((units as f64) * ratio).round() as usize;
            let trimmed = seg.text.trim();
            if !trimmed.is_empty() {
                opening_15s_parts.push(trimmed);
            }
        }

        if seg.is_golden_hook {
            hook_units += units;
            hook_start = hook_start.min(seg.start_sec);
            hook_end = hook_end.max(seg_end.min(TranscriptSegment::GOLDEN_HOOK_WINDOW_SEC));
        } else {
            body_units += units;
            body_start = body_start.min(seg.start_sec);
            body_end = body_end.max(seg_end);
        }
    }

    let first_start = ordered[0].start_sec;
    let last_end = ordered
        .iter()
        .map(|s| s.start_sec + s.duration_sec.max(1.0))
        .fold(0.0_f64, f64::max);
    let spoken_duration_sec = (last_end - first_start).max(5.0);
    let total_units = hook_units + body_units;

    let hook_span = if hook_units > 0 && hook_end > hook_start {
        (hook_end - hook_start).max(5.0)
    } else {
        0.0
    };
    let body_span = if body_units > 0 && body_end > body_start {
        (body_end - body_start).max(5.0)
    } else {
        0.0
    };

    let hook_pace = if hook_span > 0.0 {
        ((hook_units as f64 / hook_span) * 60.0).round()
    } else {
        0.0
    };
    let body_pace = if body_span > 0.0 {
        ((body_units as f64 / body_span) * 60.0).round()
    } else {
        0.0
    };
    let overall_pace = ((total_units as f64 / spoken_duration_sec) * 60.0).round();
    let hook_to_body_pace_ratio = if hook_pace > 0.0 && body_pace > 0.0 {
        Some(round2(hook_pace / body_pace))
    } else {
        None
    };

    let mut pause_count = 0usize;
    let mut gap_sum = 0.0_f64;
    let mut gap_transitions = 0usize;
    for pair in ordered.windows(2) {
        let prev_end = pair[0].start_sec + pair[0].duration_sec;
        let gap = (pair[1].start_sec - prev_end).max(0.0);
        gap_sum += gap;
        gap_transitions += 1;
        if gap >= 1.5 {
            pause_count += 1;
        }
    }
    let avg_gap_sec = if gap_transitions > 0 {
        round2(gap_sum / gap_transitions as f64)
    } else {
        0.0
    };

    let numeric_density_per_min =
        ((numeric_evidence_count as f64 / (spoken_duration_sec / 60.0)) * 10.0).round() / 10.0;

    let opening_raw = opening_15s_parts.join(" ");
    let mut opening_chars = opening_raw.chars();
    let opening_taken: String = opening_chars.by_ref().take(200).collect();
    let opening_15s_excerpt = if opening_chars.next().is_some() {
        format!("{}...", opening_taken.trim_end())
    } else {
        opening_taken
    };

    Some(PacingTelemetry {
        unit,
        hook_pace,
        body_pace,
        overall_pace,
        hook_to_body_pace_ratio,
        opening_15s_units,
        opening_15s_excerpt,
        numeric_evidence_count,
        numeric_density_per_min,
        pause_count,
        avg_gap_sec,
        spoken_duration_sec: round2(spoken_duration_sec),
        segment_count: ordered.len(),
    })
}

// ── Lightweight Production Style Hints (Zero Black-Box Score) ──

const SCREEN_DEMO_CUES: &[&str] = &[
    "tutorial",
    "walkthrough",
    "workflow",
    "setup",
    "demo",
    "coding",
    "github",
    "terminal",
    "prompt",
    "figma",
    "notion",
    "cursor",
    "screen",
    "教程",
    "演示",
    "实操",
    "工作流",
    "代码",
];

const CASE_STUDY_CUES: &[&str] = &[
    "business model",
    "case study",
    "how ",
    "why ",
    "breakdown",
    "revenue",
    "mrr",
    "pricing",
    "strategy",
    "teardown",
    "complaint",
    "economics",
    "拆解",
    "商业模式",
    "复盘",
    "案例",
    "数据",
];

const HANDS_ON_CUES: &[&str] = &[
    "i tried",
    "i tested",
    "i built",
    "days of",
    "challenge",
    "experiment",
    "review",
    "vs ",
    "实测",
    "挑战",
    "测评",
    "亲测",
    "体验",
];

const TOOL_STACK_CUES: &[&str] = &[
    "gear",
    "tools used",
    "links:",
    "github.com/",
    "resources:",
    "software i use",
    "工具清单",
    "相关链接",
    "源码",
];

/// Derives up to 3 lightweight descriptive production-style hints from title, description,
/// chapters, and content archetype (strictly zero black-box 0..100 scoring).
pub fn extract_production_hints(
    video: &VideoOutlier,
    chapters: &[VideoChapter],
    transcript: &[TranscriptSegment],
) -> Vec<ProductionHintKind> {
    let mut scores: BTreeMap<u8, (ProductionHintKind, usize)> = BTreeMap::new();
    let haystack = format!(
        "{}\n{}",
        video.title.to_ascii_lowercase(),
        video.description.to_ascii_lowercase()
    );
    let hook_sample = transcript
        .iter()
        .filter(|s| s.is_golden_hook)
        .map(|s| s.text.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    let count_hits = |cues: &[&str]| -> usize {
        cues.iter()
            .filter(|&&c| haystack.contains(c) || hook_sample.contains(c))
            .count()
    };

    let demo_hits = count_hits(SCREEN_DEMO_CUES);
    if demo_hits > 0 {
        scores.insert(0, (ProductionHintKind::ScreenCaptureOrDemo, demo_hits + 1));
    }

    let case_hits =
        count_hits(CASE_STUDY_CUES) + usize::from(video.content_style == ContentStyle::Teardown);
    if case_hits >= 2 {
        scores.insert(1, (ProductionHintKind::CaseStudyOrDataDeck, case_hits));
    }

    let hands_on_hits =
        count_hits(HANDS_ON_CUES) + usize::from(video.content_style == ContentStyle::Vlog);
    if hands_on_hits >= 2 {
        scores.insert(2, (ProductionHintKind::FieldOrHandsOnTest, hands_on_hits));
    }

    if scores.is_empty() {
        scores.insert(3, (ProductionHintKind::TalkingHeadOrEssay, 1));
    }

    let mut ranked: Vec<(ProductionHintKind, usize)> = scores.into_values().collect();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.1));

    let mut hints: Vec<ProductionHintKind> = ranked.into_iter().take(2).map(|(k, _)| k).collect();
    if chapters.len() >= 3 && hints.len() < 3 {
        hints.push(ProductionHintKind::ChapterStructured);
    }
    if count_hits(TOOL_STACK_CUES) > 0 && hints.len() < 3 {
        hints.push(ProductionHintKind::ToolStackDisclosed);
    }
    hints
}

// ── Combined Offline + On-Demand Single-Video Forensics Builder ──

/// Builds a complete local/offline `VideoForensicsExt` (zero network requests) from already-loaded
/// metadata, comments, and transcript, optionally merging previously fetched watch-page signals.
pub fn build_video_forensics_ext(
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
    watch_signals: Option<WatchPageSignals>,
    sponsor_segments: Vec<SponsorSegment>,
    fetched_at_unix: i64,
) -> VideoForensicsExt {
    let mut chapters = parse_description_chapters(&video.description, Some(video.duration_sec));
    let mut heatmap = None;
    let mut storyboard = None;

    if let Some(signals) = watch_signals {
        if chapters.is_empty() && !signals.player_chapters.is_empty() {
            chapters = signals.player_chapters;
        }
        heatmap = signals.heatmap;
        storyboard = signals.storyboard;
    }

    let comment_insights = extract_comment_insights(comments, Some(video.duration_sec));
    if let Some(ref mut curve) = heatmap {
        bind_retention_peaks(curve, transcript, &chapters, &comment_insights);
    }

    let pacing = compute_pacing_telemetry(transcript);
    let production_hints = extract_production_hints(video, &chapters, transcript);

    VideoForensicsExt {
        video_id: video.video_id.clone(),
        chapters,
        comment_insights,
        heatmap,
        storyboard,
        sponsor_segments,
        pacing,
        production_hints,
        fetched_at_unix,
    }
}

/// Fetches a single YouTube watch page HTML document via the active 3-tier proxy agent.
pub fn fetch_watch_page_html_from_base(
    agent: &Agent,
    watch_base_url: &str,
    video_id: &str,
) -> CoreResult<String> {
    let trimmed_id = video_id.trim();
    if !crate::transcript::is_valid_youtube_video_id(trimmed_id) {
        return Err(CoreError::InvalidInput(
            "invalid YouTube video_id format".to_owned(),
        ));
    }
    let clean_base = watch_base_url.trim_end_matches('/');
    let watch_url = format!("{clean_base}/watch?v={trimmed_id}&hl=en");
    let resp = agent
        .get(&watch_url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .call()
        .map_err(|e| CoreError::Http {
            endpoint: "watch_html".to_owned(),
            message: e.to_string(),
        })?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(CoreError::Http {
            endpoint: "watch_html".to_owned(),
            message: format!("HTTP {status}"),
        });
    }
    resp.into_body()
        .read_to_string()
        .map_err(|e| CoreError::Http {
            endpoint: "watch_html".to_owned(),
            message: e.to_string(),
        })
}

/// Lazily fetches single-video public web signals (`Most Replayed` heatmap, Storyboard spec,
/// optional `SponsorBlock`) with configurable base URLs for deterministic offline testing.
///
/// Strictly degrades gracefully: if YouTube returns no heatmap, HTTP 429, or SponsorBlock returns 404,
/// local chapters, comment insights, pacing telemetry, and production hints are still returned intact.
pub fn fetch_video_forensics_ext_with_endpoints(
    agent: &Agent,
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
    watch_base_url: &str,
    sponsorblock_base_url: &str,
) -> ForensicsFetchReport {
    let has_desc_chapters =
        !crate::forensics::parse_description_chapters(&video.description, Some(video.duration_sec))
            .is_empty();
    let ((watch_signals, watch_page_fetched, watch_page_error), sponsor_segments) =
        std::thread::scope(|scope| {
            let vid = video.video_id.as_str();
            let dur_opt = Some(video.duration_sec);
            let need_chapters = !has_desc_chapters;
            let sb_handle = scope
                .spawn(move || fetch_sponsor_segments_from_base(agent, sponsorblock_base_url, vid));
            let watch_outcome = match fetch_watch_page_html_from_base(agent, watch_base_url, vid) {
                Ok(html) => (
                    Some(storyboard::extract_watch_page_signals_with_options(
                        &html,
                        dur_opt,
                        need_chapters,
                    )),
                    true,
                    None,
                ),
                Err(err) => (None, false, Some(err.to_string())),
            };
            let sb_segments = sb_handle.join().unwrap_or_default();
            (watch_outcome, sb_segments)
        });
    let now_unix = Utc::now().timestamp();

    let forensics = build_video_forensics_ext(
        video,
        comments,
        transcript,
        watch_signals,
        sponsor_segments,
        now_unix,
    );

    ForensicsFetchReport {
        forensics,
        watch_page_fetched,
        watch_page_error,
    }
}

/// Production single-video lazy forensics fetcher targeting `youtube.com` + `sponsor.ajay.app`.
pub fn fetch_video_forensics_ext(
    agent: &Agent,
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
) -> ForensicsFetchReport {
    fetch_video_forensics_ext_with_endpoints(
        agent,
        video,
        comments,
        transcript,
        YOUTUBE_WATCH_BASE,
        SPONSORBLOCK_API_BASE,
    )
}
