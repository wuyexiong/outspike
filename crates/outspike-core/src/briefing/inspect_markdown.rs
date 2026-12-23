//! Markdown formatters for single-video forensic inspect and Creator Lab channel DNA reports.

use super::{ChannelLabReport, VideoInspectReport};
use crate::{
    i18n::Locale,
    models::TranscriptSegment,
    scoring::{format_compact_views, format_duration, round2},
};
use std::fmt::Write as _;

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
