use crate::forensics::{CommentInsights, VideoChapter, find_transcript_excerpt_at};
use crate::models::TranscriptSegment;
use crate::scoring::{format_duration, round2};
use serde::{Deserialize, Deserializer, Serialize};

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

// ── Balanced JSON & Flexible Numeric Deserialization Helpers ──

pub(super) fn extract_balanced_json_object(slice: &str) -> Option<&str> {
    let body = slice.trim_start();
    if !body.starts_with('{') {
        return None;
    }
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
    struct FlexibleF64Visitor;

    impl<'de> serde::de::Visitor<'de> for FlexibleF64Visitor {
        type Value = Option<f64>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a JSON number, numeric string, or null")
        }

        fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E> {
            Ok(v.is_finite().then_some(v))
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
            Ok(Some(v as f64))
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
            Ok(Some(v as f64))
        }

        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
            Ok(v.trim().parse::<f64>().ok().filter(|n| n.is_finite()))
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D2>(self, deserializer: D2) -> Result<Self::Value, D2::Error>
        where
            D2: Deserializer<'de>,
        {
            deserializer.deserialize_any(Self)
        }

        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            while (seq.next_element::<serde::de::IgnoredAny>()?).is_some() {}
            Ok(None)
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::MapAccess<'de>,
        {
            while (map.next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?).is_some() {}
            Ok(None)
        }
    }

    deserializer.deserialize_any(FlexibleF64Visitor)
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

fn build_chapters_from_markers(
    markers: Vec<RawMacroMarker>,
    video_duration_sec: Option<u32>,
) -> Option<Vec<VideoChapter>> {
    let mut raw_chapters: Vec<(u32, String)> = markers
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
        return None;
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
    Some(out)
}

/// Scans `macroMarkersListEntity` blocks once across YouTube watch HTML to extract both
/// `Most Replayed` heatmap buckets and (when `need_chapters == true`) fallback player chapters,
/// avoiding redundant 2 MB HTML scans and duplicate `RawMacroMarkersEntity` JSON deserialization.
pub(super) fn extract_macro_markers_signals(
    html: &str,
    video_duration_sec: Option<u32>,
    need_chapters: bool,
) -> (Option<HeatmapCurve>, Vec<VideoChapter>) {
    const MARKER: &str = "\"macroMarkersListEntity\"";
    let mut cursor = html;
    let mut heatmap: Option<HeatmapCurve> = None;
    let mut chapters: Option<Vec<VideoChapter>> = if need_chapters {
        None
    } else {
        Some(Vec::new())
    };

    while let Some(pos) = cursor.find(MARKER) {
        if heatmap.is_some() && chapters.is_some() {
            break;
        }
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

        let is_chapters_type = list
            .marker_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("MARKER_TYPE_CHAPTERS"));
        if is_chapters_type {
            if chapters.is_none()
                && let Some(parsed_ch) =
                    build_chapters_from_markers(list.markers, video_duration_sec)
            {
                chapters = Some(parsed_ch);
            }
            continue;
        }

        if heatmap.is_none() {
            let is_heatmap_type = list
                .marker_type
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("MARKER_TYPE_HEATMAP"));
            let has_intensities = list
                .markers
                .iter()
                .any(|m| m.intensity_score_normalized.is_some());

            if is_heatmap_type || has_intensities {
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
                    heatmap = Some(curve);
                }
            }
        }
    }

    if heatmap.is_none() {
        heatmap = extract_legacy_heat_markers(html);
    }

    (heatmap, chapters.unwrap_or_default())
}

fn extract_macro_markers_heatmap(html: &str) -> Option<HeatmapCurve> {
    extract_macro_markers_signals(html, None, false).0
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
        if list
            .marker_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("MARKER_TYPE_CHAPTERS"))
            && let Some(out) = build_chapters_from_markers(list.markers, video_duration_sec)
        {
            return out;
        }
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
