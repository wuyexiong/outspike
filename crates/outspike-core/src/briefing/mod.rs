//! Multi-video horizontal topic comparison brief, `StoryBlueprint` narrative intent contract,
//! and headless JSON/Markdown formatters shared across the desktop workbench and `outspike-cli` (Step 2.3).

mod blueprint;
mod comparison;
mod inspect_markdown;
mod reports_markdown;
#[cfg(test)]
mod tests;

use crate::{
    CoreError, CoreResult,
    creator_lab::{ChannelDnaProfile, ChannelSelfComparison},
    forensics::{
        CommentInsights, DemandSignalKind, VideoChapter, extract_comment_insights,
        parse_description_chapters,
    },
    i18n::Locale,
    models::{
        ContentStyle, HotComment, PLATFORM_YOUTUBE, RadarMode, SearchOrder, SortBy,
        StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, TeardownMaterials, TranscriptSegment,
        VideoOutlier, VideoStudyNote, WatchlistDurationMode,
    },
    retention::{
        HeatmapCurve, PacingTelemetry, ProductionHintKind, RetentionPeakWindow, SponsorSegment,
        SponsorSummary, StoryboardSpec, VideoForensicsExt, bind_retention_peaks,
        compute_pacing_telemetry, extract_production_hints, summarize_sponsor_segments,
    },
    transcript::partition_golden_hook,
};
use serde::{Deserialize, Serialize};

pub use blueprint::{build_story_blueprint, render_story_blueprint_markdown};
pub use comparison::build_topic_comparison_brief;
pub use inspect_markdown::{render_channel_dna_markdown, render_video_inspect_markdown};
pub use reports_markdown::{
    build_comparison_ai_prompt, render_atom_search_markdown, render_comparison_brief_markdown,
    render_scan_discovery_markdown, render_watchlist_hot_markdown, serialize_comparison_brief_json,
};

/// Minimum number of videos required for a multi-video horizontal topic comparison brief.
pub const MIN_COMPARE_VIDEOS: usize = 2;
/// Maximum number of videos allowed in a single multi-video horizontal topic comparison brief.
pub const MAX_COMPARE_VIDEOS: usize = 5;
/// Version identifier stamped onto serialized [`StoryBlueprint`] payloads.
pub const STORY_BLUEPRINT_SCHEMA_VERSION: &str = "outspike.story_blueprint.v1";

fn default_platform_youtube() -> String {
    PLATFORM_YOUTUBE.to_owned()
}

// ── Single-Video Inspect Report (CLI `inspect`) ──

/// Provenance metadata explaining which signals came from SQLite cache vs live network vs absent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectDataSources {
    pub video_source: String,
    pub comments_source: String,
    pub transcript_source: String,
    pub forensics_source: String,
    pub sponsorblock_included: bool,
}

/// Complete single-video forensic report emitted by `outspike-cli inspect` and consumed by [`build_story_blueprint`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoInspectReport {
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub video: VideoOutlier,
    #[serde(default)]
    pub study_note: Option<VideoStudyNote>,
    #[serde(default)]
    pub chapters: Vec<VideoChapter>,
    #[serde(default)]
    pub golden_hook_transcript: Vec<TranscriptSegment>,
    #[serde(default)]
    pub transcript: Vec<TranscriptSegment>,
    #[serde(default)]
    pub hot_comments: Vec<HotComment>,
    #[serde(default)]
    pub comment_insights: CommentInsights,
    #[serde(default)]
    pub heatmap: Option<HeatmapCurve>,
    #[serde(default)]
    pub storyboard: Option<StoryboardSpec>,
    #[serde(default)]
    pub sponsor_segments: Vec<SponsorSegment>,
    #[serde(default)]
    pub sponsor_summary: Option<SponsorSummary>,
    #[serde(default)]
    pub pacing: Option<PacingTelemetry>,
    #[serde(default)]
    pub production_hints: Vec<ProductionHintKind>,
    #[serde(default)]
    pub data_sources: InspectDataSources,
    pub generated_at_unix: i64,
}

/// Assembles a unified [`VideoInspectReport`] from a scored outlier plus optional cached/live
/// teardown materials, extended forensics, and personal study notes.
pub fn build_video_inspect_report(
    video: VideoOutlier,
    materials: Option<&TeardownMaterials>,
    forensics: Option<&VideoForensicsExt>,
    study_note: Option<VideoStudyNote>,
    data_sources: InspectDataSources,
    generated_at_unix: i64,
) -> VideoInspectReport {
    let comments: Vec<HotComment> = materials.map_or_else(Vec::new, |m| m.comments.clone());
    let transcript: Vec<TranscriptSegment> =
        materials.map_or_else(Vec::new, |m| m.transcript.clone());

    let chapters = {
        let parsed = parse_description_chapters(&video.description, Some(video.duration_sec));
        if parsed.is_empty() {
            forensics.map_or_else(Vec::new, |f| f.chapters.clone())
        } else {
            parsed
        }
    };

    let comment_insights = if comments.is_empty() {
        forensics.map_or_else(CommentInsights::default, |f| f.comment_insights.clone())
    } else {
        extract_comment_insights(&comments, Some(video.duration_sec))
    };

    let pacing = forensics
        .and_then(|f| f.pacing.clone())
        .or_else(|| compute_pacing_telemetry(&transcript));

    let production_hints = forensics
        .filter(|f| !f.production_hints.is_empty())
        .map_or_else(
            || extract_production_hints(&video, &chapters, &transcript),
            |f| f.production_hints.clone(),
        );

    let heatmap = forensics.and_then(|f| f.heatmap.clone()).map(|mut curve| {
        bind_retention_peaks(&mut curve, &transcript, &chapters, &comment_insights);
        curve
    });

    let storyboard = forensics.and_then(|f| f.storyboard.clone());
    let sponsor_segments = forensics.map_or_else(Vec::new, |f| f.sponsor_segments.clone());
    let sponsor_summary = summarize_sponsor_segments(&sponsor_segments, video.duration_sec);

    let (hook_slice, _) = partition_golden_hook(&transcript);
    let golden_hook_transcript: Vec<TranscriptSegment> = hook_slice.into_iter().cloned().collect();

    VideoInspectReport {
        platform: PLATFORM_YOUTUBE.to_owned(),
        video,
        study_note,
        chapters,
        golden_hook_transcript,
        transcript,
        hot_comments: comments,
        comment_insights,
        heatmap,
        storyboard,
        sponsor_segments,
        sponsor_summary,
        pacing,
        production_hints,
        data_sources,
        generated_at_unix,
    }
}

// ── Channel Lab Report (CLI `channel`) ──

/// Wrapper serialized by `outspike-cli channel` combining Creator Lab DNA with optional `My Channel` delta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelLabReport {
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub from_cache: bool,
    pub profile: ChannelDnaProfile,
    #[serde(default)]
    pub self_comparison: Option<ChannelSelfComparison>,
    pub generated_at_unix: i64,
}

// ── Multi-Video Horizontal Topic Comparison Brief (Desktop + CLI `compare`) ──

/// Raw cached/live bundle for one video entering [`build_topic_comparison_brief`].
#[derive(Clone, Debug)]
pub struct CompareVideoInput {
    pub outlier: VideoOutlier,
    pub materials: Option<TeardownMaterials>,
    pub forensics: Option<VideoForensicsExt>,
    pub study_note: Option<VideoStudyNote>,
}

/// Objective structural packaging signals for a single video title.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitlePackagingSignals {
    pub char_count: usize,
    pub has_number: bool,
    pub has_question: bool,
    pub has_negative_warning: bool,
    pub has_brackets: bool,
}

/// Compact cross-comparable dossier for one video in a multi-video comparison brief.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComparedVideoDossier {
    pub index: usize,
    pub video_id: String,
    pub url: String,
    pub thumbnail_url: String,
    pub title: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub subs: u64,
    pub views: u64,
    pub median_views: u64,
    pub outlier_multiplier: f64,
    pub views_to_subs: f64,
    pub views_per_day: u64,
    pub duration_sec: u32,
    pub duration_fmt: String,
    pub published_at: String,
    pub content_style: ContentStyle,
    pub title_signals: TitlePackagingSignals,
    #[serde(default)]
    pub production_hints: Vec<ProductionHintKind>,
    #[serde(default)]
    pub study_note: Option<VideoStudyNote>,
    #[serde(default)]
    pub opening_15s_excerpt: Option<String>,
    #[serde(default)]
    pub golden_hook_excerpt: Option<String>,
    #[serde(default)]
    pub chapters: Vec<VideoChapter>,
    #[serde(default)]
    pub retention_peaks: Vec<RetentionPeakWindow>,
    #[serde(default)]
    pub pacing: Option<PacingTelemetry>,
    #[serde(default)]
    pub top_demands: Vec<crate::forensics::AudienceDemandSignal>,
    pub has_cached_transcript: bool,
    pub has_cached_comments: bool,
    pub has_cached_heatmap: bool,
}

/// Aggregate numeric baseline across the compared cohort.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ComparisonSummaryMetrics {
    pub median_views: u64,
    pub max_views: u64,
    pub median_multiplier: f64,
    pub max_multiplier: f64,
    pub median_subs: u64,
    pub avg_duration_sec: u32,
    pub min_duration_sec: u32,
    pub max_duration_sec: u32,
    pub videos_with_transcript: usize,
    pub videos_with_comments: usize,
    pub videos_with_heatmap: usize,
}

/// Cross-video packaging and structural comparison summary.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PackagingComparisonMatrix {
    pub title_char_min: usize,
    pub title_char_max: usize,
    pub avg_title_chars: f64,
    pub duration_sec_min: u32,
    pub duration_sec_max: u32,
    pub avg_duration_sec: u32,
    pub with_numbers_count: usize,
    pub with_questions_count: usize,
    pub with_negative_warnings_count: usize,
    pub with_brackets_count: usize,
    pub chapter_structured_count: usize,
    #[serde(default)]
    pub shared_keywords: Vec<String>,
    #[serde(default)]
    pub shared_production_hints: Vec<ProductionHintKind>,
}

/// High-leverage unmet viewer demand surfaced across all compared videos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AggregatedDemandTheme {
    pub kind: DemandSignalKind,
    pub source_video_id: String,
    pub source_video_title: String,
    pub author: String,
    pub like_count: u64,
    pub reply_count: u32,
    pub signal_score: f64,
    pub excerpt: String,
}

/// Cross-video high-resonance moment from either `Most Replayed` peaks or comment timestamp anchors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossVideoHotspot {
    pub source: String,
    pub video_id: String,
    pub video_title: String,
    pub timestamp_sec: u32,
    pub timestamp_label: String,
    pub strength_label: String,
    #[serde(default)]
    pub chapter_title: Option<String>,
    #[serde(default)]
    pub excerpt: Option<String>,
}

/// Structured multi-video horizontal topic comparison brief (`2..=5` videos).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopicComparisonBrief {
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub video_count: usize,
    pub generated_at_unix: i64,
    pub summary: ComparisonSummaryMetrics,
    pub videos: Vec<ComparedVideoDossier>,
    pub shared_packaging_patterns: PackagingComparisonMatrix,
    #[serde(default)]
    pub shared_unmet_demands: Vec<AggregatedDemandTheme>,
    #[serde(default)]
    pub cross_video_hotspots: Vec<CrossVideoHotspot>,
    #[serde(default)]
    pub differentiation_angles: Vec<String>,
}

// ── StoryBlueprint Narrative Intent Contract (CLI `blueprint`) ──

/// High-level psychological function of an act in a [`StoryBlueprint`] (never locks verbatim wording).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActIntentKind {
    ClickConfirmationHook,
    SetupAndStakes,
    EscalationAndProof,
    TurningPointOrTwist,
    PeakPayoff,
    ResolutionAndNextLoop,
}

impl ActIntentKind {
    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::ClickConfirmationHook => {
                locale.pick("Click Confirmation & Hook", "点击承诺兑现与开场钩子")
            }
            Self::SetupAndStakes => {
                locale.pick("Context, Stakes & Core Question", "背景铺垫与核心赌注")
            }
            Self::EscalationAndProof => locale.pick("Evidence Escalation", "证据升级与拆解推进"),
            Self::TurningPointOrTwist => {
                locale.pick("Friction, Twist & Counterpoint", "冲突反转与避坑转折")
            }
            Self::PeakPayoff => locale.pick("Peak Insight & Core Payoff", "核心高潮与认知回报"),
            Self::ResolutionAndNextLoop => {
                locale.pick("Synthesis, Takeaway & Next Loop", "收束闭环与下期承接")
            }
        }
    }

    pub const fn default_intent_guidance(self, locale: Locale) -> &'static str {
        match self {
            Self::ClickConfirmationHook => locale.pick(
                "Validate the thumbnail/title promise within 15 seconds, prove why this matters now, and open one unmistakable curiosity loop without generic greetings.",
                "前 15 秒立刻兑现封面与标题承诺，砍掉寒暄，直接亮出核心反差或实证筹码，并抛出一条贯穿全片的主悬念。",
            ),
            Self::SetupAndStakes => locale.pick(
                "Establish the concrete baseline, constraint, or misconception so the audience feels what is at stake before diving into details.",
                "建立观众的共识基线与痛点代价，明确为什么常规做法失效，为后续拆解或实验拉高心理期待。",
            ),
            Self::EscalationAndProof => locale.pick(
                "Deliver concrete demonstrations, numbers, or step-by-step artifacts that progressively earn trust and re-hook curiosity every 60--90 seconds.",
                "通过可验证的数字、录屏演示或对照案例层层递进证据，每隔 60--90 秒完成一次小兑现并抛出下一层问题。",
            ),
            Self::TurningPointOrTwist => locale.pick(
                "Introduce the unexpected bottleneck, hidden trade-off, or counter-intuitive failure mode that prevents mid-video fatigue.",
                "抛出意料之外的瓶颈、隐藏代价或反常识误区，打破线性平铺节奏，防止观众在中段疲劳流失。",
            ),
            Self::PeakPayoff => locale.pick(
                "Deliver the highest-density insight, reveal, or proof artifact that answers the title's central curiosity gap (where viewers tend to replay).",
                "集中交付全场最高密度的核心结论、真实结果对比或关键方法论，彻底兑现标题悬念（最易触发反复回看）。",
            ),
            Self::ResolutionAndNextLoop => locale.pick(
                "Distill the actionable takeaway cleanly without dragging out an outro, and bridge naturally into the audience's next unanswered question.",
                "干脆利落地沉淀可复用结论，避免拖沓告别，顺势承接评论区最常见的延伸疑问作为下期伏笔。",
            ),
        }
    }
}

/// Recommended visual storytelling carrier for an act (evidence-informed, flexible to creator style).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualCarrierKind {
    FaceToCameraAnchor,
    ScreenDemoOrWalkthrough,
    DataChartOrProofCard,
    BeforeAfterComparison,
    CaseTimelineOrBroll,
    SummaryChecklistCard,
}

impl VisualCarrierKind {
    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::FaceToCameraAnchor => locale.pick("Face-to-Camera Anchor", "真人出镜/观点锚定"),
            Self::ScreenDemoOrWalkthrough => {
                locale.pick("Screen Demo / Live UI", "录屏实操 / 界面演示")
            }
            Self::DataChartOrProofCard => {
                locale.pick("Data Chart / Proof Card", "数据图表 / 实证卡片")
            }
            Self::BeforeAfterComparison => {
                locale.pick("Before vs After Split", "前后对比 / 对照分屏")
            }
            Self::CaseTimelineOrBroll => {
                locale.pick("Case Timeline / Visual B-Roll", "案例时间轴 / 辅助画面")
            }
            Self::SummaryChecklistCard => locale.pick("Takeaway Checklist Card", "总结清单卡片"),
        }
    }
}

/// Concrete timestamped evidence attached to a [`StoryAct`] (retention peaks, comment timestamps, opening 15s).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintEvidenceRef {
    pub source: String,
    pub timestamp_sec: u32,
    pub timestamp_label: String,
    pub metric_note: String,
    #[serde(default)]
    pub excerpt: Option<String>,
}

/// Single narrative act inside a [`StoryBlueprint`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoryAct {
    pub act_index: usize,
    pub label: String,
    pub intent_kind: ActIntentKind,
    pub psychological_intent: String,
    pub start_sec: u32,
    pub end_sec: u32,
    pub duration_budget_pct: f64,
    pub visual_carriers: Vec<VisualCarrierKind>,
    pub viewer_tension_focus: String,
    #[serde(default)]
    pub evidence_refs: Vec<BlueprintEvidenceRef>,
    #[serde(default)]
    pub retention_peak_intensity_pct: Option<u32>,
}

/// Packaging contract distilled from the source outlier's title, cover, and opening 15s alignment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackagingHypothesis {
    pub reference_title: String,
    pub reference_thumbnail_url: String,
    pub title_char_count: usize,
    pub has_number_anchor: bool,
    pub has_question_framing: bool,
    pub has_warning_contrast: bool,
    pub click_promise_summary: String,
    pub opening_15s_confirmation_present: bool,
}

/// Downstream-ready, platform-extensible narrative intent blueprint (`outspike-cli blueprint`).
/// Captures psychological act structure, time budgets, visual carriers, and verified audience evidence
/// without locking stiff verbatim copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoryBlueprint {
    pub schema_version: String,
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub source_video_id: String,
    pub source_url: String,
    pub source_channel_title: String,
    pub source_channel_handle: String,
    pub outlier_multiplier: f64,
    pub views_to_subs: f64,
    pub total_duration_sec: u32,
    pub total_duration_fmt: String,
    pub act_derivation_mode: String,
    pub packaging_hypothesis: PackagingHypothesis,
    #[serde(default)]
    pub production_hints: Vec<ProductionHintKind>,
    #[serde(default)]
    pub pacing_reference: Option<PacingTelemetry>,
    #[serde(default)]
    pub sponsor_summary: Option<SponsorSummary>,
    pub acts: Vec<StoryAct>,
    #[serde(default)]
    pub audience_unmet_demands: Vec<crate::forensics::AudienceDemandSignal>,
    #[serde(default)]
    pub creator_study_note: Option<VideoStudyNote>,
    #[serde(default)]
    pub guardrails: Vec<String>,
    pub generated_at_unix: i64,
}

// ── Atoms & Study Notes Search Report (CLI `atoms search`) ──

/// Enriched `video_study_notes` hit joined with optional cached `saved_outliers` metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyNoteSearchHit {
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub video_id: String,
    pub workflow_status: StudyWorkflowStatus,
    pub takeaway_note: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub updated_at_unix: i64,
    #[serde(default)]
    pub video_title: Option<String>,
    #[serde(default)]
    pub channel_title: Option<String>,
    #[serde(default)]
    pub channel_handle: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub outlier_multiplier: Option<f64>,
    #[serde(default)]
    pub views: Option<u64>,
}

/// Echo of the active search criteria applied by `outspike-cli atoms search`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtomSearchFilters {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub status: Option<StudyWorkflowStatus>,
    #[serde(default)]
    pub query: Option<String>,
    pub limit: usize,
}

/// Combined local knowledge search result returned by `outspike-cli atoms search`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AtomSearchReport {
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub filters: AtomSearchFilters,
    pub total_matches: usize,
    #[serde(default)]
    pub atoms: Vec<SwipeAtom>,
    #[serde(default)]
    pub study_notes: Vec<StudyNoteSearchHit>,
    pub generated_at_unix: i64,
}

/// Generates a unique ASCII ID for a new [`SwipeAtom`] record persisted in SQLite `swipe_atoms`.
pub fn generate_swipe_atom_id(
    kind: SwipeAtomKind,
    source_video_id: Option<&str>,
    now_unix: i64,
    disambiguator: u64,
) -> String {
    let vid_part: String = source_video_id
        .map(|raw| {
            raw.trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .take(16)
                .collect()
        })
        .filter(|s: &String| !s.is_empty())
        .unwrap_or_else(|| "custom".to_owned());
    let ts = now_unix.max(0);
    format!(
        "atom_{}_{}_{}_{}",
        kind.as_code(),
        vid_part,
        ts,
        disambiguator
    )
}

/// Converts a concrete outlier video title into a reusable fill-in-the-blank title formula
/// by replacing standalone currency amounts, percentages, years, and numeric counts with slots.
pub fn suggest_title_formula_template(raw_title: &str) -> String {
    let trimmed = raw_title.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let mut out = Vec::new();
    for token in trimmed.split_whitespace() {
        let lead: String = token
            .chars()
            .take_while(|c| matches!(c, '(' | '[' | '"' | '\'' | '“' | '「' | '【'))
            .collect();
        let after_lead = &token[lead.len()..];
        let trail_rev: String = after_lead
            .chars()
            .rev()
            .take_while(|c| {
                matches!(
                    c,
                    ')' | ']' | '"' | '\'' | ',' | '.' | '!' | '?' | ':' | ';' | '”' | '」' | '】'
                )
            })
            .collect();
        let trail: String = trail_rev.chars().rev().collect();
        let core_end = after_lead.len().saturating_sub(trail.len());
        let core = &after_lead[..core_end];

        let replaced = if let Some(rest) = core.strip_prefix('$')
            && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            "[$Amount]".to_owned()
        } else if let Some(rest) = core.strip_suffix('%')
            && !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        {
            "[N%]".to_owned()
        } else if core.len() == 4
            && core.chars().all(|c| c.is_ascii_digit())
            && core
                .parse::<u32>()
                .is_ok_and(|yr| (2020..=2035).contains(&yr))
        {
            "[Year]".to_owned()
        } else if !core.is_empty()
            && core.chars().any(|c| c.is_ascii_digit())
            && core.chars().all(|c| {
                c.is_ascii_digit() || c == ',' || c == '.' || c == '+' || c == 'x' || c == 'X'
            })
        {
            if core.ends_with('x') || core.ends_with('X') {
                "[Nx]".to_owned()
            } else {
                "[N]".to_owned()
            }
        } else {
            core.to_owned()
        };

        out.push(format!("{lead}{replaced}{trail}"));
    }
    out.join(" ")
}

/// Structured report emitted by `outspike-cli watchlist hot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WatchlistHotReport {
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub data_source: String,
    pub days: u32,
    #[serde(default)]
    pub group: Option<String>,
    pub duration_mode: WatchlistDurationMode,
    pub sort_by: SortBy,
    pub tracked_channel_count: usize,
    pub video_count: usize,
    #[serde(default)]
    pub quota_units_spent: u32,
    #[serde(default)]
    pub rss_probed_channels: usize,
    #[serde(default)]
    pub rss_failed_channels: Vec<String>,
    #[serde(default)]
    pub videos: Vec<VideoOutlier>,
    pub generated_at_unix: i64,
}

/// Structured report emitted by `outspike-cli scan`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScanDiscoveryReport {
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub target_input: String,
    pub target_kind: String,
    pub pack_id: String,
    pub pack_name: String,
    pub mode: RadarMode,
    pub days: u32,
    #[serde(default)]
    pub search_order: SearchOrder,
    #[serde(default)]
    pub include_long: bool,
    pub sort_by: SortBy,
    pub from_cache: bool,
    pub data_source: String,
    #[serde(default)]
    pub quota_units_spent: u32,
    pub video_count: usize,
    #[serde(default)]
    pub videos: Vec<VideoOutlier>,
    pub generated_at_unix: i64,
}

/// Validates and normalizes an `--atom-kind` filter string (`all | note | hook | title_formula | thumbnail_frame | peak_clip`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomSearchScope {
    All,
    NotesOnly,
    AtomKind(SwipeAtomKind),
}

impl AtomSearchScope {
    pub fn parse(raw: &str) -> CoreResult<Self> {
        let norm = raw.trim().to_ascii_lowercase();
        match norm.as_str() {
            "" | "all" => Ok(Self::All),
            "note" | "notes" | "study_note" | "study_notes" => Ok(Self::NotesOnly),
            other => SwipeAtomKind::try_from_code(other)
                .map(Self::AtomKind)
                .ok_or_else(|| {
                    CoreError::InvalidInput(format!(
                        "Unsupported --kind '{raw}'. Expected one of: all, note, hook, title_formula, thumbnail_frame, peak_clip"
                    ))
                }),
        }
    }
}
