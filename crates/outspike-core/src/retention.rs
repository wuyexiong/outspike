//! On-demand single-video retention & lightweight reference signal engine (Step 2.2):
//! - Dual-path `Most Replayed` heatmap extractor (`macroMarkersListEntity` + legacy `heatMarkerRenderer`)
//! - Top 3 separated retention peak window detector cross-bound to transcript, chapters & comment anchors
//! - `playerStoryboardSpecRenderer` metadata parser & frame coordinate resolver (feeds Stage 3.2)
//! - Optional `SponsorBlock` community segment fetcher (silently skipped when absent)
//! - Offline `PacingTelemetry` neutral speaking-pace / proof-density / opening-15s reference panel
//! - Lightweight descriptive `ProductionHintKind` tags (strictly zero black-box 0..100 scoring)

use crate::{
    CoreError, CoreResult,
    forensics::{
        CommentInsights, VideoChapter, extract_comment_insights, find_transcript_excerpt_at,
        parse_description_chapters, parse_timestamp_token,
    },
    i18n::Locale,
    models::{ContentStyle, HotComment, TranscriptSegment, VideoOutlier},
    scoring::{format_duration, round2},
};
use chrono::Utc;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use ureq::Agent;

pub const YOUTUBE_WATCH_BASE: &str = "https://www.youtube.com";
pub const SPONSORBLOCK_API_BASE: &str = "https://sponsor.ajay.app/api";

/// Indicates which YouTube watch-page JSON structure yielded the `Most Replayed` curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeatmapSource {
    /// Modern `ytInitialData` -> `frameworkUpdates` -> `macroMarkersListEntity` (`MARKER_TYPE_HEATMAP`).
    MacroMarkersListEntity,
    /// Legacy `ytInitialData` `heatMarkerRenderer` entries.
    HeatMarkerRenderer,
}

impl HeatmapSource {
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::MacroMarkersListEntity => "macro_markers_list_entity",
            Self::HeatMarkerRenderer => "heat_marker_renderer",
        }
    }
}

/// Single normalized bucket on YouTube's `Most Replayed` heatmap curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeatmapBucket {
    pub start_sec: f64,
    pub duration_sec: f64,
    /// Normalized replay intensity in `0.0..=1.0`.
    pub intensity: f64,
}

/// Top retention replay peak window cross-bound to spoken lines, chapter context, and comment timestamps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetentionPeakWindow {
    pub rank: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub peak_sec: f64,
    pub peak_intensity: f64,
    #[serde(default)]
    pub chapter_title: Option<String>,
    #[serde(default)]
    pub transcript_excerpt: Option<String>,
    #[serde(default)]
    pub comment_anchor_sec: Option<u32>,
    #[serde(default)]
    pub comment_anchor_mentions: usize,
    #[serde(default)]
    pub comment_anchor_likes: u64,
}

impl RetentionPeakWindow {
    pub fn start_timestamp_label(&self) -> String {
        format_duration(self.start_sec.max(0.0).floor() as u32)
    }

    pub fn end_timestamp_label(&self) -> String {
        format_duration(self.end_sec.max(0.0).ceil() as u32)
    }

    pub fn peak_timestamp_label(&self) -> String {
        format_duration(self.peak_sec.max(0.0).floor() as u32)
    }

    pub fn time_range_label(&self) -> String {
        format!(
            "{} - {}",
            self.start_timestamp_label(),
            self.end_timestamp_label()
        )
    }

    pub fn intensity_pct(&self) -> u32 {
        (self.peak_intensity.clamp(0.0, 1.0) * 100.0).round() as u32
    }
}

/// Normalized 100-bucket `Most Replayed` curve and extracted Top 3 peak windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeatmapCurve {
    pub source: HeatmapSource,
    pub buckets: Vec<HeatmapBucket>,
    #[serde(default)]
    pub peak_windows: Vec<RetentionPeakWindow>,
}

/// One resolution tier inside YouTube's `playerStoryboardSpecRenderer.spec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryboardLevel {
    pub level_index: usize,
    pub frame_width: u32,
    pub frame_height: u32,
    pub frame_count: u32,
    pub cols: u32,
    pub rows: u32,
    pub interval_ms: u32,
    pub name_template: String,
    pub sigh: String,
}

/// Parsed storyboard sprite-sheet template and resolution tiers for Stage 3 hover previews.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryboardSpec {
    pub base_url: String,
    pub levels: Vec<StoryboardLevel>,
}

/// Exact sprite-sheet URL and pixel crop coordinates for a single storyboard frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryboardFrameRef {
    pub sheet_url: String,
    pub sheet_index: u32,
    pub frame_index: u32,
    pub col: u32,
    pub row: u32,
    pub x_px: u32,
    pub y_px: u32,
    pub frame_width: u32,
    pub frame_height: u32,
}

impl StoryboardSpec {
    /// Picks the highest-resolution usable storyboard level (preferring `>= 120px` wide frames).
    pub fn best_level(&self) -> Option<&StoryboardLevel> {
        self.levels
            .iter()
            .filter(|l| l.frame_width > 0 && l.frame_height > 0 && l.cols > 0 && l.rows > 0)
            .max_by_key(|l| {
                (
                    u32::from(l.frame_width >= 120),
                    l.frame_width.saturating_mul(l.frame_height),
                    l.frame_count,
                )
            })
    }

    /// Resolves the sprite sheet URL and exact `(x_px, y_px)` tile offset for `target_sec`.
    pub fn resolve_frame_at(
        &self,
        target_sec: f64,
        video_duration_sec: u32,
    ) -> Option<StoryboardFrameRef> {
        let level = self.best_level()?;
        if level.frame_count == 0 {
            return None;
        }
        let interval_ms = if level.interval_ms > 0 {
            f64::from(level.interval_ms)
        } else {
            let dur_ms = f64::from(video_duration_sec.max(1)) * 1_000.0;
            (dur_ms / f64::from(level.frame_count)).max(100.0)
        };
        let raw_idx = ((target_sec.max(0.0) * 1_000.0) / interval_ms).floor() as u32;
        let frame_index = raw_idx.min(level.frame_count.saturating_sub(1));
        let frames_per_sheet = level.cols.saturating_mul(level.rows).max(1);
        let sheet_index = frame_index / frames_per_sheet;
        let in_sheet = frame_index % frames_per_sheet;
        let row = in_sheet / level.cols;
        let col = in_sheet % level.cols;

        let sheet_name = level.name_template.replace("$M", &sheet_index.to_string());
        let mut sheet_url = self
            .base_url
            .replace("$L", &level.level_index.to_string())
            .replace("$N", &sheet_name);
        if !level.sigh.is_empty() && !sheet_url.contains("sigh=") {
            let sep = if sheet_url.contains('?') { '&' } else { '?' };
            sheet_url.push(sep);
            sheet_url.push_str("sigh=");
            sheet_url.push_str(&level.sigh);
        }

        Some(StoryboardFrameRef {
            sheet_url,
            sheet_index,
            frame_index,
            col,
            row,
            x_px: col.saturating_mul(level.frame_width),
            y_px: row.saturating_mul(level.frame_height),
            frame_width: level.frame_width,
            frame_height: level.frame_height,
        })
    }
}

/// Single community-submitted `SponsorBlock` timeline segment (optional auxiliary signal).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SponsorSegment {
    pub uuid: String,
    pub category: String,
    pub start_sec: f64,
    pub end_sec: f64,
    #[serde(default)]
    pub votes: i32,
    #[serde(default)]
    pub video_duration_sec: Option<f64>,
}

impl SponsorSegment {
    pub fn duration_sec(&self) -> f64 {
        (self.end_sec - self.start_sec).max(0.0)
    }

    pub fn is_paid_promo(&self) -> bool {
        matches!(self.category.as_str(), "sponsor" | "selfpromo")
    }

    pub fn category_label(&self, locale: Locale) -> &'static str {
        match self.category.as_str() {
            "sponsor" => locale.pick("Sponsor", "商单植入"),
            "selfpromo" => locale.pick("Self-Promo", "自推引流"),
            "interaction" => locale.pick("Interaction CTA", "互动三连"),
            "intro" => locale.pick("Intro Filler", "片头过场"),
            "outro" => locale.pick("Outro", "片尾收束"),
            _ => locale.pick("Segment", "跳过段"),
        }
    }
}

/// Aggregated non-intrusive `SponsorBlock` summary computed only when segments exist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SponsorSummary {
    pub segment_count: usize,
    pub sponsor_segment_count: usize,
    pub first_sponsor_start_sec: Option<f64>,
    pub total_sponsor_sec: f64,
    pub total_skippable_sec: f64,
    pub effective_content_ratio_pct: Option<f64>,
}

impl SponsorSummary {
    pub fn first_sponsor_timestamp_label(&self) -> Option<String> {
        self.first_sponsor_start_sec
            .map(|sec| format_duration(sec.max(0.0).floor() as u32))
    }
}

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
            Self::CjkCharsPerMin => locale.pick("CJK/min", "字/分"),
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
            Self::ScreenCaptureOrDemo => locale.pick("Screen Demo / Workflow", "录屏演示 / 实操流"),
            Self::CaseStudyOrDataDeck => {
                locale.pick("Case Study / Data Deck", "商业拆解 / 数据图解")
            }
            Self::TalkingHeadOrEssay => locale.pick("Narrative / Essay", "口播叙事 / 深度评述"),
            Self::FieldOrHandsOnTest => locale.pick("Hands-On / Field Test", "实测验证 / 现场挑战"),
            Self::ChapterStructured => locale.pick("Chapter-Structured", "官方章节分段"),
            Self::ToolStackDisclosed => locale.pick("Tools / Links Listed", "附带工具/参考清单"),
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

/// Parsed watch-page public signals extracted from a single YouTube watch HTML document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WatchPageSignals {
    pub heatmap: Option<HeatmapCurve>,
    pub storyboard: Option<StoryboardSpec>,
    pub player_chapters: Vec<VideoChapter>,
}

/// Result returned by lazy single-video forensics extraction, reporting graceful degradation status.
#[derive(Clone, Debug, PartialEq)]
pub struct ForensicsFetchReport {
    pub forensics: VideoForensicsExt,
    pub watch_page_fetched: bool,
    pub watch_page_error: Option<String>,
}

// ── Balanced JSON & Flexible Numeric Deserialization Helpers ──

fn extract_balanced_json_object(slice: &str) -> Option<&str> {
    let open_rel = slice.find('{')?;
    let body = &slice[open_rel..];
    let mut depth: usize = 0;
    let mut in_string = false;
    let mut escaped = false;

    for (idx, ch) in body.char_indices() {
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
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&body[..idx + ch.len_utf8()]);
                }
            }
            _ => {}
        }
    }
    None
}

fn deserialize_flexible_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let val: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    let parsed = match val {
        Some(serde_json::Value::Number(num)) => num.as_f64(),
        Some(serde_json::Value::String(text)) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    Ok(parsed.filter(|v| v.is_finite()))
}

// ── Dual-Path `Most Replayed` Heatmap Extraction ──

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMacroMarkersEntity {
    markers_list: Option<RawMarkersList>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMarkersList {
    marker_type: Option<String>,
    #[serde(default)]
    markers: Vec<RawMacroMarker>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMacroMarker {
    #[serde(default, deserialize_with = "deserialize_flexible_f64")]
    start_millis: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_flexible_f64")]
    duration_millis: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_flexible_f64")]
    intensity_score_normalized: Option<f64>,
    #[serde(default)]
    title: Option<RawYoutubeText>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawYoutubeText {
    simple_text: Option<String>,
    #[serde(default)]
    runs: Vec<RawYoutubeRun>,
}

#[derive(Debug, Deserialize)]
struct RawYoutubeRun {
    text: Option<String>,
}

impl RawYoutubeText {
    fn plain_text(&self) -> Option<String> {
        if let Some(ref simple) = self.simple_text {
            let clean = simple.trim();
            if !clean.is_empty() {
                return Some(clean.to_owned());
            }
        }
        let joined: String = self.runs.iter().filter_map(|r| r.text.as_deref()).collect();
        let clean = joined.trim();
        if clean.is_empty() {
            None
        } else {
            Some(clean.to_owned())
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHeatMarkerRenderer {
    #[serde(default, deserialize_with = "deserialize_flexible_f64")]
    time_range_start_millis: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_flexible_f64")]
    marker_duration_millis: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_flexible_f64")]
    heat_marker_intensity_score_normalized: Option<f64>,
}

fn normalize_heatmap_buckets(
    mut raw: Vec<HeatmapBucket>,
    source: HeatmapSource,
) -> Option<HeatmapCurve> {
    raw.retain(|b| {
        b.start_sec.is_finite()
            && b.duration_sec.is_finite()
            && b.intensity.is_finite()
            && b.start_sec >= 0.0
            && b.duration_sec > 0.0
    });
    if raw.len() < 5 {
        return None;
    }

    raw.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));

    // Deduplicate identical start timestamps (keep max intensity)
    let mut deduped: Vec<HeatmapBucket> = Vec::with_capacity(raw.len());
    for bucket in raw {
        if let Some(last) = deduped.last_mut()
            && (last.start_sec - bucket.start_sec).abs() < 0.05
        {
            if bucket.intensity > last.intensity {
                last.intensity = bucket.intensity;
            }
            if bucket.duration_sec > last.duration_sec {
                last.duration_sec = bucket.duration_sec;
            }
            continue;
        }
        deduped.push(bucket);
    }

    if deduped.len() < 5 {
        return None;
    }

    // Downsample to 100 buckets if an upstream payload exceeds 100 entries
    let mut buckets = if deduped.len() > 100 {
        let mut resampled = Vec::with_capacity(100);
        let total = deduped.len();
        for idx in 0..100 {
            let lo = (idx * total) / 100;
            let hi = (((idx + 1) * total) / 100).max(lo + 1).min(total);
            let slice = &deduped[lo..hi];
            let start_sec = slice[0].start_sec;
            let end_sec = slice[slice.len() - 1].start_sec + slice[slice.len() - 1].duration_sec;
            let max_i = slice.iter().map(|b| b.intensity).fold(0.0_f64, f64::max);
            resampled.push(HeatmapBucket {
                start_sec,
                duration_sec: (end_sec - start_sec).max(0.5),
                intensity: max_i,
            });
        }
        resampled
    } else {
        deduped
    };

    let max_intensity = buckets.iter().map(|b| b.intensity).fold(0.0_f64, f64::max);
    if max_intensity <= 0.05 {
        return None;
    }

    let scale = if max_intensity > 1.0 {
        max_intensity
    } else {
        1.0
    };
    for bucket in &mut buckets {
        let norm = (bucket.intensity / scale).clamp(0.0, 1.0);
        bucket.intensity = (norm * 10_000.0).round() / 10_000.0;
        bucket.start_sec = round2(bucket.start_sec);
        bucket.duration_sec = round2(bucket.duration_sec);
    }

    let peak_windows = detect_retention_peaks(&buckets);
    Some(HeatmapCurve {
        source,
        buckets,
        peak_windows,
    })
}

fn extract_macro_markers_heatmap(html: &str) -> Option<HeatmapCurve> {
    const MARKER: &str = "\"macroMarkersListEntity\"";
    let mut cursor = html;

    while let Some(pos) = cursor.find(MARKER) {
        let after = &cursor[pos + MARKER.len()..];
        cursor = after;

        let trimmed = after.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let Some(obj_json) = extract_balanced_json_object(after_colon) else {
            continue;
        };

        let Ok(entity) = serde_json::from_str::<RawMacroMarkersEntity>(obj_json) else {
            continue;
        };
        let Some(list) = entity.markers_list else {
            continue;
        };
        let is_heatmap_type = list
            .marker_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("MARKER_TYPE_HEATMAP"));
        let has_intensities = list
            .markers
            .iter()
            .any(|m| m.intensity_score_normalized.is_some());

        if !is_heatmap_type && !has_intensities {
            continue;
        }

        let buckets: Vec<HeatmapBucket> = list
            .markers
            .into_iter()
            .filter_map(|m| {
                let start_ms = m.start_millis?;
                let dur_ms = m.duration_millis?;
                let intensity = m.intensity_score_normalized?;
                Some(HeatmapBucket {
                    start_sec: start_ms / 1_000.0,
                    duration_sec: dur_ms / 1_000.0,
                    intensity,
                })
            })
            .collect();

        if let Some(curve) =
            normalize_heatmap_buckets(buckets, HeatmapSource::MacroMarkersListEntity)
        {
            return Some(curve);
        }
    }
    None
}

fn extract_legacy_heat_markers(html: &str) -> Option<HeatmapCurve> {
    const MARKER: &str = "\"heatMarkerRenderer\"";
    let mut cursor = html;
    let mut buckets = Vec::new();

    while let Some(pos) = cursor.find(MARKER) {
        let after = &cursor[pos + MARKER.len()..];
        cursor = after;

        let trimmed = after.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let Some(obj_json) = extract_balanced_json_object(after_colon) else {
            continue;
        };

        if let Ok(raw) = serde_json::from_str::<RawHeatMarkerRenderer>(obj_json)
            && let (Some(start_ms), Some(dur_ms), Some(intensity)) = (
                raw.time_range_start_millis,
                raw.marker_duration_millis,
                raw.heat_marker_intensity_score_normalized,
            )
        {
            buckets.push(HeatmapBucket {
                start_sec: start_ms / 1_000.0,
                duration_sec: dur_ms / 1_000.0,
                intensity,
            });
        }
    }

    normalize_heatmap_buckets(buckets, HeatmapSource::HeatMarkerRenderer)
}

/// Dual-path `Most Replayed` extractor: prefers modern `macroMarkersListEntity`
/// (`MARKER_TYPE_HEATMAP`) and falls back to legacy `heatMarkerRenderer`.
pub fn extract_heatmap_from_watch_html(html: &str) -> Option<HeatmapCurve> {
    extract_macro_markers_heatmap(html).or_else(|| extract_legacy_heat_markers(html))
}

/// Extracts official player chapters from `macroMarkersListEntity` (`MARKER_TYPE_CHAPTERS`)
/// as a zero-extra-request fallback when a video description omits chapter timestamps.
pub fn extract_player_chapters_from_watch_html(
    html: &str,
    video_duration_sec: Option<u32>,
) -> Vec<VideoChapter> {
    const MARKER: &str = "\"macroMarkersListEntity\"";
    let mut cursor = html;

    while let Some(pos) = cursor.find(MARKER) {
        let after = &cursor[pos + MARKER.len()..];
        cursor = after;

        let trimmed = after.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let Some(obj_json) = extract_balanced_json_object(after_colon) else {
            continue;
        };
        let Ok(entity) = serde_json::from_str::<RawMacroMarkersEntity>(obj_json) else {
            continue;
        };
        let Some(list) = entity.markers_list else {
            continue;
        };
        if !list
            .marker_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("MARKER_TYPE_CHAPTERS"))
        {
            continue;
        }

        let mut raw_chapters: Vec<(u32, String)> = list
            .markers
            .into_iter()
            .filter_map(|m| {
                let start_sec = (m.start_millis? / 1_000.0).max(0.0).round() as u32;
                let title = m.title?.plain_text()?;
                Some((start_sec, title))
            })
            .collect();
        raw_chapters.sort_by_key(|(s, _)| *s);
        raw_chapters.dedup_by_key(|(s, _)| *s);

        if raw_chapters.len() < 2 {
            continue;
        }

        let len = raw_chapters.len();
        let mut out = Vec::with_capacity(len);
        for (idx, (start_sec, title)) in raw_chapters.iter().enumerate() {
            let end_sec = if idx + 1 < len {
                Some(raw_chapters[idx + 1].0)
            } else {
                video_duration_sec.filter(|&dur| dur > *start_sec)
            };
            out.push(VideoChapter {
                start_sec: *start_sec,
                end_sec,
                title: title.clone(),
            });
        }
        return out;
    }

    Vec::new()
}

/// Detects up to Top 3 temporally separated `Most Replayed` peak windows from normalized buckets.
pub fn detect_retention_peaks(buckets: &[HeatmapBucket]) -> Vec<RetentionPeakWindow> {
    let n = buckets.len();
    if n < 3 {
        return Vec::new();
    }

    let total_dur = buckets.last().map_or(0.0, |b| b.start_sec + b.duration_sec);
    let min_sep_sec = (total_dur * 0.08).clamp(15.0, 60.0);

    let mut interior_peaks: Vec<(usize, f64)> = Vec::new();
    let mut i = 1usize;
    while i + 1 < n {
        let val = buckets[i].intensity;
        if val >= 0.35 && val >= buckets[i - 1].intensity {
            let mut j = i;
            while j + 1 < n && (buckets[j + 1].intensity - val).abs() < 1e-6 {
                j += 1;
            }
            let right_lower = j + 1 >= n || val >= buckets[j + 1].intensity;
            let strictly_above_one_side =
                val > buckets[i - 1].intensity || (j + 1 < n && val > buckets[j + 1].intensity);
            if right_lower && strictly_above_one_side {
                let mid = usize::midpoint(i, j);
                interior_peaks.push((mid, val));
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }

    let mut candidates = interior_peaks;

    // Include bucket 0 if it is a genuine viral hook replay spike (>= 0.85) or no interior peak exists
    if buckets[0].intensity >= buckets[1].intensity
        && (buckets[0].intensity >= 0.85 || (candidates.is_empty() && buckets[0].intensity >= 0.35))
    {
        candidates.push((0, buckets[0].intensity));
    }

    // Include final bucket if it surges steeply at the very end
    if buckets[n - 1].intensity > buckets[n - 2].intensity && buckets[n - 1].intensity >= 0.55 {
        candidates.push((n - 1, buckets[n - 1].intensity));
    }

    // Fallback to global maximum if curve is smooth without sharp local maxima
    if candidates.is_empty()
        && let Some((max_idx, max_bucket)) = buckets
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.intensity.total_cmp(&b.intensity))
        && max_bucket.intensity >= 0.25
    {
        candidates.push((max_idx, max_bucket.intensity));
    }

    candidates.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then_with(|| buckets[a.0].start_sec.total_cmp(&buckets[b.0].start_sec))
    });

    let max_half_span = (n / 20).clamp(1, 5);
    let mut selected_centers: Vec<f64> = Vec::with_capacity(3);
    let mut windows: Vec<RetentionPeakWindow> = Vec::with_capacity(3);

    for (peak_idx, peak_intensity) in candidates {
        if windows.len() >= 3 {
            break;
        }
        let peak_sec = buckets[peak_idx].start_sec + (buckets[peak_idx].duration_sec * 0.5);
        if selected_centers
            .iter()
            .any(|&prev_sec| (prev_sec - peak_sec).abs() < min_sep_sec)
        {
            continue;
        }

        let floor_threshold = (peak_intensity * 0.55).max(0.35);
        let mut left = peak_idx;
        while left > 0
            && peak_idx - left < max_half_span
            && buckets[left - 1].intensity >= floor_threshold
        {
            left -= 1;
        }
        let mut right = peak_idx;
        while right + 1 < n
            && right - peak_idx < max_half_span
            && buckets[right + 1].intensity >= floor_threshold
        {
            right += 1;
        }

        let start_sec = round2(buckets[left].start_sec);
        let end_sec = round2(
            (buckets[right].start_sec + buckets[right].duration_sec)
                .max(buckets[right].start_sec + 1.0),
        );

        selected_centers.push(peak_sec);
        windows.push(RetentionPeakWindow {
            rank: windows.len() + 1,
            start_sec,
            end_sec,
            peak_sec: round2(peak_sec),
            peak_intensity,
            chapter_title: None,
            transcript_excerpt: None,
            comment_anchor_sec: None,
            comment_anchor_mentions: 0,
            comment_anchor_likes: 0,
        });
    }

    windows
}

fn find_transcript_excerpt_for_window(
    segments: &[TranscriptSegment],
    start_sec: f64,
    end_sec: f64,
    peak_sec: f64,
) -> Option<String> {
    if segments.is_empty() {
        return None;
    }
    let win_start = (start_sec - 2.0).max(0.0);
    let win_end = end_sec + 4.0;
    let mut matched: Vec<&str> = Vec::new();
    let mut total_chars = 0usize;

    for seg in segments {
        let seg_end = seg.start_sec + seg.duration_sec.max(2.0);
        if seg_end >= win_start && seg.start_sec <= win_end {
            let trimmed = seg.text.trim();
            if !trimmed.is_empty() {
                matched.push(trimmed);
                total_chars += trimmed.chars().count();
                if matched.len() >= 4 || total_chars >= 200 {
                    break;
                }
            }
        }
    }

    if matched.is_empty() {
        return find_transcript_excerpt_at(segments, peak_sec.max(0.0).round() as u32);
    }

    let joined = matched.join(" ");
    let mut chars = joined.chars();
    let taken: String = chars.by_ref().take(220).collect();
    if chars.next().is_some() {
        Some(format!("{}...", taken.trim_end()))
    } else {
        Some(taken)
    }
}

/// Cross-binds Top 3 retention peaks to spoken transcript excerpts, official chapter titles,
/// and nearby comment timestamp anchors (`+-15s`). Safe to re-run whenever new materials load.
pub fn bind_retention_peaks(
    curve: &mut HeatmapCurve,
    transcript: &[TranscriptSegment],
    chapters: &[VideoChapter],
    comment_insights: &CommentInsights,
) {
    if curve.peak_windows.is_empty() && !curve.buckets.is_empty() {
        curve.peak_windows = detect_retention_peaks(&curve.buckets);
    }

    for peak in &mut curve.peak_windows {
        if !chapters.is_empty() {
            let threshold = peak.peak_sec + 1.0;
            peak.chapter_title = chapters
                .iter()
                .rfind(|ch| f64::from(ch.start_sec) <= threshold)
                .map(|ch| ch.title.clone());
        }

        if !transcript.is_empty() {
            peak.transcript_excerpt = find_transcript_excerpt_for_window(
                transcript,
                peak.start_sec,
                peak.end_sec,
                peak.peak_sec,
            );
        }

        if !comment_insights.timestamp_anchors.is_empty() {
            let anchor_lo = (peak.start_sec - 15.0).max(0.0);
            let anchor_hi = peak.end_sec + 15.0;
            let best_anchor = comment_insights
                .timestamp_anchors
                .iter()
                .filter(|a| {
                    let sec = f64::from(a.anchor_sec);
                    sec >= anchor_lo && sec <= anchor_hi
                })
                .max_by(|a, b| {
                    a.total_likes
                        .cmp(&b.total_likes)
                        .then_with(|| a.mention_count.cmp(&b.mention_count))
                });
            if let Some(anchor) = best_anchor {
                peak.comment_anchor_sec = Some(anchor.anchor_sec);
                peak.comment_anchor_mentions = anchor.mention_count;
                peak.comment_anchor_likes = anchor.total_likes;
            }
        }
    }
}

// ── Storyboard Spec Parser (`playerStoryboardSpecRenderer`) ──

#[derive(Debug, Deserialize)]
struct RawStoryboardSpecRenderer {
    spec: Option<String>,
}

/// Parses YouTube's `playerStoryboardSpecRenderer.spec` string (`base_url|level0|level1|...`).
pub fn parse_storyboard_spec_string(spec: &str) -> Option<StoryboardSpec> {
    let mut parts = spec.split('|');
    let base_url = parts.next()?.trim();
    if base_url.is_empty() || !(base_url.starts_with("http://") || base_url.starts_with("https://"))
    {
        return None;
    }

    let mut levels = Vec::new();
    for (level_index, raw_level) in parts.enumerate() {
        let fields: Vec<&str> = raw_level.split('#').collect();
        if fields.len() < 8 {
            continue;
        }
        let Ok(frame_width) = fields[0].trim().parse::<u32>() else {
            continue;
        };
        let Ok(frame_height) = fields[1].trim().parse::<u32>() else {
            continue;
        };
        let Ok(frame_count) = fields[2].trim().parse::<u32>() else {
            continue;
        };
        let Ok(cols) = fields[3].trim().parse::<u32>() else {
            continue;
        };
        let Ok(rows) = fields[4].trim().parse::<u32>() else {
            continue;
        };
        let Ok(interval_ms) = fields[5].trim().parse::<u32>() else {
            continue;
        };
        let name_template = fields[6].trim().to_owned();
        let sigh = fields[7].trim().to_owned();

        if frame_width == 0 || frame_height == 0 || frame_count == 0 || cols == 0 || rows == 0 {
            continue;
        }

        levels.push(StoryboardLevel {
            level_index,
            frame_width,
            frame_height,
            frame_count,
            cols,
            rows,
            interval_ms,
            name_template,
            sigh,
        });
    }

    if levels.is_empty() {
        return None;
    }

    Some(StoryboardSpec {
        base_url: base_url.to_owned(),
        levels,
    })
}

/// Extracts `playerStoryboardSpecRenderer` metadata from YouTube watch-page HTML.
pub fn extract_storyboard_from_watch_html(html: &str) -> Option<StoryboardSpec> {
    const MARKER: &str = "\"playerStoryboardSpecRenderer\"";
    let mut cursor = html;

    while let Some(pos) = cursor.find(MARKER) {
        let after = &cursor[pos + MARKER.len()..];
        cursor = after;

        let trimmed = after.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let Some(obj_json) = extract_balanced_json_object(after_colon) else {
            continue;
        };
        let Ok(renderer) = serde_json::from_str::<RawStoryboardSpecRenderer>(obj_json) else {
            continue;
        };
        if let Some(spec_str) = renderer.spec
            && let Some(parsed) = parse_storyboard_spec_string(&spec_str)
        {
            return Some(parsed);
        }
    }
    None
}

/// Extracts all public watch-page signals (`Most Replayed` heatmap, Storyboard spec, player chapters)
/// in a single zero-network pass over already-fetched YouTube watch HTML.
pub fn extract_watch_page_signals_from_html(
    html: &str,
    video_duration_sec: Option<u32>,
) -> WatchPageSignals {
    WatchPageSignals {
        heatmap: extract_heatmap_from_watch_html(html),
        storyboard: extract_storyboard_from_watch_html(html),
        player_chapters: extract_player_chapters_from_watch_html(html, video_duration_sec),
    }
}

// ── Optional `SponsorBlock` Auxiliary Signal ──

#[derive(Debug, Deserialize)]
struct RawSponsorBlockEntry {
    #[serde(rename = "UUID", default)]
    uuid: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    segment: Vec<f64>,
    #[serde(default)]
    votes: i32,
    #[serde(rename = "videoDuration", default)]
    video_duration: Option<f64>,
}

/// Parses a `SponsorBlock` `/skipSegments` JSON array response cleanly.
pub fn parse_sponsorblock_json(raw_json: &str) -> Vec<SponsorSegment> {
    let Ok(entries) = serde_json::from_str::<Vec<RawSponsorBlockEntry>>(raw_json) else {
        return Vec::new();
    };
    let mut out: Vec<SponsorSegment> = entries
        .into_iter()
        .filter_map(|e| {
            if e.segment.len() < 2 {
                return None;
            }
            let start = e.segment[0];
            let end = e.segment[1];
            if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
                return None;
            }
            let cat = e.category.trim().to_ascii_lowercase();
            if cat.is_empty() {
                return None;
            }
            Some(SponsorSegment {
                uuid: e.uuid,
                category: cat,
                start_sec: round2(start),
                end_sec: round2(end),
                votes: e.votes,
                video_duration_sec: e.video_duration.filter(|v| v.is_finite() && *v > 0.0),
            })
        })
        .collect();
    out.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    out
}

fn merged_interval_seconds(intervals: &[(f64, f64)]) -> f64 {
    if intervals.is_empty() {
        return 0.0;
    }
    let mut sorted = intervals.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut total = 0.0;
    let mut cur_start = sorted[0].0;
    let mut cur_end = sorted[0].1;
    for &(s, e) in &sorted[1..] {
        if s <= cur_end {
            cur_end = cur_end.max(e);
        } else {
            total += (cur_end - cur_start).max(0.0);
            cur_start = s;
            cur_end = e;
        }
    }
    total += (cur_end - cur_start).max(0.0);
    round2(total)
}

/// Summarizes optional `SponsorBlock` markers into sponsor cut-in position and effective content ratio.
/// Returns `None` when no community markers exist (silent skip).
pub fn summarize_sponsor_segments(
    segments: &[SponsorSegment],
    video_duration_sec: u32,
) -> Option<SponsorSummary> {
    if segments.is_empty() {
        return None;
    }

    let sponsor_intervals: Vec<(f64, f64)> = segments
        .iter()
        .filter(|s| s.is_paid_promo())
        .map(|s| (s.start_sec, s.end_sec))
        .collect();
    let all_intervals: Vec<(f64, f64)> =
        segments.iter().map(|s| (s.start_sec, s.end_sec)).collect();

    let total_sponsor_sec = merged_interval_seconds(&sponsor_intervals);
    let total_skippable_sec = merged_interval_seconds(&all_intervals);
    let first_sponsor_start_sec = segments
        .iter()
        .filter(|s| s.is_paid_promo())
        .map(|s| s.start_sec)
        .min_by(f64::total_cmp)
        .or_else(|| segments.iter().map(|s| s.start_sec).min_by(f64::total_cmp));

    let duration_sec = if video_duration_sec > 0 {
        f64::from(video_duration_sec)
    } else {
        segments
            .iter()
            .find_map(|s| s.video_duration_sec)
            .unwrap_or(0.0)
    };
    let effective_content_ratio_pct = if duration_sec > 0.0 {
        let ratio = ((duration_sec - total_skippable_sec) / duration_sec).clamp(0.0, 1.0) * 100.0;
        Some((ratio * 10.0).round() / 10.0)
    } else {
        None
    };

    Some(SponsorSummary {
        segment_count: segments.len(),
        sponsor_segment_count: sponsor_intervals.len(),
        first_sponsor_start_sec,
        total_sponsor_sec,
        total_skippable_sec,
        effective_content_ratio_pct,
    })
}

/// Fetches optional `SponsorBlock` segments via the active proxy agent.
/// Never fails: returns empty `Vec` silently on HTTP 404, timeout, or network failure.
pub fn fetch_sponsor_segments_from_base(
    agent: &Agent,
    base_url: &str,
    video_id: &str,
) -> Vec<SponsorSegment> {
    let trimmed_id = video_id.trim();
    if trimmed_id.is_empty() {
        return Vec::new();
    }
    let clean_base = base_url.trim_end_matches('/');
    let url = format!(
        "{clean_base}/skipSegments?videoID={trimmed_id}&categories=%5B%22sponsor%22%2C%22selfpromo%22%2C%22interaction%22%2C%22intro%22%2C%22outro%22%5D"
    );
    match agent.get(&url).header("Accept", "application/json").call() {
        Ok(resp) if resp.status().as_u16() == 200 => resp
            .into_body()
            .read_to_string()
            .ok()
            .map_or_else(Vec::new, |body| parse_sponsorblock_json(&body)),
        Ok(resp) => {
            tracing::debug!(
                video_id = trimmed_id,
                status = resp.status().as_u16(),
                "SponsorBlock returned non-200; skipping silently"
            );
            Vec::new()
        }
        Err(err) => {
            tracing::debug!(
                video_id = trimmed_id,
                error = %err,
                "SponsorBlock unavailable; skipping silently"
            );
            Vec::new()
        }
    }
}

pub fn fetch_sponsor_segments(agent: &Agent, video_id: &str) -> Vec<SponsorSegment> {
    fetch_sponsor_segments_from_base(agent, SPONSORBLOCK_API_BASE, video_id)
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
            opening_15s_units += units;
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
    let spoken_duration_sec = (last_end - first_start).max(1.0);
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
    let clean_base = watch_base_url.trim_end_matches('/');
    let watch_url = format!("{clean_base}/watch?v={video_id}&hl=en");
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
    let (watch_signals, watch_page_fetched, watch_page_error) =
        match fetch_watch_page_html_from_base(agent, watch_base_url, &video.video_id) {
            Ok(html) => (
                Some(extract_watch_page_signals_from_html(
                    &html,
                    Some(video.duration_sec),
                )),
                true,
                None,
            ),
            Err(err) => (None, false, Some(err.to_string())),
        };

    let sponsor_segments =
        fetch_sponsor_segments_from_base(agent, sponsorblock_base_url, &video.video_id);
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
