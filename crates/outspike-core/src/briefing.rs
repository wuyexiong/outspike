//! Multi-video horizontal topic comparison brief, `StoryBlueprint` narrative intent contract,
//! and headless JSON/Markdown formatters shared across the desktop workbench and `outspike-cli` (Step 2.3).

use crate::{
    CoreError, CoreResult,
    creator_lab::{ChannelDnaProfile, ChannelSelfComparison},
    forensics::{
        CommentInsights, DemandSignalKind, VideoChapter, extract_comment_insights,
        find_transcript_excerpt_at, parse_description_chapters,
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
    scoring::{compute_median_u64, format_compact_views, format_duration, round2},
    transcript::partition_golden_hook,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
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

/// Renders a [`VideoInspectReport`] as clean, zero-emoji Markdown ready for humans or LLM pipelines.
pub fn render_video_inspect_markdown(report: &VideoInspectReport, locale: Locale) -> String {
    let v = &report.video;
    let mut out = String::with_capacity(4_096);

    let _ = writeln!(out, "# {}", v.title);
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: {} | {}: {}\n",
        locale.pick("Platform", "平台"),
        report.platform,
        locale.pick("Video ID", "视频 ID"),
        v.video_id,
        locale.pick("URL", "原片链接"),
        v.url
    );

    let _ = writeln!(
        out,
        "## {}",
        locale.pick("Outlier Baseline & Telemetry", "异常基线与核心硬指标")
    );
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {}",
        locale.pick("Channel", "频道"),
        v.channel_title,
        v.channel_handle,
        locale.pick("Subscribers", "订阅数"),
        format_compact_views(v.subs)
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {} | {}: {}x | {}: {}x | {}: {}x",
        locale.pick("Views", "播放量"),
        format_compact_views(v.views),
        locale.pick("15-Upload Median", "近15期中位数"),
        format_compact_views(v.median_views),
        locale.pick("Multiplier", "异常倍数"),
        round2(v.outlier_multiplier),
        locale.pick("Velocity Multiplier", "相对流速倍数"),
        round2(v.effective_velocity_multiplier()),
        locale.pick("Views/Subs", "播粉比"),
        round2(v.views_to_subs)
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {} ({} {}) | {}: {}/h | {}: {}/d",
        locale.pick("Duration", "时长"),
        v.duration_fmt,
        locale.pick("Published", "发布日期"),
        v.published_at,
        v.age_days.round() as u32,
        locale.pick("days ago", "天前"),
        locale.pick("VPH", "小时流速"),
        format_compact_views(v.effective_views_per_hour()),
        locale.pick("Daily Velocity", "日均增速"),
        format_compact_views(v.views_per_day)
    );
    let _ = writeln!(
        out,
        "- {}: {} likes / {} comments | {}: {}",
        locale.pick("Engagement", "互动"),
        format_compact_views(v.likes),
        format_compact_views(v.comments),
        locale.pick("Style", "内容形态"),
        v.content_style.label(locale)
    );

    if !report.production_hints.is_empty() {
        let hints: Vec<&str> = report
            .production_hints
            .iter()
            .map(|h| h.label(locale))
            .collect();
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Production Format Hints", "制作形态提示"),
            hints.join(" | ")
        );
    }

    if let Some(ref note) = report.study_note {
        let _ = writeln!(
            out,
            "- {}: [{}] {}",
            locale.pick("Study Note", "个人复盘笔记"),
            note.workflow_status.label(locale),
            if note.takeaway_note.trim().is_empty() {
                "-"
            } else {
                note.takeaway_note.trim()
            }
        );
    }

    if !report.chapters.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick("Official Chapters", "官方章节目录")
        );
        for ch in &report.chapters {
            if let Some(dur) = ch.duration_sec() {
                let _ = writeln!(
                    out,
                    "- [{}] {} ({})",
                    ch.timestamp_label(),
                    ch.title,
                    format_duration(dur)
                );
            } else {
                let _ = writeln!(out, "- [{}] {}", ch.timestamp_label(), ch.title);
            }
        }
    }

    if let Some(ref curve) = report.heatmap
        && !curve.peak_windows.is_empty()
    {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "Most Replayed Retention Peaks (Top 3)",
                "Most Replayed 留存波峰 (Top 3)"
            )
        );
        for peak in &curve.peak_windows {
            let ch_part = peak
                .chapter_title
                .as_deref()
                .map_or_else(String::new, |t| format!(" | {t}"));
            let _ = writeln!(
                out,
                "{}. [{}] ({}: {}, {}%){}",
                peak.rank,
                peak.time_range_label(),
                locale.pick("Peak", "峰值"),
                peak.peak_timestamp_label(),
                peak.intensity_pct(),
                ch_part
            );
            if let Some(ref spoken) = peak.transcript_excerpt
                && !spoken.trim().is_empty()
            {
                let _ = writeln!(
                    out,
                    "   - {}: \"{}\"",
                    locale.pick("Spoken line", "原片口播"),
                    spoken.trim()
                );
            }
            if let Some(anchor_sec) = peak.comment_anchor_sec {
                let _ = writeln!(
                    out,
                    "   - {}: [{}] ({} {}, {} likes)",
                    locale.pick("Comment anchor", "评论时间戳印证"),
                    format_duration(anchor_sec),
                    peak.comment_anchor_mentions,
                    locale.pick("mentions", "条提及"),
                    format_compact_views(peak.comment_anchor_likes)
                );
            }
        }
    }

    if report.pacing.is_some() || report.sponsor_summary.is_some() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "Pacing Telemetry & Optional Signals (Neutral Reference)",
                "口播节奏参考与可选辅助信号（中性客观数据）"
            )
        );
        if let Some(ref p) = report.pacing {
            let unit = p.unit.short_label(locale);
            let _ = writeln!(
                out,
                "- {}: {} {} {} | {} {} {}",
                locale.pick("Speaking Pace", "口播语速"),
                locale.pick("Hook (00:00-00:45)", "前45秒钩子"),
                p.hook_pace.round() as u64,
                unit,
                locale.pick("Body (00:45+)", "正片"),
                p.body_pace.round() as u64,
                unit
            );
            let _ = writeln!(
                out,
                "- {}: {} ({:.1}/min) | {}: {:.2}s ({} pauses)",
                locale.pick("Numeric Evidence", "数字实证密度"),
                p.numeric_evidence_count,
                p.numeric_density_per_min,
                locale.pick("Avg Gap", "平均停顿"),
                p.avg_gap_sec,
                p.pause_count
            );
            if !p.opening_15s_excerpt.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "- {}: \"{}\"",
                    locale.pick("00:00-00:15 Click-to-Hook", "前15秒承诺兑现原话"),
                    p.opening_15s_excerpt.trim()
                );
            }
        }
        if let Some(ref sb) = report.sponsor_summary {
            let first = sb
                .first_sponsor_timestamp_label()
                .unwrap_or_else(|| "-".to_owned());
            let ratio = sb
                .effective_content_ratio_pct
                .map_or_else(|| "-".to_owned(), |r| format!("{r:.1}%"));
            let _ = writeln!(
                out,
                "- SponsorBlock: {} {} | {} {} ({:.0}s) | {}: {}",
                locale.pick("first cut-in", "首次切入"),
                first,
                sb.segment_count,
                locale.pick("segments", "段"),
                sb.total_skippable_sec,
                locale.pick("effective content ratio", "有效干货占比"),
                ratio
            );
        }
    }

    if !report.comment_insights.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick("Comment Signal Mine", "评论区信号矿脉")
        );
        if !report.comment_insights.demand_signals.is_empty() {
            let _ = writeln!(
                out,
                "\n### {}",
                locale.pick(
                    "Audience Demands, Questions & Gaps",
                    "观众追问、催更与遗漏争议"
                )
            );
            for sig in &report.comment_insights.demand_signals {
                let _ = writeln!(
                    out,
                    "- [{} | {} likes, {} replies] @{}: {}",
                    sig.kind.label(locale),
                    format_compact_views(sig.like_count),
                    sig.reply_count,
                    sig.author,
                    sig.excerpt
                );
            }
        }
        if !report.comment_insights.timestamp_anchors.is_empty() {
            let _ = writeln!(
                out,
                "\n### {}",
                locale.pick("Timestamp Hotspots", "时间戳共鸣热点")
            );
            for anchor in &report.comment_insights.timestamp_anchors {
                let quote = anchor.sample_quotes.first().map_or_else(String::new, |q| {
                    format!(" @{}: \"{}\"", q.author, q.excerpt)
                });
                let _ = writeln!(
                    out,
                    "- [{}] ({} {}, {} likes){}",
                    anchor.timestamp_label(),
                    anchor.mention_count,
                    locale.pick("mentions", "条提及"),
                    format_compact_views(anchor.total_likes),
                    quote
                );
            }
        }
    }

    if !report.transcript.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick("Timeline Transcript", "时间轴逐字稿")
        );
        if !report.golden_hook_transcript.is_empty() {
            let _ = writeln!(
                out,
                "\n### {}",
                locale.pick(
                    "00:00 - 00:45 Opening Hook Zone",
                    "00:00 - 00:45 黄金开场钩子区"
                )
            );
            for seg in &report.golden_hook_transcript {
                let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text);
            }
        }
        let body_segs: Vec<&TranscriptSegment> = report
            .transcript
            .iter()
            .filter(|s| !s.is_golden_hook)
            .collect();
        if !body_segs.is_empty() {
            let _ = writeln!(
                out,
                "\n### {}",
                locale.pick("00:45+ Main Body", "00:45+ 正片逐字稿")
            );
            for seg in body_segs {
                let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text);
            }
        }
    }

    out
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

/// Renders a [`ChannelLabReport`] as clean Markdown for terminal or LLM consumption.
pub fn render_channel_dna_markdown(report: &ChannelLabReport, locale: Locale) -> String {
    let p = &report.profile;
    let c = &p.contrast;
    let clean = &c.cleaning;
    let mut out = String::with_capacity(4_096);

    let _ = writeln!(out, "# {} ({})", p.channel_title, p.channel_handle);
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: `{}` | {}: {}\n",
        locale.pick("Platform", "平台"),
        report.platform,
        locale.pick("Channel ID", "频道 ID"),
        p.channel_id,
        locale.pick("URL", "主页"),
        p.channel_url
    );

    let _ = writeln!(
        out,
        "## {}",
        locale.pick(
            "Channel Baseline & Cleaning Audit",
            "频道基线与近 50 期清洗明细"
        )
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {} | {}: {:.1}% | {}: {:.1}d | {}: {}",
        locale.pick("Subscribers", "订阅数"),
        format_compact_views(p.subs),
        locale.pick("Long-Form Median", "长片中位数"),
        format_compact_views(p.median_views),
        locale.pick("Breakout Rate (>2x)", "爆款率 (>2x)"),
        c.breakout_rate_2x_pct,
        locale.pick("Median Cadence", "中位更新间隔"),
        c.median_cadence_days,
        locale.pick("Avg Duration", "平均片长"),
        format_duration(c.avg_duration_sec)
    );
    let _ = writeln!(
        out,
        "- {}: {} fetched -> {} organic long-form, {} matured (>=7d) [dropped: {} Shorts (<180s), {} cold-start (<7d), {} paid-ad (<0.15%)]",
        locale.pick("Sample Cleaning", "样本清洗"),
        clean.total_fetched,
        clean.organic_longform_count,
        clean.matured_sample_count,
        clean.dropped_shorts,
        clean.dropped_cold_start,
        clean.dropped_paid_ad
    );

    if let Some(ref cmp) = report.self_comparison {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick("Benchmark vs My Channel", "对比「我的频道」")
        );
        let _ = writeln!(
            out,
            "- {}: {} ({}) | {}: {} ({:.2}x) | {}: {} ({:.2}x) | {}: {:+}s | {}: {:+.1}d | {}: {:+.1}%",
            locale.pick("My Channel", "我的频道"),
            cmp.self_channel_title,
            cmp.self_channel_handle,
            locale.pick("Subs", "订阅"),
            format_compact_views(cmp.self_subs),
            cmp.subs_ratio,
            locale.pick("Median", "中位数"),
            format_compact_views(cmp.self_median_views),
            cmp.median_views_ratio,
            locale.pick("Duration Delta", "时长差"),
            cmp.duration_delta_sec,
            locale.pick("Cadence Delta", "更频差"),
            cmp.cadence_delta_days,
            locale.pick("Breakout Rate Delta", "爆款率差"),
            cmp.breakout_rate_delta_pct
        );
    }

    let _ = writeln!(
        out,
        "\n## {}",
        locale.pick(
            "Top 20% vs Bottom 20% Controlled Contrast",
            "Top 20% 爆款 vs Bottom 20% 尾部控制变量对照"
        )
    );
    if let (Some(top), Some(bot)) = (&c.top_20, &c.bottom_20) {
        let _ = writeln!(
            out,
            "| {} | Top 20% (n={}) | Bottom 20% (n={}) |",
            locale.pick("Metric", "指标"),
            top.video_count,
            bot.video_count
        );
        let _ = writeln!(out, "| :--- | ---: | ---: |");
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            locale.pick("Median Views", "中位播放"),
            format_compact_views(top.median_views),
            format_compact_views(bot.median_views)
        );
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            locale.pick("Avg Duration", "平均时长"),
            format_duration(top.avg_duration_sec),
            format_duration(bot.avg_duration_sec)
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}d | {:.1}d |",
            locale.pick("Avg Upload Gap", "平均发文间隔"),
            top.avg_upload_gap_days,
            bot.avg_upload_gap_days
        );
        let _ = writeln!(
            out,
            "| {} | {:.1} | {:.1} |",
            locale.pick("Avg Title Chars", "平均标题字数"),
            top.title_style.avg_title_chars,
            bot.title_style.avg_title_chars
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            locale.pick("Has Number", "含数字占比"),
            top.title_style.has_number_pct,
            bot.title_style.has_number_pct
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            locale.pick("Has Question", "问句占比"),
            top.title_style.has_question_pct,
            bot.title_style.has_question_pct
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            locale.pick("Negative/Warning", "否定警示占比"),
            top.title_style.has_negative_warning_pct,
            bot.title_style.has_negative_warning_pct
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            locale.pick("Has Brackets", "括号补充占比"),
            top.title_style.has_brackets_pct,
            bot.title_style.has_brackets_pct
        );
    } else {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(Needs at least 10 matured >=7d long-form uploads for Top 20% vs Bottom 20% contrast.)",
                "（需要至少 10 期发布满 7 天的成熟长片才能生成 Top 20% vs Bottom 20% 对照矩阵。）"
            )
        );
    }

    if !p.series_clusters.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "Repeatable Series & Title Formulas",
                "可复用栏目与标题母版聚类"
            )
        );
        for cluster in &p.series_clusters {
            let _ = writeln!(
                out,
                "- **{}** ({} {}, {} {}, {:.2}x avg) -- {}",
                cluster.pattern_label,
                cluster.video_count,
                locale.pick("videos", "期"),
                locale.pick("median", "中位数"),
                format_compact_views(cluster.median_views),
                cluster.avg_multiplier,
                cluster.sample_titles.join(" / ")
            );
        }
    }

    if let Some(ref inf) = p.inflection {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick("Contemporary Breakout Inflection", "当代破圈拐点作")
        );
        let _ = writeln!(
            out,
            "- **{}** (`{}` | {})",
            inf.title, inf.video_id, inf.published_at
        );
        let _ = writeln!(
            out,
            "  - {}: {} ({:.2}x vs prior median {}) -> post median {} ({:.2}x baseline lift)",
            locale.pick("Breakout Trajectory", "破圈跃升轨迹"),
            format_compact_views(inf.views),
            inf.spike_vs_prior,
            format_compact_views(inf.prior_median_views),
            format_compact_views(inf.post_median_views),
            inf.baseline_lift_ratio
        );
    }

    if !p.recent_uploads.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "Recent Organic Long-Form Uploads (Top 20)",
                "近 20 期有机长片清单"
            )
        );
        let _ = writeln!(
            out,
            "| # | {} | {} | {} | {} | {} |",
            locale.pick("Title", "标题"),
            locale.pick("Views", "播放"),
            locale.pick("Mult", "倍数"),
            locale.pick("Len", "时长"),
            locale.pick("Published", "发布")
        );
        let _ = writeln!(out, "| ---: | :--- | ---: | ---: | ---: | :--- |");
        for (idx, v) in p.recent_uploads.iter().take(20).enumerate() {
            let safe_title = v.title.replace('|', "/");
            let _ = writeln!(
                out,
                "| {} | [{}]({}) | {} | {:.2}x | {} | {} |",
                idx + 1,
                safe_title,
                v.url,
                format_compact_views(v.views),
                v.outlier_multiplier,
                v.duration_fmt,
                v.published_at
            );
        }
    }

    out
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

const TITLE_NEG_EN: &[&str] = &[
    "stop", "never", "don't", "dont", "avoid", "mistake", "mistakes", "wrong", "worst", "killed",
    "trap", "scam", "failed", "failing", "dead", "ruined", "warning", "regret", "quit", "broken",
];

const TITLE_NEG_ZH: &[&str] = &[
    "别再",
    "千万别",
    "不要",
    "避坑",
    "误区",
    "陷阱",
    "失败",
    "骗局",
    "毁掉",
    "后悔",
    "踩坑",
    "致命",
    "别买",
    "别做",
];

const TITLE_STOPWORDS_EN: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "from", "your", "you", "how", "why", "what",
    "when", "are", "was", "were", "into", "about", "after", "before", "over", "under", "just",
    "really", "actually", "using", "used", "make", "makes", "made", "built", "build", "video",
    "youtube", "channel", "best", "most", "more", "than", "their", "they", "them", "have", "has",
    "had", "will", "would", "could", "should", "into", "onto", "only", "still", "every", "all",
];

fn analyze_title_signals(title: &str) -> TitlePackagingSignals {
    let has_number = title.chars().any(|c| c.is_ascii_digit());
    let has_question = title.contains('?') || title.contains('？');
    let has_brackets = (title.contains('(') && title.contains(')'))
        || (title.contains('[') && title.contains(']'))
        || (title.contains('（') && title.contains('）'))
        || (title.contains('【') && title.contains('】'));

    let has_neg_zh = TITLE_NEG_ZH.iter().any(|kw| title.contains(kw));
    let has_neg_en = !has_neg_zh && {
        let lower = title.to_ascii_lowercase();
        lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
            .map(|w| w.trim_matches('\''))
            .any(|w| TITLE_NEG_EN.contains(&w))
    };

    TitlePackagingSignals {
        char_count: title.chars().count(),
        has_number,
        has_question,
        has_negative_warning: has_neg_zh || has_neg_en,
        has_brackets,
    }
}

fn is_cjk_ideograph(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
    )
}

fn extract_title_topic_tokens(title: &str) -> HashSet<String> {
    let mut tokens = HashSet::new();

    // ASCII alphanumeric words (length >= 3, excluding generic stopwords)
    let lower = title.to_ascii_lowercase();
    for raw in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if raw.len() >= 3
            && !raw.bytes().all(|b| b.is_ascii_digit())
            && !TITLE_STOPWORDS_EN.contains(&raw)
        {
            tokens.insert(raw.to_owned());
        }
    }

    // CJK 2-char and 3-char overlapping grams from contiguous CJK runs
    let mut run: Vec<char> = Vec::new();
    let flush_cjk = |chars: &mut Vec<char>, out: &mut HashSet<String>| {
        if chars.len() >= 2 {
            for win in chars.windows(2) {
                let s: String = win.iter().collect();
                out.insert(s);
            }
        }
        chars.clear();
    };
    for ch in title.chars() {
        if is_cjk_ideograph(ch) {
            run.push(ch);
        } else {
            flush_cjk(&mut run, &mut tokens);
        }
    }
    flush_cjk(&mut run, &mut tokens);
    tokens
}

fn collapse_and_truncate(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", taken.trim_end())
    } else {
        taken
    }
}

fn compute_median_f64(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        round2(sorted[mid])
    } else {
        round2(f64::midpoint(sorted[mid - 1], sorted[mid]))
    }
}

/// Synthesizes a cross-video horizontal topic comparison brief across `2..=5` videos,
/// reusing cached transcripts, hot comments, chapters, and `Most Replayed` retention peaks at zero quota.
pub fn build_topic_comparison_brief(
    inputs: &[CompareVideoInput],
    locale: Locale,
    generated_at_unix: i64,
) -> CoreResult<TopicComparisonBrief> {
    let mut unique_ids = HashSet::new();
    let mut deduped: Vec<&CompareVideoInput> = Vec::with_capacity(inputs.len());
    for item in inputs {
        let vid = item.outlier.video_id.trim();
        if !vid.is_empty() && unique_ids.insert(vid.to_owned()) {
            deduped.push(item);
        }
    }

    if deduped.len() < MIN_COMPARE_VIDEOS || deduped.len() > MAX_COMPARE_VIDEOS {
        return Err(CoreError::InvalidInput(format!(
            "Topic comparison requires {MIN_COMPARE_VIDEOS} to {MAX_COMPARE_VIDEOS} distinct videos (received {})",
            deduped.len()
        )));
    }

    let mut dossiers = Vec::with_capacity(deduped.len());
    let mut all_views = Vec::with_capacity(deduped.len());
    let mut all_mults = Vec::with_capacity(deduped.len());
    let mut all_subs = Vec::with_capacity(deduped.len());
    let mut all_durations = Vec::with_capacity(deduped.len());
    let mut all_title_lens = Vec::with_capacity(deduped.len());

    let mut token_doc_freq: HashMap<String, usize> = HashMap::new();
    let mut hint_doc_freq: HashMap<ProductionHintKind, usize> = HashMap::new();
    let mut per_video_demands: Vec<Vec<AggregatedDemandTheme>> = Vec::with_capacity(deduped.len());
    let mut cross_hotspots: Vec<CrossVideoHotspot> = Vec::new();

    let mut videos_with_transcript = 0usize;
    let mut videos_with_comments = 0usize;
    let mut videos_with_heatmap = 0usize;
    let mut with_numbers_count = 0usize;
    let mut with_questions_count = 0usize;
    let mut with_negative_warnings_count = 0usize;
    let mut with_brackets_count = 0usize;
    let mut chapter_structured_count = 0usize;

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

        let has_transcript = !transcript.is_empty();
        let has_comments = !comments.is_empty();
        if has_transcript {
            videos_with_transcript += 1;
        }
        if has_comments {
            videos_with_comments += 1;
        }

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
        if !chapters.is_empty() {
            chapter_structured_count += 1;
        }

        let comment_insights = if comments.is_empty() {
            item.forensics
                .as_ref()
                .map_or_else(CommentInsights::default, |f| f.comment_insights.clone())
        } else {
            extract_comment_insights(comments, Some(v.duration_sec))
        };

        let pacing = item
            .forensics
            .as_ref()
            .and_then(|f| f.pacing.clone())
            .or_else(|| compute_pacing_telemetry(transcript));

        let production_hints = item
            .forensics
            .as_ref()
            .filter(|f| !f.production_hints.is_empty())
            .map_or_else(
                || extract_production_hints(v, &chapters, transcript),
                |f| f.production_hints.clone(),
            );
        for &hint in &production_hints {
            *hint_doc_freq.entry(hint).or_insert(0) += 1;
        }

        let retention_peaks = item
            .forensics
            .as_ref()
            .and_then(|f| f.heatmap.clone())
            .map_or_else(Vec::new, |mut curve| {
                bind_retention_peaks(&mut curve, transcript, &chapters, &comment_insights);
                curve.peak_windows
            });
        let has_heatmap = !retention_peaks.is_empty();
        if has_heatmap {
            videos_with_heatmap += 1;
        }

        for peak in retention_peaks.iter().take(2) {
            cross_hotspots.push(CrossVideoHotspot {
                source: "most_replayed".to_owned(),
                video_id: v.video_id.clone(),
                video_title: v.title.clone(),
                timestamp_sec: peak.peak_sec.max(0.0).floor() as u32,
                timestamp_label: peak.peak_timestamp_label(),
                strength_label: format!("{}% replay peak", peak.intensity_pct()),
                chapter_title: peak.chapter_title.clone(),
                excerpt: peak.transcript_excerpt.clone(),
            });
        }

        for anchor in comment_insights.timestamp_anchors.iter().take(2) {
            let spoken = find_transcript_excerpt_at(transcript, anchor.anchor_sec);
            let quote = anchor
                .sample_quotes
                .first()
                .map(|q| format!("@{}: {}", q.author, q.excerpt));
            cross_hotspots.push(CrossVideoHotspot {
                source: "comment_anchor".to_owned(),
                video_id: v.video_id.clone(),
                video_title: v.title.clone(),
                timestamp_sec: anchor.anchor_sec,
                timestamp_label: anchor.timestamp_label(),
                strength_label: format!(
                    "{} mentions / {} likes",
                    anchor.mention_count,
                    format_compact_views(anchor.total_likes)
                ),
                chapter_title: chapters
                    .iter()
                    .rfind(|c| c.start_sec <= anchor.anchor_sec)
                    .map(|c| c.title.clone()),
                excerpt: spoken.or(quote),
            });
        }

        let title_signals = analyze_title_signals(&v.title);
        if title_signals.has_number {
            with_numbers_count += 1;
        }
        if title_signals.has_question {
            with_questions_count += 1;
        }
        if title_signals.has_negative_warning {
            with_negative_warnings_count += 1;
        }
        if title_signals.has_brackets {
            with_brackets_count += 1;
        }
        for tok in extract_title_topic_tokens(&v.title) {
            *token_doc_freq.entry(tok).or_insert(0) += 1;
        }

        let (hook_segs, _) = partition_golden_hook(transcript);
        let golden_hook_excerpt = if hook_segs.is_empty() {
            None
        } else {
            let joined = hook_segs
                .iter()
                .map(|s| format!("[{}] {}", s.timestamp_label(), s.text.trim()))
                .collect::<Vec<_>>()
                .join(" ");
            Some(collapse_and_truncate(&joined, 420))
        };

        let opening_15s_excerpt = pacing
            .as_ref()
            .map(|p| p.opening_15s_excerpt.trim())
            .filter(|s| !s.is_empty())
            .map(|s| collapse_and_truncate(s, 220));

        let top_demands: Vec<_> = comment_insights
            .demand_signals
            .iter()
            .take(3)
            .cloned()
            .collect();

        let video_demand_themes: Vec<AggregatedDemandTheme> = comment_insights
            .demand_signals
            .iter()
            .take(4)
            .map(|sig| AggregatedDemandTheme {
                kind: sig.kind,
                source_video_id: v.video_id.clone(),
                source_video_title: v.title.clone(),
                author: sig.author.clone(),
                like_count: sig.like_count,
                reply_count: sig.reply_count,
                signal_score: sig.signal_score,
                excerpt: sig.excerpt.clone(),
            })
            .collect();
        per_video_demands.push(video_demand_themes);

        all_views.push(v.views);
        all_mults.push(v.outlier_multiplier);
        all_subs.push(v.subs);
        all_durations.push(v.duration_sec);
        all_title_lens.push(title_signals.char_count);

        dossiers.push(ComparedVideoDossier {
            index: idx + 1,
            video_id: v.video_id.clone(),
            url: v.url.clone(),
            thumbnail_url: v.thumbnail_url.clone(),
            title: v.title.clone(),
            channel_title: v.channel_title.clone(),
            channel_handle: v.channel_handle.clone(),
            subs: v.subs,
            views: v.views,
            median_views: v.median_views,
            outlier_multiplier: round2(v.outlier_multiplier),
            views_to_subs: round2(v.views_to_subs),
            views_per_day: v.views_per_day,
            duration_sec: v.duration_sec,
            duration_fmt: v.duration_fmt.clone(),
            published_at: v.published_at.clone(),
            content_style: v.content_style,
            title_signals,
            production_hints,
            study_note: item.study_note.clone(),
            opening_15s_excerpt,
            golden_hook_excerpt,
            chapters,
            retention_peaks,
            pacing,
            top_demands,
            has_cached_transcript: has_transcript,
            has_cached_comments: has_comments,
            has_cached_heatmap: has_heatmap,
        });
    }

    // Round-robin merge demands across videos so every compared video contributes audience pain points
    let mut shared_unmet_demands = Vec::new();
    let max_per_video = per_video_demands.iter().map(Vec::len).max().unwrap_or(0);
    for slot in 0..max_per_video {
        let mut slot_items: Vec<AggregatedDemandTheme> = per_video_demands
            .iter()
            .filter_map(|list| list.get(slot).cloned())
            .collect();
        slot_items.sort_by(|a, b| {
            b.signal_score
                .total_cmp(&a.signal_score)
                .then_with(|| b.like_count.cmp(&a.like_count))
        });
        shared_unmet_demands.extend(slot_items);
        if shared_unmet_demands.len() >= 12 {
            break;
        }
    }
    shared_unmet_demands.truncate(12);
    cross_hotspots.truncate(12);

    let mut shared_kw_pairs: Vec<(String, usize)> = token_doc_freq
        .into_iter()
        .filter(|(_, count)| *count >= 2)
        .collect();
    shared_kw_pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let shared_keywords: Vec<String> = shared_kw_pairs
        .into_iter()
        .take(10)
        .map(|(tok, _)| tok)
        .collect();

    let mut shared_hint_pairs: Vec<(ProductionHintKind, usize)> = hint_doc_freq
        .into_iter()
        .filter(|(_, count)| *count >= 2)
        .collect();
    shared_hint_pairs.sort_by_key(|a| std::cmp::Reverse(a.1));
    let shared_production_hints: Vec<ProductionHintKind> =
        shared_hint_pairs.into_iter().map(|(h, _)| h).collect();

    let n = dossiers.len();
    let min_dur = all_durations.iter().copied().min().unwrap_or(0);
    let max_dur = all_durations.iter().copied().max().unwrap_or(0);
    let avg_dur = if n == 0 {
        0
    } else {
        (all_durations.iter().map(|&d| u64::from(d)).sum::<u64>() / (n as u64)) as u32
    };
    let min_title = all_title_lens.iter().copied().min().unwrap_or(0);
    let max_title = all_title_lens.iter().copied().max().unwrap_or(0);
    let avg_title = if n == 0 {
        0.0
    } else {
        round2(all_title_lens.iter().sum::<usize>() as f64 / (n as f64))
    };

    let summary = ComparisonSummaryMetrics {
        median_views: compute_median_u64(&all_views).unwrap_or(0),
        max_views: all_views.iter().copied().max().unwrap_or(0),
        median_multiplier: compute_median_f64(&all_mults),
        max_multiplier: round2(all_mults.iter().copied().fold(0.0_f64, f64::max)),
        median_subs: compute_median_u64(&all_subs).unwrap_or(0),
        avg_duration_sec: avg_dur,
        min_duration_sec: min_dur,
        max_duration_sec: max_dur,
        videos_with_transcript,
        videos_with_comments,
        videos_with_heatmap,
    };

    let shared_packaging_patterns = PackagingComparisonMatrix {
        title_char_min: min_title,
        title_char_max: max_title,
        avg_title_chars: avg_title,
        duration_sec_min: min_dur,
        duration_sec_max: max_dur,
        avg_duration_sec: avg_dur,
        with_numbers_count,
        with_questions_count,
        with_negative_warnings_count,
        with_brackets_count,
        chapter_structured_count,
        shared_keywords,
        shared_production_hints,
    };

    let differentiation_angles = derive_differentiation_angles(
        &summary,
        &shared_packaging_patterns,
        &shared_unmet_demands,
        n,
        locale,
    );

    Ok(TopicComparisonBrief {
        platform: PLATFORM_YOUTUBE.to_owned(),
        video_count: n,
        generated_at_unix,
        summary,
        videos: dossiers,
        shared_packaging_patterns,
        shared_unmet_demands,
        cross_video_hotspots: cross_hotspots,
        differentiation_angles,
    })
}

fn derive_differentiation_angles(
    summary: &ComparisonSummaryMetrics,
    pkg: &PackagingComparisonMatrix,
    demands: &[AggregatedDemandTheme],
    total: usize,
    locale: Locale,
) -> Vec<String> {
    let mut angles = Vec::new();

    let dur_line = match locale {
        Locale::En => format!(
            "Runtime sweet spot across these {total} outliers is {} to {} (avg {}); target a tighter proof-dense cut unless your added audience gap justifies extra length.",
            format_duration(pkg.duration_sec_min),
            format_duration(pkg.duration_sec_max),
            format_duration(pkg.avg_duration_sec),
        ),
        Locale::ZhCn => format!(
            "这 {total} 条同主题爆款的时长集中在 {} -- {}（均值 {}）；若无新增硬核实证，建议控制在均值附近避免中段注水。",
            format_duration(pkg.duration_sec_min),
            format_duration(pkg.duration_sec_max),
            format_duration(pkg.avg_duration_sec),
        ),
    };
    angles.push(dur_line);

    if pkg.with_numbers_count * 2 >= total {
        angles.push(match locale {
            Locale::En => format!(
                "{}/{total} titles anchor on concrete numbers; keep numeric specificity in the title while reserving the 180px thumbnail for one stark visual contrast.",
                pkg.with_numbers_count
            ),
            Locale::ZhCn => format!(
                "{}/{total} 条标题使用了具体数字锚点；建议在标题保留量化反差，封面保持 0--4 字极简视觉主体避免图文复读。",
                pkg.with_numbers_count
            ),
        });
    } else if pkg.with_negative_warnings_count * 2 >= total {
        angles.push(match locale {
            Locale::En => format!(
                "{}/{total} titles use negative/warning framing; test a counter-angle showing a concrete repeatable system or surprising upside.",
                pkg.with_negative_warnings_count
            ),
            Locale::ZhCn => format!(
                "{}/{total} 条标题采用否定警示框架；可尝试差异化切入「已验证的正向解法/实测避坑对照」避开同质化。",
                pkg.with_negative_warnings_count
            ),
        });
    }

    let follow_ups = demands
        .iter()
        .filter(|d| d.kind == DemandSignalKind::FollowUpRequest)
        .count();
    let omissions = demands
        .iter()
        .filter(|d| d.kind == DemandSignalKind::OmissionOrDebate)
        .count();
    let questions = demands
        .iter()
        .filter(|d| d.kind == DemandSignalKind::UnansweredQuestion)
        .count();

    if !demands.is_empty() {
        angles.push(match locale {
            Locale::En => format!(
                "Mined {} cross-video audience gaps ({follow_ups} follow-up requests, {questions} unanswered questions, {omissions} omissions/debates) -- answer the top 2--3 directly inside your first 45 seconds.",
                demands.len()
            ),
            Locale::ZhCn => format!(
                "跨视频评论区共挖出 {} 条观众未满足痛点（{} 条催更延展、{} 条高频追问、{} 条遗漏争议）-- 直接把前 2--3 个痛点做成你下一期的主承诺与差异化爽点。",
                demands.len(),
                follow_ups,
                questions,
                omissions
            ),
        });
    }

    if summary.videos_with_transcript < total || summary.videos_with_comments < total {
        angles.push(match locale {
            Locale::En => format!(
                "Local cache coverage: {}/{total} transcripts, {}/{total} comment sets, {}/{total} Most Replayed curves (0 extra quota spent). Load missing items in the Inspector or run `outspike-cli inspect <id>` to enrich.",
                summary.videos_with_transcript,
                summary.videos_with_comments,
                summary.videos_with_heatmap
            ),
            Locale::ZhCn => format!(
                "当前本地缓存覆盖：{}/{total} 份逐字稿、{}/{total} 份高赞热评、{}/{total} 条 Most Replayed 留存曲线（本次 0 额外配额）。可在拆解台或运行 `outspike-cli inspect <id>` 补全缺失样本。",
                summary.videos_with_transcript,
                summary.videos_with_comments,
                summary.videos_with_heatmap
            ),
        });
    }

    angles
}

/// Serializes a [`TopicComparisonBrief`] as pretty-printed UTF-8 JSON.
pub fn serialize_comparison_brief_json(brief: &TopicComparisonBrief) -> CoreResult<String> {
    let mut payload = serde_json::to_string_pretty(brief)?;
    payload.push('\n');
    Ok(payload)
}

/// Renders a [`TopicComparisonBrief`] into a structured, zero-emoji Markdown briefing report.
pub fn render_comparison_brief_markdown(brief: &TopicComparisonBrief, locale: Locale) -> String {
    let mut out = String::with_capacity(6_144);

    let _ = writeln!(
        out,
        "# {}",
        locale.pick(
            "Outspike Multi-Video Topic Comparison Brief",
            "Outspike 多片横向对比选题简报"
        )
    );
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: {} | {}: {} | {}: {}x | {}: {} -- {}\n",
        locale.pick("Platform", "平台"),
        brief.platform,
        locale.pick("Videos Compared", "对比样本数"),
        brief.video_count,
        locale.pick("Median Views", "中位播放"),
        format_compact_views(brief.summary.median_views),
        locale.pick("Median Multiplier", "中位异常倍数"),
        brief.summary.median_multiplier,
        locale.pick("Duration Band", "片长区间"),
        format_duration(brief.summary.min_duration_sec),
        format_duration(brief.summary.max_duration_sec)
    );

    // 1. Side-by-side matrix
    let _ = writeln!(
        out,
        "## {}",
        locale.pick("1. Side-by-Side Outlier Scorecard", "1. 横向硬指标对照表")
    );
    let _ = writeln!(
        out,
        "| # | {} | {} | {} | {} | {} | {} | {} |",
        locale.pick("Title", "标题"),
        locale.pick("Channel (Subs)", "频道 (订阅)"),
        locale.pick("Views", "播放"),
        locale.pick("Mult", "倍数"),
        locale.pick("V/Sub", "播粉比"),
        locale.pick("Len", "时长"),
        locale.pick("Cached Signals", "已缓存信号")
    );
    let _ = writeln!(
        out,
        "| ---: | :--- | :--- | ---: | ---: | ---: | ---: | :--- |"
    );
    for v in &brief.videos {
        let safe_title = v.title.replace('|', "/");
        let mut sigs = Vec::new();
        if !v.chapters.is_empty() {
            sigs.push(format!("Ch:{}", v.chapters.len()));
        }
        if v.has_cached_transcript {
            sigs.push("Script".to_owned());
        }
        if v.has_cached_comments {
            sigs.push("Comments".to_owned());
        }
        if v.has_cached_heatmap {
            sigs.push(format!("Peaks:{}", v.retention_peaks.len()));
        }
        let sig_str = if sigs.is_empty() {
            "-".to_owned()
        } else {
            sigs.join(", ")
        };
        let _ = writeln!(
            out,
            "| {} | [{}]({}) | {} ({}) | {} | {:.2}x | {:.2}x | {} | {} |",
            v.index,
            safe_title,
            v.url,
            v.channel_title.replace('|', "/"),
            format_compact_views(v.subs),
            format_compact_views(v.views),
            v.outlier_multiplier,
            v.views_to_subs,
            v.duration_fmt,
            sig_str
        );
    }

    // 2. Shared packaging & structural patterns
    let pkg = &brief.shared_packaging_patterns;
    let _ = writeln!(
        out,
        "\n## {}",
        locale.pick(
            "2. Shared Packaging & Structural Patterns",
            "2. 共性包装与结构规律"
        )
    );
    let _ = writeln!(
        out,
        "- {}: {}--{} {} ({}: {:.1})",
        locale.pick("Title Length", "标题字数"),
        pkg.title_char_min,
        pkg.title_char_max,
        locale.pick("chars", "字符"),
        locale.pick("avg", "均值"),
        pkg.avg_title_chars
    );
    let _ = writeln!(
        out,
        "- {}: {}/{} {} | {}/{} {} | {}/{} {} | {}/{} {} | {}/{} {}",
        locale.pick("Title Framing", "标题手法分布"),
        pkg.with_numbers_count,
        brief.video_count,
        locale.pick("Numbers", "含数字"),
        pkg.with_questions_count,
        brief.video_count,
        locale.pick("Questions", "含问号"),
        pkg.with_negative_warnings_count,
        brief.video_count,
        locale.pick("Negative/Warning", "否定警示"),
        pkg.with_brackets_count,
        brief.video_count,
        locale.pick("Brackets", "含括号"),
        pkg.chapter_structured_count,
        brief.video_count,
        locale.pick("Official Chapters", "含官方章节")
    );
    if !pkg.shared_keywords.is_empty() {
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Overlapping Topic Keywords", "跨标题高频共现词"),
            pkg.shared_keywords.join(", ")
        );
    }
    if !pkg.shared_production_hints.is_empty() {
        let labels: Vec<&str> = pkg
            .shared_production_hints
            .iter()
            .map(|h| h.label(locale))
            .collect();
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Shared Production Format Hints", "共性制作形态提示"),
            labels.join(" | ")
        );
    }

    // 3. Per-video hooks, chapters & retention peaks
    let _ = writeln!(
        out,
        "\n## {}",
        locale.pick(
            "3. Per-Video Opening Hooks, Chapters & Retention Peaks",
            "3. 分片开场钩子、官方章节与留存波峰对照"
        )
    );
    for v in &brief.videos {
        let _ = writeln!(
            out,
            "\n### {}. {} (`{}` | {:.2}x | {})",
            v.index, v.title, v.video_id, v.outlier_multiplier, v.duration_fmt
        );
        let _ = writeln!(
            out,
            "- {}: {} | {}: {}",
            locale.pick("Thumbnail", "高清封面"),
            v.thumbnail_url,
            locale.pick("Channel", "频道"),
            v.channel_handle
        );
        if let Some(ref note) = v.study_note
            && !note.takeaway_note.trim().is_empty()
        {
            let _ = writeln!(
                out,
                "- {}: [{}] {}",
                locale.pick("Creator Note", "拉片笔记"),
                note.workflow_status.label(locale),
                note.takeaway_note.trim()
            );
        }
        if let Some(ref hook) = v.golden_hook_excerpt {
            let _ = writeln!(
                out,
                "- {}: {}",
                locale.pick("00:00-00:45 Golden Hook", "前 45 秒黄金钩子"),
                hook
            );
        } else {
            let _ = writeln!(
                out,
                "- {}: {}",
                locale.pick("00:00-00:45 Golden Hook", "前 45 秒黄金钩子"),
                locale.pick("(not cached locally yet)", "（本地尚未缓存逐字稿）")
            );
        }
        if !v.chapters.is_empty() {
            let outline: Vec<String> = v
                .chapters
                .iter()
                .map(|c| format!("[{}] {}", c.timestamp_label(), c.title))
                .collect();
            let _ = writeln!(
                out,
                "- {}: {}",
                locale.pick("Chapters", "官方章节"),
                outline.join(" -> ")
            );
        }
        if !v.retention_peaks.is_empty() {
            let _ = writeln!(
                out,
                "- {}:",
                locale.pick("Most Replayed Peaks", "Most Replayed 留存波峰")
            );
            for pk in v.retention_peaks.iter().take(3) {
                let spoken = pk
                    .transcript_excerpt
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map_or_else(String::new, |s| format!(" -- \"{}\"", s.trim()));
                let _ = writeln!(
                    out,
                    "  - #{}: [{}] ({}%){}",
                    pk.rank,
                    pk.time_range_label(),
                    pk.intensity_pct(),
                    spoken
                );
            }
        }
    }

    // 4. Cross-video audience unmet demands
    let _ = writeln!(
        out,
        "\n## {}",
        locale.pick(
            "4. Cross-Video Unmet Audience Demands & Pain Points",
            "4. 跨片评论区聚合：观众共同未满足痛点与催更矿脉"
        )
    );
    if brief.shared_unmet_demands.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No cached audience comments available across the selected videos yet.)",
                "（所选视频本地尚无已缓存高赞热评；可在拆解台拉取热评后再次零配额生成。）"
            )
        );
    } else {
        for d in &brief.shared_unmet_demands {
            let _ = writeln!(
                out,
                "- [{} | {} likes, {} replies | `{}`] @{}: {}",
                d.kind.label(locale),
                format_compact_views(d.like_count),
                d.reply_count,
                d.source_video_id,
                d.author,
                d.excerpt
            );
        }
    }

    if !brief.cross_video_hotspots.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "5. Cross-Video High-Resonance Moments",
                "5. 跨片高共鸣/高回看瞬间"
            )
        );
        for hs in &brief.cross_video_hotspots {
            let ex = hs.excerpt.as_deref().map_or_else(String::new, |s| {
                format!(" -- \"{}\"", collapse_and_truncate(s, 180))
            });
            let _ = writeln!(
                out,
                "- `{}` [{}] ({} | {}){}",
                hs.video_id, hs.timestamp_label, hs.source, hs.strength_label, ex
            );
        }
    }

    // 6. Differentiation checklist
    if !brief.differentiation_angles.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "6. Evidence-Backed Differentiation Notes",
                "6. 基于实证的差异化定题切入建议"
            )
        );
        for line in &brief.differentiation_angles {
            let _ = writeln!(out, "- {line}");
        }
    }

    out
}

/// Builds a ready-to-paste bilingual AI Differentiation & Next-Video Synthesis Prompt from a [`TopicComparisonBrief`].
pub fn build_comparison_ai_prompt(
    brief: &TopicComparisonBrief,
    target_niche: Option<&str>,
    locale: Locale,
) -> String {
    let md_brief = render_comparison_brief_markdown(brief, locale);
    let niche = target_niche
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            locale.pick(
                "my creator channel / next episode topic",
                "我的频道 / 下一期准备开拍的选题方向",
            )
        });

    match locale {
        Locale::En => format!(
            "# Role: YouTube Multi-Outlier Topic Strategist & Packaging Architect\n\
             You are analyzing **{count} proven YouTube outliers** side-by-side to eliminate single-video survivor bias and synthesize a superior, differentiated next episode for **{niche}**.\n\n\
             {md_brief}\n\
             ## Required Differentiation Deliverables\n\
             1. **Validated Core Demand (Zero Survivor Bias)**: What underlying curiosity, pain point, or desire consistently pulled views across all {count} videos, independent of individual creator luck?\n\
             2. **Packaging White Space (Title x 180px Thumbnail)**: Identify what every incumbent repeated in titles/thumbnails and design **3 differentiated [180px Visual Concept + Anti-Parrot Title]** options that stand out in the same feed.\n\
             3. **Exploit Unmet Comment Gaps**: Turn the cross-video audience questions, follow-up requests, and omissions above into the #1 unfair value advantage of my episode.\n\
             4. **Winning Act-by-Act StoryBlueprint (No Stiff Script Templates)**: Outline a 5-act psychological intent blueprint (00:00-00:45 click-confirmation hook through final payoff), specifying what proof asset each act needs and how to beat the incumbents' retention peaks.\n",
            count = brief.video_count,
        ),
        Locale::ZhCn => format!(
            "# 角色设定：YouTube 多片横向定题与差异化包装总策划\n\
             请基于下方 **{count} 条已验证低粉爆款** 的横向对照证据包，剔除单片幸存者偏差，面向【**{niche}**】输出一套稳赢现有竞品的下一期差异化选题与结构方案。\n\n\
             {md_brief}\n\
             ## 必须输出的四项差异化定题交付物\n\
             1. **剥离幸存者偏差后的真需求共识**：这 {count} 条爆款共同验证了观众哪一个核心刚需/好奇缺口，剔除掉单一作者的偶然红利？\n\
             2. **信息流包装空白区（封面 x 标题反同质化）**：指出这 {count} 条竞品在标题句式与封面套路上的趋同点，给出 **3 组差异化【180px 手机端极简封面锚点 + 不复读互补标题】** 方案。\n\
             3. **评论区未满足痛点绝杀**：从上方跨视频聚合的观众追问、催更与遗漏争议中，提炼 2--3 个现有爆款都没讲透的增量价值点，作为我这一期的核心卖点。\n\
             4. **分幕心理意图蓝图（拒绝死板话术模板）**：输出一份 5 幕叙事意图蓝图（覆盖前 15 秒兑现、前 45 秒留存开环、中段实证升级、高潮波峰与结尾收束），明确每幕的心理抓手与所需实证画面素材。\n",
            count = brief.video_count,
        ),
    }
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

fn infer_act_intent(
    idx: usize,
    total_acts: usize,
    label: &str,
    has_top_peak: bool,
) -> ActIntentKind {
    if idx == 0 {
        return ActIntentKind::ClickConfirmationHook;
    }
    if idx + 1 == total_acts {
        return ActIntentKind::ResolutionAndNextLoop;
    }
    let lower = label.to_ascii_lowercase();
    let is_twist = [
        "mistake", "problem", "catch", "twist", "flaw", "trap", "warning", "fail", "wrong", "but ",
        "误区", "反转", "坑", "问题", "陷阱", "转折", "代价",
    ]
    .iter()
    .any(|kw| lower.contains(kw) || label.contains(kw));
    if is_twist {
        return ActIntentKind::TurningPointOrTwist;
    }
    if has_top_peak {
        return ActIntentKind::PeakPayoff;
    }
    if idx == 1 && total_acts >= 4 {
        return ActIntentKind::SetupAndStakes;
    }
    ActIntentKind::EscalationAndProof
}

fn choose_visual_carriers(
    intent: ActIntentKind,
    hints: &[ProductionHintKind],
) -> Vec<VisualCarrierKind> {
    let has_screen = hints.contains(&ProductionHintKind::ScreenCaptureOrDemo);
    let has_data = hints.contains(&ProductionHintKind::CaseStudyOrDataDeck);
    let has_field = hints.contains(&ProductionHintKind::FieldOrHandsOnTest);

    let mut carriers = match intent {
        ActIntentKind::ClickConfirmationHook => {
            vec![
                VisualCarrierKind::FaceToCameraAnchor,
                VisualCarrierKind::BeforeAfterComparison,
            ]
        }
        ActIntentKind::SetupAndStakes => {
            vec![
                VisualCarrierKind::CaseTimelineOrBroll,
                VisualCarrierKind::DataChartOrProofCard,
            ]
        }
        ActIntentKind::EscalationAndProof => {
            if has_screen {
                vec![
                    VisualCarrierKind::ScreenDemoOrWalkthrough,
                    VisualCarrierKind::DataChartOrProofCard,
                ]
            } else if has_field {
                vec![
                    VisualCarrierKind::BeforeAfterComparison,
                    VisualCarrierKind::CaseTimelineOrBroll,
                ]
            } else {
                vec![
                    VisualCarrierKind::DataChartOrProofCard,
                    VisualCarrierKind::CaseTimelineOrBroll,
                ]
            }
        }
        ActIntentKind::TurningPointOrTwist => {
            vec![
                VisualCarrierKind::BeforeAfterComparison,
                VisualCarrierKind::FaceToCameraAnchor,
            ]
        }
        ActIntentKind::PeakPayoff => {
            if has_data {
                vec![
                    VisualCarrierKind::DataChartOrProofCard,
                    VisualCarrierKind::BeforeAfterComparison,
                ]
            } else if has_screen {
                vec![
                    VisualCarrierKind::ScreenDemoOrWalkthrough,
                    VisualCarrierKind::BeforeAfterComparison,
                ]
            } else {
                vec![
                    VisualCarrierKind::BeforeAfterComparison,
                    VisualCarrierKind::DataChartOrProofCard,
                ]
            }
        }
        ActIntentKind::ResolutionAndNextLoop => {
            vec![
                VisualCarrierKind::SummaryChecklistCard,
                VisualCarrierKind::FaceToCameraAnchor,
            ]
        }
    };

    if has_screen
        && !carriers.contains(&VisualCarrierKind::ScreenDemoOrWalkthrough)
        && carriers.len() < 3
    {
        carriers.push(VisualCarrierKind::ScreenDemoOrWalkthrough);
    }
    carriers
}

fn build_act_tension_focus(
    intent: ActIntentKind,
    label: &str,
    has_peak: bool,
    locale: Locale,
) -> String {
    if has_peak {
        return match locale {
            Locale::En => format!(
                "Verified replay magnet around '{label}': preserve a crisp visual payoff and concrete evidence here."
            ),
            Locale::ZhCn => format!(
                "「{label}」包含已验证的高频回看波峰：务必在此幕配置最清晰的视觉证据或对比结论。"
            ),
        };
    }
    match (intent, locale) {
        (ActIntentKind::ClickConfirmationHook, Locale::En) => {
            "Confirm the viewer clicked the right video in <=15s and frame the central stakes."
                .to_owned()
        }
        (ActIntentKind::ClickConfirmationHook, Locale::ZhCn) => {
            "15 秒内确认观众没有点错片，直给反差结果并立住本片主悬念。".to_owned()
        }
        (ActIntentKind::SetupAndStakes, Locale::En) => {
            format!("Frame why '{label}' matters before walking into solutions.")
        }
        (ActIntentKind::SetupAndStakes, Locale::ZhCn) => {
            format!("在给出解法前，先把「{label}」背后的现实代价和卡点讲透。")
        }
        (ActIntentKind::EscalationAndProof, Locale::En) => {
            format!("Prove '{label}' with tangible artifacts rather than abstract claims.")
        }
        (ActIntentKind::EscalationAndProof, Locale::ZhCn) => {
            format!("围绕「{label}」用实测画面、数字或案例实证推进，避免空泛说教。")
        }
        (ActIntentKind::TurningPointOrTwist, Locale::En) => {
            format!("Re-energize attention at '{label}' by contrasting expectation vs reality.")
        }
        (ActIntentKind::TurningPointOrTwist, Locale::ZhCn) => {
            format!("在「{label}」制造预期与现实的反差转折，重新拉起中段注意力。")
        }
        (ActIntentKind::PeakPayoff, Locale::En) => {
            format!("Close the primary curiosity loop inside '{label}' with unambiguous proof.")
        }
        (ActIntentKind::PeakPayoff, Locale::ZhCn) => {
            format!("在「{label}」集中回收开场主悬念，交付最硬核的结果与方法。")
        }
        (ActIntentKind::ResolutionAndNextLoop, Locale::En) => {
            "End swiftly after delivering the takeaway; point naturally to the next audience question."
                .to_owned()
        }
        (ActIntentKind::ResolutionAndNextLoop, Locale::ZhCn) => {
            "干脆收尾并提炼行动清单，顺势引出观众评论区最关心的下一步话题。".to_owned()
        }
    }
}

/// Condenses an oversized chapter list (> 8 micro-chapters) into <= 8 balanced acts while
/// preserving chronological coverage from `0` to `total_duration_sec`.
fn normalize_chapter_windows(
    chapters: &[VideoChapter],
    total_duration_sec: u32,
) -> Vec<(u32, u32, String)> {
    let raw: Vec<(u32, u32, String)> = chapters
        .iter()
        .enumerate()
        .map(|(idx, ch)| {
            let start = ch.start_sec;
            let end = ch
                .end_sec
                .or_else(|| chapters.get(idx + 1).map(|next| next.start_sec))
                .unwrap_or(total_duration_sec)
                .max(start.saturating_add(1));
            (start, end, ch.title.clone())
        })
        .collect();

    if raw.len() <= 8 {
        return raw;
    }

    // Keep first chapter + last chapter distinct, and merge middle chapters pairwise into 6 buckets.
    let mut merged = Vec::with_capacity(8);
    merged.push(raw[0].clone());
    let middle = &raw[1..raw.len() - 1];
    let group_size = middle.len().div_ceil(6);
    for chunk in middle.chunks(group_size) {
        let start = chunk[0].0;
        let end = chunk[chunk.len() - 1].1;
        let label = if chunk.len() == 1 {
            chunk[0].2.clone()
        } else {
            format!("{} + {}", chunk[0].2, chunk[chunk.len() - 1].2)
        };
        merged.push((start, end, label));
    }
    merged.push(raw[raw.len() - 1].clone());
    merged
}

/// Synthesizes a [`StoryBlueprint`] narrative intent contract from a [`VideoInspectReport`].
/// Always sets `platform = "youtube"` and never locks verbatim sentence templates.
pub fn build_story_blueprint(report: &VideoInspectReport, locale: Locale) -> StoryBlueprint {
    let v = &report.video;
    let total_dur = v.duration_sec.max(60);
    let title_sig = analyze_title_signals(&v.title);

    let opening_15s_present = report
        .pacing
        .as_ref()
        .is_some_and(|p| !p.opening_15s_excerpt.trim().is_empty())
        || !report.golden_hook_transcript.is_empty();

    let click_promise_summary = match locale {
        Locale::En => format!(
            "Title ({} chars) + cover promise a clear payoff on \"{}\" (validated at {:.2}x channel median); confirm this premise inside 00:00--00:15 without preamble.",
            title_sig.char_count, v.title, v.outlier_multiplier
        ),
        Locale::ZhCn => format!(
            "标题（{} 字）与封面共同锚定「{}」的核心回报（已验证跑出频道中位数 {:.2}x）；必须在 00:00--00:15 直接兑现预期、零铺垫切入。",
            title_sig.char_count, v.title, v.outlier_multiplier
        ),
    };

    let packaging_hypothesis = PackagingHypothesis {
        reference_title: v.title.clone(),
        reference_thumbnail_url: v.thumbnail_url.clone(),
        title_char_count: title_sig.char_count,
        has_number_anchor: title_sig.has_number,
        has_question_framing: title_sig.has_question,
        has_warning_contrast: title_sig.has_negative_warning,
        click_promise_summary,
        opening_15s_confirmation_present: opening_15s_present,
    };

    let peaks: &[RetentionPeakWindow] = report
        .heatmap
        .as_ref()
        .map_or(&[], |h| h.peak_windows.as_slice());

    let (act_derivation_mode, raw_windows): (&str, Vec<(u32, u32, String)>) =
        if report.chapters.len() >= 2 {
            (
                "official_chapters",
                normalize_chapter_windows(&report.chapters, total_dur),
            )
        } else if !peaks.is_empty() || !report.transcript.is_empty() {
            let hook_end = 45_u32.min((total_dur / 5).max(15));
            let p2 = ((f64::from(total_dur) * 0.30).round() as u32).max(hook_end + 15);
            let p3 = ((f64::from(total_dur) * 0.65).round() as u32).max(p2 + 15);
            let p4 = ((f64::from(total_dur) * 0.88).round() as u32)
                .max(p3 + 15)
                .min(total_dur.saturating_sub(10).max(p3 + 1));
            (
                "retention_peaks_and_arc",
                vec![
                    (
                        0,
                        hook_end,
                        locale
                            .pick("Opening Hook & Click Payoff", "黄金开场与点击承诺兑现")
                            .to_owned(),
                    ),
                    (
                        hook_end,
                        p2,
                        locale
                            .pick("Context, Baseline & Stakes", "背景基线与痛点铺垫")
                            .to_owned(),
                    ),
                    (
                        p2,
                        p3,
                        locale
                            .pick("Core Proof & Escalation", "核心实证与层层拆解")
                            .to_owned(),
                    ),
                    (
                        p3,
                        p4,
                        locale
                            .pick("Peak Reveal & Turning Point", "关键转折与高光爆发")
                            .to_owned(),
                    ),
                    (
                        p4,
                        total_dur,
                        locale
                            .pick("Synthesis & Next Loop", "结论收束与延展伏笔")
                            .to_owned(),
                    ),
                ],
            )
        } else {
            let hook_end = 45_u32.min((total_dur / 6).max(15));
            let setup_end = ((f64::from(total_dur) * 0.30).round() as u32).max(hook_end + 15);
            let body_end = ((f64::from(total_dur) * 0.84).round() as u32)
                .max(setup_end + 15)
                .min(total_dur.saturating_sub(10).max(setup_end + 1));
            (
                "duration_arc_fallback",
                vec![
                    (
                        0,
                        hook_end,
                        locale
                            .pick("Opening Hook & Click Payoff", "黄金开场与点击承诺兑现")
                            .to_owned(),
                    ),
                    (
                        hook_end,
                        setup_end,
                        locale
                            .pick("Context & Core Stakes", "背景建立与冲突赌注")
                            .to_owned(),
                    ),
                    (
                        setup_end,
                        body_end,
                        locale
                            .pick("Proof Escalation & Core Payoff", "核心拆解、实证与高潮回报")
                            .to_owned(),
                    ),
                    (
                        body_end,
                        total_dur,
                        locale
                            .pick("Resolution & Actionable Takeaway", "收束闭环与行动清单")
                            .to_owned(),
                    ),
                ],
            )
        };

    let top_peak_sec: Option<u32> = peaks.first().map(|p| p.peak_sec.max(0.0).floor() as u32);
    let total_acts = raw_windows.len();
    let mut acts = Vec::with_capacity(total_acts);

    for (idx, (start_sec, end_sec, label)) in raw_windows.into_iter().enumerate() {
        let clamped_end = end_sec.max(start_sec.saturating_add(1)).min(total_dur);
        let dur = clamped_end.saturating_sub(start_sec).max(1);
        let budget_pct = round2((f64::from(dur) / f64::from(total_dur)) * 100.0);

        let mut evidence_refs = Vec::new();
        let mut max_peak_pct: Option<u32> = None;

        if idx == 0
            && let Some(ref p) = report.pacing
            && !p.opening_15s_excerpt.trim().is_empty()
        {
            evidence_refs.push(BlueprintEvidenceRef {
                source: "opening_15s".to_owned(),
                timestamp_sec: 0,
                timestamp_label: "00:00".to_owned(),
                metric_note: format!(
                    "{} {}",
                    p.opening_15s_units,
                    locale.pick("spoken units in first 15s", "前15秒字词")
                ),
                excerpt: Some(collapse_and_truncate(&p.opening_15s_excerpt, 200)),
            });
        }

        for peak in peaks {
            let pk_sec = peak.peak_sec.max(0.0).floor() as u32;
            let in_act = (idx + 1 == total_acts || pk_sec < clamped_end) && pk_sec >= start_sec;
            if in_act {
                let pct = peak.intensity_pct();
                max_peak_pct = Some(max_peak_pct.map_or(pct, |cur| cur.max(pct)));
                evidence_refs.push(BlueprintEvidenceRef {
                    source: "most_replayed_peak".to_owned(),
                    timestamp_sec: pk_sec,
                    timestamp_label: peak.peak_timestamp_label(),
                    metric_note: format!("Peak #{} ({pct}% replay intensity)", peak.rank),
                    excerpt: peak
                        .transcript_excerpt
                        .as_deref()
                        .map(|s| collapse_and_truncate(s, 200)),
                });
            }
        }

        for anchor in &report.comment_insights.timestamp_anchors {
            let in_act = (idx + 1 == total_acts || anchor.anchor_sec < clamped_end)
                && anchor.anchor_sec >= start_sec;
            if in_act {
                let spoken = find_transcript_excerpt_at(&report.transcript, anchor.anchor_sec);
                let quote = anchor
                    .sample_quotes
                    .first()
                    .map(|q| format!("@{}: {}", q.author, q.excerpt));
                evidence_refs.push(BlueprintEvidenceRef {
                    source: "comment_timestamp".to_owned(),
                    timestamp_sec: anchor.anchor_sec,
                    timestamp_label: anchor.timestamp_label(),
                    metric_note: format!(
                        "{} mentions / {} likes",
                        anchor.mention_count,
                        format_compact_views(anchor.total_likes)
                    ),
                    excerpt: spoken.or(quote).map(|s| collapse_and_truncate(&s, 200)),
                });
            }
        }

        let contains_top_peak = top_peak_sec
            .is_some_and(|pk| (idx + 1 == total_acts || pk < clamped_end) && pk >= start_sec);
        let intent_kind = infer_act_intent(idx, total_acts, &label, contains_top_peak);
        let psychological_intent = intent_kind.default_intent_guidance(locale).to_owned();
        let visual_carriers = choose_visual_carriers(intent_kind, &report.production_hints);
        let viewer_tension_focus =
            build_act_tension_focus(intent_kind, &label, max_peak_pct.is_some(), locale);

        acts.push(StoryAct {
            act_index: idx + 1,
            label,
            intent_kind,
            psychological_intent,
            start_sec,
            end_sec: clamped_end,
            duration_budget_pct: budget_pct,
            visual_carriers,
            viewer_tension_focus,
            evidence_refs,
            retention_peak_intensity_pct: max_peak_pct,
        });
    }

    let guardrails = match locale {
        Locale::En => vec![
            "Use each act's psychological intent and proof carrier as structural scaffolding -- write spoken lines in your own natural voice rather than filling stiff sentence templates.".to_owned(),
            "Verify your opening 00:00--00:15 directly confirms the thumbnail and title promise before introducing backstory.".to_owned(),
            "Weave at least 1--2 unmet audience demands from the source comments into your escalation or payoff acts to surpass the reference video.".to_owned(),
        ],
        Locale::ZhCn => vec![
            "本蓝图只锁定分幕心理意图、时长预算与视觉实证载体，绝不锁死逐字台词 -- 请用你自己的自然口语表达，避免套壳翻译腔。".to_owned(),
            "务必核验前 00:00--00:15 口播是否立刻承接封面与标题悬念，不要用冗长自我介绍消耗留存。".to_owned(),
            "至少将评论区 1--2 条观众未满足痛点吸收进中段证据升级或高潮幕，形成对原片的实质超越。".to_owned(),
        ],
    };

    StoryBlueprint {
        schema_version: STORY_BLUEPRINT_SCHEMA_VERSION.to_owned(),
        platform: PLATFORM_YOUTUBE.to_owned(),
        source_video_id: v.video_id.clone(),
        source_url: v.url.clone(),
        source_channel_title: v.channel_title.clone(),
        source_channel_handle: v.channel_handle.clone(),
        outlier_multiplier: round2(v.outlier_multiplier),
        views_to_subs: round2(v.views_to_subs),
        total_duration_sec: total_dur,
        total_duration_fmt: v.duration_fmt.clone(),
        act_derivation_mode: act_derivation_mode.to_owned(),
        packaging_hypothesis,
        production_hints: report.production_hints.clone(),
        pacing_reference: report.pacing.clone(),
        sponsor_summary: report.sponsor_summary.clone(),
        acts,
        audience_unmet_demands: report.comment_insights.demand_signals.clone(),
        creator_study_note: report.study_note.clone(),
        guardrails,
        generated_at_unix: report.generated_at_unix,
    }
}

/// Renders a [`StoryBlueprint`] into clean, creator-friendly Markdown (zero Emoji, zero locked verbatim templates).
pub fn render_story_blueprint_markdown(bp: &StoryBlueprint, locale: Locale) -> String {
    let mut out = String::with_capacity(4_096);

    let _ = writeln!(
        out,
        "# {}: {}",
        locale.pick("StoryBlueprint", "分幕叙事意图蓝图 (StoryBlueprint)"),
        bp.packaging_hypothesis.reference_title
    );
    let _ = writeln!(
        out,
        "\n> `schema`: `{}` | `platform`: `{}` | {}: `{}` | {}: {}x | {}: {} | {}: `{}`\n",
        bp.schema_version,
        bp.platform,
        locale.pick("Source", "参考原片"),
        bp.source_video_id,
        locale.pick("Outlier", "异常倍数"),
        bp.outlier_multiplier,
        locale.pick("Runtime", "总时长"),
        bp.total_duration_fmt,
        locale.pick("Act Mode", "分幕依据"),
        bp.act_derivation_mode
    );

    let _ = writeln!(
        out,
        "## {}",
        locale.pick(
            "1. Packaging Hypothesis & Click Promise",
            "1. 包装假设与点击承诺"
        )
    );
    let _ = writeln!(
        out,
        "- {}: {}",
        locale.pick("Source URL", "原片链接"),
        bp.source_url
    );
    let _ = writeln!(
        out,
        "- {}: {}",
        locale.pick("Reference Thumbnail", "参考封面"),
        bp.packaging_hypothesis.reference_thumbnail_url
    );
    let _ = writeln!(
        out,
        "- {}: {}",
        locale.pick("Click Promise", "点击预期"),
        bp.packaging_hypothesis.click_promise_summary
    );
    if !bp.production_hints.is_empty() {
        let hints: Vec<&str> = bp
            .production_hints
            .iter()
            .map(|h| h.label(locale))
            .collect();
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Production Format Hints", "制作形态参考"),
            hints.join(" | ")
        );
    }

    let _ = writeln!(
        out,
        "\n## {}",
        locale.pick(
            "2. Act-by-Act Psychological Intent & Visual Carriers",
            "2. 分幕心理意图、时长预算与视觉载体"
        )
    );
    for act in &bp.acts {
        let peak_badge = act
            .retention_peak_intensity_pct
            .map_or_else(String::new, |pct| format!(" | Peak {pct}%"));
        let _ = writeln!(
            out,
            "\n### Act {} -- {} ([{} - {}] | {:.1}% | {}{})",
            act.act_index,
            act.label,
            format_duration(act.start_sec),
            format_duration(act.end_sec),
            act.duration_budget_pct,
            act.intent_kind.label(locale),
            peak_badge
        );
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Psychological Intent", "心理意图"),
            act.psychological_intent
        );
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Viewer Tension Focus", "留存抓手"),
            act.viewer_tension_focus
        );
        let carriers: Vec<&str> = act
            .visual_carriers
            .iter()
            .map(|c| c.label(locale))
            .collect();
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Visual Carriers", "推荐视觉载体"),
            carriers.join(" + ")
        );
        if !act.evidence_refs.is_empty() {
            let _ = writeln!(
                out,
                "- {}:",
                locale.pick("Verified Evidence Anchors", "已验证留存/评论证据")
            );
            for ev in &act.evidence_refs {
                let ex = ev
                    .excerpt
                    .as_deref()
                    .map_or_else(String::new, |s| format!(" -- \"{s}\""));
                let _ = writeln!(
                    out,
                    "  - `[{}]` `{}` ({}){}",
                    ev.timestamp_label, ev.source, ev.metric_note, ex
                );
            }
        }
    }

    if !bp.audience_unmet_demands.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "3. Audience Unmet Demands to Absorb into Your Version",
                "3. 建议吸收进新版视频的观众未满足需求"
            )
        );
        for sig in &bp.audience_unmet_demands {
            let _ = writeln!(
                out,
                "- [{} | {} likes, {} replies] @{}: {}",
                sig.kind.label(locale),
                format_compact_views(sig.like_count),
                sig.reply_count,
                sig.author,
                sig.excerpt
            );
        }
    }

    if !bp.guardrails.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "4. Anti-Template Adaptation Guardrails",
                "4. 改编防套壳护栏"
            )
        );
        for g in &bp.guardrails {
            let _ = writeln!(out, "- {g}");
        }
    }

    out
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

/// Renders an [`AtomSearchReport`] as clean Markdown.
pub fn render_atom_search_markdown(report: &AtomSearchReport, locale: Locale) -> String {
    let mut out = String::with_capacity(2_048);
    let _ = writeln!(
        out,
        "# {}",
        locale.pick(
            "Outspike Local Atoms & Study Notes Search",
            "Outspike 本地爆款元件与复盘笔记检索"
        )
    );

    let mut filter_parts = BTreeMap::new();
    if let Some(ref k) = report.filters.kind {
        filter_parts.insert("kind", k.clone());
    }
    if let Some(ref t) = report.filters.tag {
        filter_parts.insert("tag", t.clone());
    }
    if let Some(st) = report.filters.status {
        filter_parts.insert("status", st.as_code().to_owned());
    }
    if let Some(ref q) = report.filters.query {
        filter_parts.insert("query", q.clone());
    }
    let filter_desc = if filter_parts.is_empty() {
        locale.pick("all local records", "全部本地记录").to_owned()
    } else {
        filter_parts
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let _ = writeln!(
        out,
        "\n> {}: {} | {}: {}\n",
        locale.pick("Filters", "检索条件"),
        filter_desc,
        locale.pick("Total Matches", "命中条数"),
        report.total_matches
    );

    if !report.atoms.is_empty() {
        let _ = writeln!(
            out,
            "## {} ({})",
            locale.pick("Atomic Swipe Library", "原子级爆款元件"),
            report.atoms.len()
        );
        for atom in &report.atoms {
            let mult = atom
                .outlier_multiplier
                .map_or_else(String::new, |m| format!(" | {:.2}x", round2(m)));
            let tags = if atom.tags.is_empty() {
                String::new()
            } else {
                format!(" | tags: {}", atom.tags.join(", "))
            };
            let _ = writeln!(
                out,
                "- **[{}]** `{}` (`{}`{}){} -- {}",
                atom.atom_kind.label(locale),
                atom.title_or_template,
                atom.id,
                mult,
                tags,
                collapse_and_truncate(&atom.content_body, 220)
            );
            if !atom.takeaway_note.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "  - {}: {}",
                    locale.pick("Note", "备注"),
                    atom.takeaway_note.trim()
                );
            }
        }
    }

    if !report.study_notes.is_empty() {
        let _ = writeln!(
            out,
            "\n## {} ({})",
            locale.pick("Video Study Notes", "单视频复盘笔记"),
            report.study_notes.len()
        );
        for note in &report.study_notes {
            let title = note
                .video_title
                .as_deref()
                .unwrap_or(note.video_id.as_str());
            let mult = note
                .outlier_multiplier
                .map_or_else(String::new, |m| format!(" | {:.2}x", round2(m)));
            let tags = if note.tags.is_empty() {
                String::new()
            } else {
                format!(" | tags: {}", note.tags.join(", "))
            };
            let _ = writeln!(
                out,
                "- **[{}]** {} (`{}`{}){}",
                note.workflow_status.label(locale),
                title,
                note.video_id,
                mult,
                tags
            );
            if !note.takeaway_note.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "  - {}: {}",
                    locale.pick("Takeaway", "复盘要点"),
                    note.takeaway_note.trim()
                );
            }
        }
    }

    if report.total_matches == 0 {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No matching atoms or study notes found in local SQLite.)",
                "（本地 SQLite 中未检索到匹配的元件或复盘笔记。）"
            )
        );
    }

    out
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

fn format_cli_age_compact(v: &VideoOutlier) -> String {
    let h = v.effective_age_hours();
    if h > 0.0 && h < 48.0 {
        format!("{h:.1}h")
    } else {
        format!("{}d", v.age_days.round() as u32)
    }
}

/// Renders a [`WatchlistHotReport`] as clean, zero-emoji Markdown.
pub fn render_watchlist_hot_markdown(report: &WatchlistHotReport, locale: Locale) -> String {
    let mut out = String::with_capacity(4_096);
    let _ = writeln!(
        out,
        "# {}",
        locale.pick("Outspike Watchlist Hot Feed", "Outspike 分组频道热点雷达")
    );
    let group_label = report
        .group
        .as_deref()
        .unwrap_or_else(|| locale.pick("All Groups", "全部分组"));
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: `{}d` | {}: {} | {}: {} | {}: {} | {}: {} | {}: {}\n",
        locale.pick("Source", "数据来源"),
        report.data_source,
        locale.pick("Window", "窗口"),
        report.days,
        locale.pick("Group", "分组"),
        group_label,
        locale.pick("Duration", "时长"),
        report.duration_mode.label(locale),
        locale.pick("Sort", "排序"),
        report.sort_by.label(locale),
        locale.pick("Channels", "频道数"),
        report.tracked_channel_count,
        locale.pick("Videos", "视频数"),
        report.video_count
    );

    if !report.rss_failed_channels.is_empty() {
        let _ = writeln!(
            out,
            "- {}: {} ({})\n",
            locale.pick(
                "Skipped RSS Channels (429/Timeout)",
                "跳过 RSS 频道 (429/超时)"
            ),
            report.rss_failed_channels.len(),
            report.rss_failed_channels.join(", ")
        );
    }

    if report.videos.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No videos matched the selected Watchlist group, window, and duration filter.)",
                "（当前分组、时间窗与时长条件下暂无匹配视频。）"
            )
        );
        return out;
    }

    let _ = writeln!(
        out,
        "| # | {} | {} | {} | {} | {} | {} | {} | {} |",
        locale.pick("Title", "标题"),
        locale.pick("Channel (Subs)", "频道 (订阅)"),
        locale.pick("Views", "播放"),
        locale.pick("VPH", "小时流速"),
        locale.pick("Daily", "日均"),
        locale.pick("Mult", "倍数"),
        locale.pick("Len", "时长"),
        locale.pick("Age", "发布")
    );
    let _ = writeln!(
        out,
        "| ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for (idx, v) in report.videos.iter().enumerate() {
        let _ = writeln!(
            out,
            "| {} | [{}]({}) (`{}`) | {} ({}) | {} | {}/h | {}/d | {:.2}x | {} | {} |",
            idx + 1,
            v.title.replace('|', "/"),
            v.url,
            v.video_id,
            v.channel_title.replace('|', "/"),
            format_compact_views(v.subs),
            format_compact_views(v.views),
            format_compact_views(v.effective_views_per_hour()),
            format_compact_views(v.views_per_day),
            round2(v.outlier_multiplier),
            v.duration_fmt,
            format_cli_age_compact(v)
        );
    }

    out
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

/// Renders a [`ScanDiscoveryReport`] as clean, zero-emoji Markdown.
pub fn render_scan_discovery_markdown(report: &ScanDiscoveryReport, locale: Locale) -> String {
    let mut out = String::with_capacity(4_096);
    let _ = writeln!(
        out,
        "# {}: {}",
        locale.pick("Outspike Discovery Scan", "Outspike 赛道扫描发现报告"),
        report.pack_name
    );
    let dur_scope = if report.include_long {
        locale.pick("4m+ (incl. >20m)", "4分+ (含>20分深度长片)")
    } else {
        locale.pick("4-20m", "4-20分")
    };
    let _ = writeln!(
        out,
        "\n> {}: `{}` (`{}`) | {}: {} | {}: `{}d` | {}: `{}` | {}: {} | {}: {} | {}: `{}` | {}: {} | {}: {}\n",
        locale.pick("Target", "目标"),
        report.pack_id,
        report.target_kind,
        locale.pick("Mode", "模式"),
        report.mode.label(locale),
        locale.pick("Window", "窗口"),
        report.days,
        locale.pick("Order", "检索排序"),
        report.search_order.as_api_param(),
        locale.pick("Duration", "检索时长"),
        dur_scope,
        locale.pick("Sort", "本地排序"),
        report.sort_by.label(locale),
        locale.pick("Source", "来源"),
        report.data_source,
        locale.pick("Quota Spent", "消耗配额"),
        report.quota_units_spent,
        locale.pick("Videos", "命中数"),
        report.video_count
    );

    if report.videos.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No videos matched the selected scan mode and time window.)",
                "（当前模式与时间窗口下暂无命中视频。）"
            )
        );
        return out;
    }

    let _ = writeln!(
        out,
        "| # | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
        locale.pick("Title", "标题"),
        locale.pick("Channel (Subs)", "频道 (订阅)"),
        locale.pick("Views", "播放"),
        locale.pick("VPH", "小时流速"),
        locale.pick("Vel Mult", "流速倍数"),
        locale.pick("Mult", "均值倍数"),
        locale.pick("V/Sub", "播粉比"),
        locale.pick("Len", "时长"),
        locale.pick("Age", "发布")
    );
    let _ = writeln!(
        out,
        "| ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for (idx, v) in report.videos.iter().enumerate() {
        let _ = writeln!(
            out,
            "| {} | [{}]({}) (`{}`) | {} ({}) | {} | {}/h | {:.2}x | {:.2}x | {:.2}x | {} | {} |",
            idx + 1,
            v.title.replace('|', "/"),
            v.url,
            v.video_id,
            v.channel_title.replace('|', "/"),
            format_compact_views(v.subs),
            format_compact_views(v.views),
            format_compact_views(v.effective_views_per_hour()),
            round2(v.effective_velocity_multiplier()),
            round2(v.outlier_multiplier),
            round2(v.views_to_subs),
            v.duration_fmt,
            format_cli_age_compact(v)
        );
    }

    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::{SourceMode, VideoOutlier},
        niche_presets::contains_forbidden_emoji,
        retention::{HeatmapBucket, HeatmapSource, detect_retention_peaks},
    };

    fn sample_outlier(
        id: &str,
        title: &str,
        views: u64,
        subs: u64,
        mult: f64,
        dur: u32,
    ) -> VideoOutlier {
        VideoOutlier {
            video_id: id.to_owned(),
            url: format!("https://www.youtube.com/watch?v={id}"),
            title: title.to_owned(),
            description: "00:00 Hook & Result\n01:30 Why Standard Approaches Fail\n05:00 Live Build & Numbers\n09:30 Biggest Mistake to Avoid\n12:00 Final Summary".to_owned(),
            channel_id: format!("UC_{id}_channel"),
            channel_title: format!("Creator {id}"),
            channel_handle: format!("@creator_{id}"),
            channel_url: format!("https://www.youtube.com/@creator_{id}"),
            published_at: "2026-12-10".to_owned(),
            age_days: 12.0,
            age_hours: 288.0,
            duration_sec: dur,
            duration_fmt: format_duration(dur),
            views,
            likes: views / 20,
            comments: 420,
            views_per_day: views / 12,
            views_per_hour: views / 288,
            thumbnail_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
            local_thumb_path: None,
            pack_id: "indie_saas".to_owned(),
            lane_label: "Indie SaaS".to_owned(),
            matched_query: "boring app makes month".to_owned(),
            source_mode: SourceMode::Search,
            content_style: ContentStyle::Teardown,
            subs,
            channel_video_count: 18,
            median_views: (views as f64 / mult.max(1.0)).round() as u64,
            recent_longform_count: 15,
            outlier_multiplier: mult,
            velocity_multiplier: mult,
            views_to_subs: views as f64 / subs.max(1) as f64,
            is_consistent_winner: false,
            effective_outlier_score: mult,
            teardown_priority_score: mult * 1.1,
            recent_uploads: Vec::new(),
            is_bookmarked: false,
        }
    }

    fn sample_materials(id: &str) -> TeardownMaterials {
        TeardownMaterials {
            video_id: id.to_owned(),
            comments: vec![
                HotComment {
                    comment_id: format!("c1_{id}"),
                    author: "indie_builder".to_owned(),
                    text: "Can you make a follow up tutorial on how you handle Stripe pricing at 05:15?".to_owned(),
                    like_count: 340,
                    reply_count: 14,
                    published_at: "2026-12-11".to_owned(),
                },
                HotComment {
                    comment_id: format!("c2_{id}"),
                    author: "skeptic_dev".to_owned(),
                    text: "You forgot to mention the exact customer acquisition cost breakdown, what about paid ads?".to_owned(),
                    like_count: 185,
                    reply_count: 9,
                    published_at: "2026-12-11".to_owned(),
                },
            ],
            transcript: vec![
                TranscriptSegment::new(0.0, 12.0, "This boring $9 invoice app quietly made $48,000 last month with zero ads."),
                TranscriptSegment::new(14.0, 18.0, "I audited all 14 traffic sources and found one overlooked distribution wedge."),
                TranscriptSegment::new(310.0, 15.0, "Here is the exact pricing page screenshot showing the 38% annual upgrade lift."),
                TranscriptSegment::new(580.0, 14.0, "The biggest trap solo founders hit is adding 20 features before distribution."),
            ],
            fetched_at_unix: 1_766_000_000,
        }
    }

    fn sample_heatmap(duration_sec: u32) -> HeatmapCurve {
        let step = f64::from(duration_sec) / 20.0;
        let buckets: Vec<HeatmapBucket> = (0..20)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * step,
                duration_sec: step,
                intensity: if i == 8 {
                    0.96
                } else if i == 15 {
                    0.78
                } else {
                    0.22
                },
            })
            .collect();
        let peaks = detect_retention_peaks(&buckets);
        HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            buckets,
            peak_windows: peaks,
        }
    }

    #[test]
    fn comparison_brief_rejects_fewer_than_two_or_more_than_five_videos() {
        let single = vec![CompareVideoInput {
            outlier: sample_outlier("vid_one_1234", "Single Video", 100_000, 5_000, 20.0, 720),
            materials: None,
            forensics: None,
            study_note: None,
        }];
        assert!(build_topic_comparison_brief(&single, Locale::En, 1_766_000_000).is_err());

        let six: Vec<CompareVideoInput> = (0..6)
            .map(|i| CompareVideoInput {
                outlier: sample_outlier(
                    &format!("vid_six_{i:04}"),
                    &format!("Video {i}"),
                    100_000,
                    5_000,
                    20.0,
                    720,
                ),
                materials: None,
                forensics: None,
                study_note: None,
            })
            .collect();
        assert!(build_topic_comparison_brief(&six, Locale::En, 1_766_000_000).is_err());
    }

    #[test]
    fn comparison_brief_synthesizes_packaging_demands_and_clean_bilingual_markdown()
    -> CoreResult<()> {
        let v1 = sample_outlier(
            "vid_cmp_001",
            "How This Boring SaaS App Makes $48K/Month (No Ads)",
            480_000,
            6_200,
            64.0,
            810,
        );
        let v2 = sample_outlier(
            "vid_cmp_002",
            "Stop Building Complex SaaS Apps: 3 Boring Tools Making $25K",
            220_000,
            4_100,
            31.5,
            690,
        );
        let mut ext1 = VideoForensicsExt {
            video_id: v1.video_id.clone(),
            heatmap: Some(sample_heatmap(v1.duration_sec)),
            fetched_at_unix: 1_766_000_000,
            ..VideoForensicsExt::default()
        };
        ext1.chapters = parse_description_chapters(&v1.description, Some(v1.duration_sec));

        let inputs = vec![
            CompareVideoInput {
                outlier: v1.clone(),
                materials: Some(sample_materials(&v1.video_id)),
                forensics: Some(ext1),
                study_note: Some(VideoStudyNote {
                    video_id: v1.video_id.clone(),
                    workflow_status: StudyWorkflowStatus::Adaptable,
                    takeaway_note: "Lead with revenue screenshot at 00:05".to_owned(),
                    tags: vec!["saas".to_owned()],
                    updated_at_unix: 1_766_000_000,
                }),
            },
            CompareVideoInput {
                outlier: v2.clone(),
                materials: Some(sample_materials(&v2.video_id)),
                forensics: None,
                study_note: None,
            },
        ];

        let brief = build_topic_comparison_brief(&inputs, Locale::En, 1_766_000_000)?;
        assert_eq!(brief.platform, "youtube");
        assert_eq!(brief.video_count, 2);
        assert_eq!(brief.summary.videos_with_transcript, 2);
        assert_eq!(brief.summary.videos_with_comments, 2);
        assert_eq!(brief.summary.videos_with_heatmap, 1);
        assert_eq!(brief.shared_packaging_patterns.with_numbers_count, 2);
        assert!(
            brief
                .shared_packaging_patterns
                .shared_keywords
                .iter()
                .any(|k| k == "boring" || k == "saas")
        );
        assert!(
            !brief.shared_unmet_demands.is_empty(),
            "expected unmet demands mined across compared videos"
        );
        assert!(
            !brief.cross_video_hotspots.is_empty(),
            "expected cross-video retention/comment hotspots"
        );

        let json = serialize_comparison_brief_json(&brief)?;
        let decoded: TopicComparisonBrief = serde_json::from_str(&json)?;
        assert_eq!(decoded.video_count, 2);

        for loc in [Locale::En, Locale::ZhCn] {
            let md = render_comparison_brief_markdown(&brief, loc);
            let prompt = build_comparison_ai_prompt(&brief, Some("Indie Developer Tools"), loc);
            assert!(md.contains("vid_cmp_001"));
            assert!(md.contains("vid_cmp_002"));
            assert!(prompt.contains("Indie Developer Tools"));
            assert!(!contains_forbidden_emoji(&md));
            assert!(!contains_forbidden_emoji(&prompt));
        }
        Ok(())
    }

    #[test]
    fn story_blueprint_preserves_platform_and_derives_acts_without_locking_verbatim_copy() {
        let video = sample_outlier(
            "vid_bp_0001",
            "How a Solo Dev Rebuilt a $10M Tool in 30 Days",
            360_000,
            8_400,
            45.0,
            840,
        );
        let mats = sample_materials(&video.video_id);
        let forensics = VideoForensicsExt {
            video_id: video.video_id.clone(),
            heatmap: Some(sample_heatmap(video.duration_sec)),
            fetched_at_unix: 1_766_000_000,
            ..VideoForensicsExt::default()
        };
        let report = build_video_inspect_report(
            video,
            Some(&mats),
            Some(&forensics),
            None,
            InspectDataSources::default(),
            1_766_000_000,
        );

        let bp = build_story_blueprint(&report, Locale::En);
        assert_eq!(bp.platform, "youtube");
        assert_eq!(bp.schema_version, STORY_BLUEPRINT_SCHEMA_VERSION);
        assert_eq!(bp.act_derivation_mode, "official_chapters");
        assert_eq!(bp.acts.len(), 5);
        assert_eq!(bp.acts[0].intent_kind, ActIntentKind::ClickConfirmationHook);
        assert_eq!(bp.acts[3].intent_kind, ActIntentKind::TurningPointOrTwist);
        assert_eq!(bp.acts[4].intent_kind, ActIntentKind::ResolutionAndNextLoop);
        assert!(
            bp.acts
                .iter()
                .any(|a| a.retention_peak_intensity_pct.is_some())
        );
        assert!(
            !bp.audience_unmet_demands.is_empty(),
            "expected audience unmet demands in StoryBlueprint"
        );

        let sum_pct: f64 = bp.acts.iter().map(|a| a.duration_budget_pct).sum();
        assert!(
            (sum_pct - 100.0).abs() < 2.0,
            "expected ~100% budget, got {sum_pct}"
        );

        for loc in [Locale::En, Locale::ZhCn] {
            let bp_loc = build_story_blueprint(&report, loc);
            let md = render_story_blueprint_markdown(&bp_loc, loc);
            assert!(md.contains("youtube"));
            assert!(!contains_forbidden_emoji(&md));
            let inspect_md = render_video_inspect_markdown(&report, loc);
            assert!(!contains_forbidden_emoji(&inspect_md));
        }

        // Fallback mode when description has no chapters and no transcript/heatmap cached
        let mut bare_video = sample_outlier("vid_bare_01", "Bare Video", 50_000, 2_000, 10.0, 600);
        bare_video.description.clear();
        let bare_report = build_video_inspect_report(
            bare_video,
            None,
            None,
            None,
            InspectDataSources::default(),
            1_766_000_000,
        );
        let bare_bp = build_story_blueprint(&bare_report, Locale::ZhCn);
        assert_eq!(bare_bp.act_derivation_mode, "duration_arc_fallback");
        assert_eq!(bare_bp.platform, "youtube");
        assert_eq!(bare_bp.acts.len(), 4);
    }

    #[test]
    fn suggest_title_formula_and_atom_id_helpers_normalize_cleanly() {
        let tpl = suggest_title_formula_template(
            "How 1 Boring App Cut Cloud Costs by 80% ($42,000/mo) in 2026!",
        );
        assert!(tpl.contains("[N]"));
        assert!(tpl.contains("[N%]"));
        assert!(tpl.contains("[$Amount]"));
        assert!(tpl.contains("[Year]!"));
        assert!(!contains_forbidden_emoji(&tpl));

        let id = generate_swipe_atom_id(SwipeAtomKind::Hook, Some("vid_abc123"), 1_766_000_000, 7);
        assert_eq!(id, "atom_hook_vid_abc123_1766000000_7");
    }
}
