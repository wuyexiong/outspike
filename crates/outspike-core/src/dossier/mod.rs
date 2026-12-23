//! Tool-agnostic, objective `SourceDossier` fact-pack builder & renderer (Stage 4 / Step 4.3).
//!
//! Strictly decoupled from any downstream storytelling methodology, AI agent framework, prompt
//! rubric, or video renderer: emits pure high-density facts in UTF-8 JSON and clean Markdown
//! for either a single video (`1`) or a cross-source cohort (`2..=5` videos):
//! - Objective packaging & performance metrics (views, VPH, daily velocity, channel median,
//!   outlier multiplier, subs, publish time & age, duration, like/comment counts)
//! - Deduplicated & cleaned product / tool / repo / reference links mined from descriptions
//! - Official YouTube chapter outline
//! - Complete verbatim chapter-segmented timeline transcript (zero truncation)
//! - `Most Replayed` Top 3 retention peak windows with verbatim spoken quotes
//! - Audience questions, follow-up requests, omission/debate signals & timestamp hotspots

mod links;
mod render;
mod synthesis;
#[cfg(test)]
mod tests;

use crate::{
    CoreError, CoreResult,
    briefing::CompareVideoInput,
    forensics::{
        AudienceDemandSignal, CommentInsights, CommentTimeAnchor, VideoChapter,
        extract_comment_insights, parse_description_chapters,
    },
    i18n::Locale,
    models::{
        ContentStyle, HotComment, PLATFORM_YOUTUBE, TeardownMaterials, TranscriptSegment,
        VideoOutlier, VideoStudyNote,
    },
    retention::{
        PacingTelemetry, SponsorSummary, VideoForensicsExt, bind_retention_peaks,
        compute_pacing_telemetry, summarize_sponsor_segments,
    },
    scoring::round2,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use synthesis::{
    build_cross_source_synthesis, convert_retention_peak, partition_transcript_by_chapters,
};

pub use links::{extract_description_references, extract_description_references_for_video};
pub use render::{render_source_dossier_markdown, serialize_source_dossier_json};

/// Schema identifier stamped onto serialized [`SourceDossier`] payloads.
pub const SOURCE_DOSSIER_SCHEMA_VERSION: &str = "outspike.source_dossier.v1";
/// Minimum videos required for a [`SourceDossier`] (single-video fact sheet).
pub const MIN_DOSSIER_VIDEOS: usize = 1;
/// Maximum videos allowed in a single cross-source [`SourceDossier`].
pub const MAX_DOSSIER_VIDEOS: usize = 5;

fn default_platform_youtube() -> String {
    PLATFORM_YOUTUBE.to_owned()
}

fn default_schema_version() -> String {
    SOURCE_DOSSIER_SCHEMA_VERSION.to_owned()
}

// ── Description Product / Tool / Reference Link Extractor ──

/// Objective category of an external link extracted from a video description.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceLinkKind {
    CodeRepo,
    AppStore,
    ProductOrTool,
    ShortLink,
    VideoOrSocial,
}

impl ReferenceLinkKind {
    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::CodeRepo => locale.pick("Code / Package", "代码仓库 / 包"),
            Self::AppStore => locale.pick("App / Extension Store", "应用商店 / 插件"),
            Self::ProductOrTool => locale.pick("Product / Tool / Reference", "产品 / 工具 / 参考"),
            Self::ShortLink => locale.pick("Short / Affiliate Link", "短链 / 跳转链接"),
            Self::VideoOrSocial => locale.pick("Video / Social", "视频 / 社交主页"),
        }
    }

    const fn sort_rank(self) -> u8 {
        match self {
            Self::CodeRepo => 0,
            Self::AppStore => 1,
            Self::ProductOrTool => 2,
            Self::ShortLink => 3,
            Self::VideoOrSocial => 4,
        }
    }
}

/// Cleaned, deduplicated product, tool, code repo, or reference link parsed from a video description.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescriptionReference {
    pub label: String,
    pub url: String,
    pub domain: String,
    pub kind: ReferenceLinkKind,
}

// ── Source Dossier Models ──

/// Whether a [`SourceDossier`] covers a single source video or a `2..=5` video cross-source synthesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DossierScope {
    Single,
    MultiSource,
}

/// Raw cached or live input bundle for one video entering [`build_source_dossier`].
#[derive(Clone, Debug)]
pub struct SourceDossierInput {
    pub outlier: VideoOutlier,
    pub materials: Option<TeardownMaterials>,
    pub forensics: Option<VideoForensicsExt>,
    pub study_note: Option<VideoStudyNote>,
}

impl From<CompareVideoInput> for SourceDossierInput {
    fn from(value: CompareVideoInput) -> Self {
        Self {
            outlier: value.outlier,
            materials: value.materials,
            forensics: value.forensics,
            study_note: value.study_note,
        }
    }
}

/// Purely objective packaging & performance metrics for one video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveVideoMetrics {
    pub views: u64,
    pub likes: u64,
    pub comments: u64,
    pub like_to_view_ratio_pct: f64,
    pub subs: u64,
    pub channel_median_views: u64,
    pub recent_longform_count: usize,
    pub outlier_multiplier: f64,
    #[serde(default)]
    pub velocity_multiplier: f64,
    pub views_to_subs: f64,
    pub views_per_hour: u64,
    pub views_per_day: u64,
    pub age_hours: f64,
    pub age_days: f64,
    pub published_at: String,
    pub duration_sec: u32,
    pub duration_fmt: String,
    pub is_consistent_winner: bool,
    pub is_fresh_hot_video: bool,
    pub content_style: ContentStyle,
}

/// Complete verbatim transcript lines belonging to one official chapter (or full unchaptered span).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChapterTranscriptSection {
    /// 1-based chapter index, or `None` for pre-chapter / unchaptered timeline.
    #[serde(default)]
    pub chapter_index: Option<usize>,
    pub chapter_title: String,
    pub start_sec: u32,
    #[serde(default)]
    pub end_sec: Option<u32>,
    pub timestamp_label: String,
    pub segments: Vec<TranscriptSegment>,
}

/// Single `Most Replayed` retention peak fact with verbatim transcript and optional comment anchor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetentionPeakFact {
    pub rank: usize,
    pub start_sec: u32,
    pub end_sec: u32,
    pub peak_sec: u32,
    pub time_range_label: String,
    pub peak_timestamp_label: String,
    pub intensity_pct: u32,
    #[serde(default)]
    pub chapter_title: Option<String>,
    #[serde(default)]
    pub verbatim_quote: Option<String>,
    #[serde(default)]
    pub comment_anchor_sec: Option<u32>,
    #[serde(default)]
    pub comment_anchor_mentions: usize,
    #[serde(default)]
    pub comment_anchor_likes: u64,
}

/// Honest coverage counters indicating which source signals were present locally/live.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierDataCoverage {
    pub has_chapters: bool,
    pub has_transcript: bool,
    pub transcript_segment_count: usize,
    pub has_comments: bool,
    pub comment_count: usize,
    pub has_retention_peaks: bool,
    pub reference_link_count: usize,
}

/// Objective per-video fact sheet inside a [`SourceDossier`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoSourceFactSheet {
    pub index: usize,
    pub video_id: String,
    pub url: String,
    pub thumbnail_url: String,
    pub title: String,
    pub channel_id: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub channel_url: String,
    pub metrics: ObjectiveVideoMetrics,
    #[serde(default)]
    pub description_references: Vec<DescriptionReference>,
    #[serde(default)]
    pub chapters: Vec<VideoChapter>,
    #[serde(default)]
    pub transcript_sections: Vec<ChapterTranscriptSection>,
    #[serde(default)]
    pub retention_peaks: Vec<RetentionPeakFact>,
    #[serde(default)]
    pub audience_questions_and_debates: Vec<AudienceDemandSignal>,
    #[serde(default)]
    pub comment_timestamp_hotspots: Vec<CommentTimeAnchor>,
    #[serde(default)]
    pub sponsor_summary: Option<SponsorSummary>,
    #[serde(default)]
    pub pacing: Option<PacingTelemetry>,
    #[serde(default)]
    pub study_note: Option<VideoStudyNote>,
    pub data_coverage: DossierDataCoverage,
}

/// Objective aggregate metrics across a `2..=5` video cross-source dossier.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrossSourceMetricsSummary {
    pub median_views: u64,
    pub max_views: u64,
    pub median_views_per_hour: u64,
    pub max_views_per_hour: u64,
    pub median_views_per_day: u64,
    pub max_views_per_day: u64,
    pub median_multiplier: f64,
    pub max_multiplier: f64,
    pub median_subs: u64,
    pub min_duration_sec: u32,
    pub avg_duration_sec: u32,
    pub max_duration_sec: u32,
    pub sources_with_transcript: usize,
    pub sources_with_comments: usize,
    pub sources_with_retention_peaks: usize,
}

/// Deduplicated product/tool/reference link merged across a `2..=5` video cohort.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggregatedReferenceLink {
    pub label: String,
    pub url: String,
    pub domain: String,
    pub kind: ReferenceLinkKind,
    pub source_video_ids: Vec<String>,
}

/// Audience question, follow-up request, or debate point attributed to its source video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossSourcePainPoint {
    pub kind: crate::forensics::DemandSignalKind,
    pub source_video_id: String,
    pub source_video_title: String,
    pub author: String,
    pub like_count: u64,
    pub reply_count: u32,
    pub signal_score: f64,
    pub excerpt: String,
}

/// Retention peak fact tagged with source video identity for cross-source comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossSourcePeakFact {
    pub source_video_id: String,
    pub source_video_title: String,
    pub rank: usize,
    pub time_range_label: String,
    pub peak_timestamp_label: String,
    pub intensity_pct: u32,
    #[serde(default)]
    pub chapter_title: Option<String>,
    #[serde(default)]
    pub verbatim_quote: Option<String>,
}

/// Cross-source factual synthesis populated when a [`SourceDossier`] merges `2..=5` videos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossSourceSynthesis {
    pub metrics_summary: CrossSourceMetricsSummary,
    #[serde(default)]
    pub shared_references: Vec<AggregatedReferenceLink>,
    #[serde(default)]
    pub all_unique_references: Vec<AggregatedReferenceLink>,
    #[serde(default)]
    pub shared_pain_points: Vec<CrossSourcePainPoint>,
    #[serde(default)]
    pub shared_pain_point_keywords: Vec<String>,
    #[serde(default)]
    pub cross_source_retention_peaks: Vec<CrossSourcePeakFact>,
}

/// Tool-agnostic, high-density factual Source Dossier for `1` video or `2..=5` merged videos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceDossier {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub scope: DossierScope,
    pub video_count: usize,
    pub generated_at_unix: i64,
    pub sources: Vec<VideoSourceFactSheet>,
    #[serde(default)]
    pub cross_source_synthesis: Option<CrossSourceSynthesis>,
}

/// Builds a strictly tool-agnostic [`SourceDossier`] for `1` video or `2..=5` merged videos.
pub fn build_source_dossier(
    inputs: &[SourceDossierInput],
    generated_at_unix: i64,
) -> CoreResult<SourceDossier> {
    let mut seen_ids = HashSet::new();
    let mut deduped: Vec<&SourceDossierInput> = Vec::with_capacity(inputs.len());
    for item in inputs {
        let vid = item.outlier.video_id.trim();
        if !vid.is_empty() && seen_ids.insert(vid.to_owned()) {
            deduped.push(item);
        }
    }

    if deduped.len() < MIN_DOSSIER_VIDEOS || deduped.len() > MAX_DOSSIER_VIDEOS {
        return Err(CoreError::InvalidInput(format!(
            "SourceDossier requires {MIN_DOSSIER_VIDEOS} to {MAX_DOSSIER_VIDEOS} distinct videos (received {})",
            deduped.len()
        )));
    }

    let mut sources = Vec::with_capacity(deduped.len());
    for (idx, item) in deduped.iter().enumerate() {
        let v = &item.outlier;
        let comments: &[HotComment] = item
            .materials
            .as_ref()
            .map_or(&[], |m| m.comments.as_slice());
        let transcript: &[TranscriptSegment] = item
            .materials
            .as_ref()
            .map_or(&[], |m| m.transcript.as_slice());

        let chapters = {
            let parsed = parse_description_chapters(&v.description, Some(v.duration_sec));
            if parsed.is_empty() {
                item.forensics
                    .as_ref()
                    .map_or_else(Vec::new, |f| f.chapters.clone())
            } else {
                parsed
            }
        };

        let comment_insights = if comments.is_empty() {
            item.forensics
                .as_ref()
                .map_or_else(CommentInsights::default, |f| f.comment_insights.clone())
        } else {
            extract_comment_insights(comments, Some(v.duration_sec))
        };

        let retention_peaks: Vec<RetentionPeakFact> = item
            .forensics
            .as_ref()
            .and_then(|f| f.heatmap.clone())
            .map_or_else(Vec::new, |mut curve| {
                bind_retention_peaks(&mut curve, transcript, &chapters, &comment_insights);
                curve
                    .peak_windows
                    .iter()
                    .take(3)
                    .map(convert_retention_peak)
                    .collect()
            });

        let description_references =
            extract_description_references_for_video(&v.description, Some(&v.video_id));

        let transcript_sections =
            partition_transcript_by_chapters(transcript, &chapters, v.duration_sec);

        let sponsor_summary = item
            .forensics
            .as_ref()
            .and_then(|f| summarize_sponsor_segments(&f.sponsor_segments, v.duration_sec));

        let pacing = item
            .forensics
            .as_ref()
            .and_then(|f| f.pacing.clone())
            .or_else(|| compute_pacing_telemetry(transcript));

        let like_to_view_ratio_pct = if v.views > 0 {
            round2((v.likes as f64 / v.views as f64) * 100.0)
        } else {
            0.0
        };

        let metrics = ObjectiveVideoMetrics {
            views: v.views,
            likes: v.likes,
            comments: v.comments,
            like_to_view_ratio_pct,
            subs: v.subs,
            channel_median_views: v.median_views,
            recent_longform_count: v.recent_longform_count,
            outlier_multiplier: round2(v.outlier_multiplier),
            velocity_multiplier: round2(v.effective_velocity_multiplier()),
            views_to_subs: round2(v.views_to_subs),
            views_per_hour: v.effective_views_per_hour(),
            views_per_day: v.views_per_day,
            age_hours: round2(v.effective_age_hours()),
            age_days: round2(v.age_days),
            published_at: v.published_at.clone(),
            duration_sec: v.duration_sec,
            duration_fmt: v.duration_fmt.clone(),
            is_consistent_winner: v.is_consistent_winner,
            is_fresh_hot_video: v.is_fresh_hot_video(),
            content_style: v.content_style,
        };

        let data_coverage = DossierDataCoverage {
            has_chapters: !chapters.is_empty(),
            has_transcript: !transcript.is_empty(),
            transcript_segment_count: transcript.len(),
            has_comments: !comments.is_empty() || !comment_insights.is_empty(),
            comment_count: comments.len(),
            has_retention_peaks: !retention_peaks.is_empty(),
            reference_link_count: description_references.len(),
        };

        sources.push(VideoSourceFactSheet {
            index: idx + 1,
            video_id: v.video_id.clone(),
            url: v.url.clone(),
            thumbnail_url: v.thumbnail_url.clone(),
            title: v.title.clone(),
            channel_id: v.channel_id.clone(),
            channel_title: v.channel_title.clone(),
            channel_handle: v.channel_handle.clone(),
            channel_url: v.channel_url.clone(),
            metrics,
            description_references,
            chapters,
            transcript_sections,
            retention_peaks,
            audience_questions_and_debates: comment_insights.demand_signals,
            comment_timestamp_hotspots: comment_insights.timestamp_anchors,
            sponsor_summary,
            pacing,
            study_note: item.study_note.clone(),
            data_coverage,
        });
    }

    let (scope, cross_source_synthesis) = if sources.len() >= 2 {
        (
            DossierScope::MultiSource,
            Some(build_cross_source_synthesis(&sources)),
        )
    } else {
        (DossierScope::Single, None)
    };

    Ok(SourceDossier {
        schema_version: SOURCE_DOSSIER_SCHEMA_VERSION.to_owned(),
        platform: PLATFORM_YOUTUBE.to_owned(),
        scope,
        video_count: sources.len(),
        generated_at_unix,
        sources,
        cross_source_synthesis,
    })
}
