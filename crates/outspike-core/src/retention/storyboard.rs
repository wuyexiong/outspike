use super::heatmap::{HeatmapCurve, extract_balanced_json_object};
use crate::forensics::VideoChapter;
use crate::i18n::{Locale, tr::inspector};
use crate::scoring::{format_duration, round2};
use serde::{Deserialize, Serialize};
use ureq::Agent;

pub const SPONSORBLOCK_API_BASE: &str = "https://sponsor.ajay.app/api";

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
            "sponsor" => inspector::sb_cat_sponsor(locale),
            "selfpromo" => inspector::sb_cat_selfpromo(locale),
            "interaction" => inspector::sb_cat_interaction(locale),
            "intro" => inspector::sb_cat_intro(locale),
            "outro" => inspector::sb_cat_outro(locale),
            _ => inspector::sb_cat_segment(locale),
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

/// Parsed watch-page public signals extracted from a single YouTube watch HTML document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WatchPageSignals {
    pub heatmap: Option<HeatmapCurve>,
    pub storyboard: Option<StoryboardSpec>,
    pub player_chapters: Vec<VideoChapter>,
}

// ── Storyboard Spec Parser (`playerStoryboardSpecRenderer`) ──

#[derive(Debug, Deserialize)]
struct RawStoryboardSpecRenderer {
    spec: Option<String>,
}

/// Parses YouTube's `playerStoryboardSpecRenderer.spec` string (`base_url|level0|level1|...`),
/// strictly rejecting `@` userinfo authority confusion and non-YouTube/ytimg CDN hosts.
pub fn parse_storyboard_spec_string(spec: &str) -> Option<StoryboardSpec> {
    let mut parts = spec.split('|');
    let base_url = parts.next()?.trim();
    let (_, host) = crate::transcript::extract_strict_http_authority_and_host(base_url).ok()?;
    if !crate::transcript::is_trusted_youtube_media_host(&host) {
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

/// Extracts public watch-page signals in a single pass over `macroMarkersListEntity`,
/// optionally skipping player chapter parsing when official description chapters already exist.
pub fn extract_watch_page_signals_with_options(
    html: &str,
    video_duration_sec: Option<u32>,
    need_chapters: bool,
) -> WatchPageSignals {
    let (heatmap, player_chapters) =
        super::heatmap::extract_macro_markers_signals(html, video_duration_sec, need_chapters);
    WatchPageSignals {
        heatmap,
        storyboard: extract_storyboard_from_watch_html(html),
        player_chapters,
    }
}

/// Extracts all public watch-page signals (`Most Replayed` heatmap, Storyboard spec, player chapters)
/// in a single zero-network pass over already-fetched YouTube watch HTML.
pub fn extract_watch_page_signals_from_html(
    html: &str,
    video_duration_sec: Option<u32>,
) -> WatchPageSignals {
    extract_watch_page_signals_with_options(html, video_duration_sec, true)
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

    let duration_sec = if video_duration_sec > 0 {
        f64::from(video_duration_sec)
    } else {
        segments
            .iter()
            .find_map(|s| s.video_duration_sec)
            .unwrap_or(0.0)
    };
    let clamp_interval = |(s, e): (f64, f64)| -> Option<(f64, f64)> {
        let cs = s.max(0.0);
        let ce = if duration_sec > 0.0 {
            e.min(duration_sec)
        } else {
            e
        };
        (ce > cs).then_some((cs, ce))
    };

    let sponsor_intervals: Vec<(f64, f64)> = segments
        .iter()
        .filter(|s| s.is_paid_promo())
        .filter_map(|s| clamp_interval((s.start_sec, s.end_sec)))
        .collect();
    let all_intervals: Vec<(f64, f64)> = segments
        .iter()
        .filter_map(|s| clamp_interval((s.start_sec, s.end_sec)))
        .collect();

    let total_sponsor_sec = merged_interval_seconds(&sponsor_intervals);
    let total_skippable_sec = merged_interval_seconds(&all_intervals);
    let first_sponsor_start_sec = sponsor_intervals
        .iter()
        .map(|(s, _)| *s)
        .min_by(f64::total_cmp);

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
    if !crate::transcript::is_valid_youtube_video_id(trimmed_id) {
        return Vec::new();
    }
    let clean_base = base_url.trim_end_matches('/');
    let url = format!(
        "{clean_base}/skipSegments?videoID={trimmed_id}&categories=%5B%22sponsor%22%2C%22selfpromo%22%2C%22interaction%22%2C%22intro%22%2C%22outro%22%5D"
    );
    let req = agent
        .get(&url)
        .header("Accept", "application/json")
        .config()
        .timeout_connect(Some(std::time::Duration::from_secs(3)))
        .timeout_global(Some(std::time::Duration::from_secs(4)))
        .build();
    match req.call() {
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
