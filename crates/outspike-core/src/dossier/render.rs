//! JSON serialization and tool-agnostic Markdown rendering for [`SourceDossier`].

use super::{DossierScope, ObjectiveVideoMetrics, SourceDossier, VideoSourceFactSheet};
use crate::{
    CoreResult,
    i18n::Locale,
    scoring::{format_compact_views, format_duration},
};
use std::fmt::Write as _;

// ── Serialization & Tool-Agnostic Markdown Renderer ──

/// Serializes a [`SourceDossier`] as pretty-printed UTF-8 JSON with a trailing newline.
pub fn serialize_source_dossier_json(dossier: &SourceDossier) -> CoreResult<String> {
    let mut payload = serde_json::to_string_pretty(dossier)?;
    payload.push('\n');
    Ok(payload)
}

fn format_age_label(metrics: &ObjectiveVideoMetrics, locale: Locale) -> String {
    if metrics.age_hours > 0.0 && metrics.age_hours < 48.0 {
        format!(
            "{:.1}{}",
            metrics.age_hours,
            locale.pick("h ago", " 小时前")
        )
    } else {
        format!(
            "{}{}",
            metrics.age_days.round() as u32,
            locale.pick("d ago", " 天前")
        )
    }
}

fn render_single_fact_sheet_sections(
    out: &mut String,
    src: &VideoSourceFactSheet,
    heading_prefix: &str,
    locale: Locale,
) {
    let m = &src.metrics;

    // 1. Objective Packaging & Performance Metrics
    let _ = writeln!(
        out,
        "{heading_prefix} {}",
        locale.pick("Objective Packaging & Hard Metrics", "客观打包硬指标")
    );
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {}",
        locale.pick("Channel", "频道"),
        src.channel_title,
        src.channel_handle,
        locale.pick("Subscribers", "订阅数"),
        format_compact_views(m.subs)
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {}/h | {}: {}/d",
        locale.pick("Views", "播放量"),
        format_compact_views(m.views),
        locale.pick("VPH", "小时流速 VPH"),
        format_compact_views(m.views_per_hour),
        locale.pick("Daily Velocity", "日均流速"),
        format_compact_views(m.views_per_day)
    );
    let _ = writeln!(
        out,
        "- {}: {} ({} {}) | {}: {:.2}x | {}: {:.2}x | {}: {:.2}x",
        locale.pick("Channel Median", "频道长片中位数"),
        format_compact_views(m.channel_median_views),
        m.recent_longform_count,
        locale.pick("uploads", "期样本"),
        locale.pick("Channel Multiplier", "频道异常倍数"),
        m.outlier_multiplier,
        locale.pick("Velocity Multiplier", "相对流速倍数"),
        m.velocity_multiplier,
        locale.pick("Views/Subs", "播粉比"),
        m.views_to_subs
    );
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {} ({}s)",
        locale.pick("Published", "发布时间"),
        m.published_at,
        format_age_label(m, locale),
        locale.pick("Duration", "视频时长"),
        m.duration_fmt,
        m.duration_sec
    );
    let _ = writeln!(
        out,
        "- {}: {} likes ({:.2}%) / {} comments | {}: {}",
        locale.pick("Engagement", "互动数据"),
        format_compact_views(m.likes),
        m.like_to_view_ratio_pct,
        format_compact_views(m.comments),
        locale.pick("Thumbnail", "封面链接"),
        src.thumbnail_url
    );
    if let Some(ref sb) = src.sponsor_summary {
        let first = sb
            .first_sponsor_timestamp_label()
            .unwrap_or_else(|| "-".to_owned());
        let ratio = sb
            .effective_content_ratio_pct
            .map_or_else(|| "-".to_owned(), |r| format!("{r:.1}%"));
        let _ = writeln!(
            out,
            "- SponsorBlock: {} {} | {} {} ({:.0}s) | {}: {}",
            locale.pick("first segment at", "首个标记"),
            first,
            sb.segment_count,
            locale.pick("segments", "段"),
            sb.total_skippable_sec,
            locale.pick("non-sponsor ratio", "非赞助时长占比"),
            ratio
        );
    }
    if let Some(ref p) = src.pacing {
        let unit = p.unit.short_label(locale);
        let _ = writeln!(
            out,
            "- {}: {} {} {} / {} {} {} | {}: {}",
            locale.pick("Speaking Pace", "口播语速"),
            locale.pick("00:00-00:45", "前45秒"),
            p.hook_pace.round() as u64,
            unit,
            locale.pick("00:45+", "正片"),
            p.body_pace.round() as u64,
            unit,
            locale.pick("Numeric mentions", "数字提及次数"),
            p.numeric_evidence_count
        );
    }
    if let Some(ref note) = src.study_note
        && !note.takeaway_note.trim().is_empty()
    {
        let _ = writeln!(
            out,
            "- {}: [{}] {}",
            locale.pick("Saved Note", "本地备注"),
            note.workflow_status.label(locale),
            note.takeaway_note.trim()
        );
    }

    // 2. Description Products, Tools & Reference Links
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Extracted Products, Tools & Reference Links",
            "简介提取的产品、工具与参考外链"
        )
    );
    if src.description_references.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No external links found in video description.)",
                "（视频简介中未检测到外部链接。）"
            )
        );
    } else {
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            locale.pick("Category", "类型"),
            locale.pick("Label", "名称 / 上下文"),
            locale.pick("Cleaned URL", "清洗后外链")
        );
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        for r in &src.description_references {
            let safe_label = r.label.replace('|', "/");
            let _ = writeln!(
                out,
                "| {} | {} | {} |",
                r.kind.label(locale),
                safe_label,
                r.url
            );
        }
    }

    // 3. Official Chapters Outline
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick("Official Chapters Outline", "官方章节骨架")
    );
    if src.chapters.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No official chapter timestamps present in video description.)",
                "（视频简介中未包含官方章节时间戳。）"
            )
        );
    } else {
        for (idx, ch) in src.chapters.iter().enumerate() {
            if let Some(dur) = ch.duration_sec() {
                let _ = writeln!(
                    out,
                    "{}. [{}] {} ({})",
                    idx + 1,
                    ch.timestamp_label(),
                    ch.title,
                    format_duration(dur)
                );
            } else {
                let _ = writeln!(out, "{}. [{}] {}", idx + 1, ch.timestamp_label(), ch.title);
            }
        }
    }

    // 4. Most Replayed Top 3 Retention Peaks
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Most Replayed Retention Peaks (Top 3)",
            "Most Replayed 留存波峰原话 (Top 3)"
        )
    );
    if src.retention_peaks.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No Most Replayed heatmap curve cached or published for this video.)",
                "（该视频暂无已缓存或公开的 Most Replayed 留存曲线。）"
            )
        );
    } else {
        for peak in &src.retention_peaks {
            let ch_part = peak
                .chapter_title
                .as_deref()
                .map_or_else(String::new, |t| format!(" | {t}"));
            let _ = writeln!(
                out,
                "{}. [{}] ({}: {}, {}%){}",
                peak.rank,
                peak.time_range_label,
                locale.pick("Peak", "峰值"),
                peak.peak_timestamp_label,
                peak.intensity_pct,
                ch_part
            );
            if let Some(ref quote) = peak.verbatim_quote {
                let _ = writeln!(
                    out,
                    "   - {}: \"{}\"",
                    locale.pick("Verbatim line", "波峰原话"),
                    quote
                );
            }
            if let Some(anchor_sec) = peak.comment_anchor_sec {
                let _ = writeln!(
                    out,
                    "   - {}: [{}] ({} {}, {} likes)",
                    locale.pick("Corroborating comment timestamp", "评论时间戳印证"),
                    format_duration(anchor_sec),
                    peak.comment_anchor_mentions,
                    locale.pick("mentions", "条提及"),
                    format_compact_views(peak.comment_anchor_likes)
                );
            }
        }
    }

    // 5. Audience Questions & Debate Pain Points
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Audience Questions, Follow-Ups & Debate Points",
            "评论区观众追问与争议痛点"
        )
    );
    if src.audience_questions_and_debates.is_empty() && src.comment_timestamp_hotspots.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No cached comment questions or timestamp anchors available.)",
                "（暂无已缓存的评论区追问或时间戳热点。）"
            )
        );
    } else {
        for sig in &src.audience_questions_and_debates {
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
        if !src.comment_timestamp_hotspots.is_empty() {
            let _ = writeln!(
                out,
                "\n{}# {}",
                heading_prefix,
                locale.pick("Viewer-Cited Timestamp Hotspots", "评论区自发高亮时间戳")
            );
            for anchor in &src.comment_timestamp_hotspots {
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

    // 6. Complete Chapter-Segmented Transcript (Zero Truncation)
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Complete Chapter-Segmented Transcript",
            "按章分段的完整逐字稿"
        )
    );
    if src.transcript_sections.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No timeline transcript cached for this video.)",
                "（该视频暂无已缓存的时间轴逐字稿。）"
            )
        );
    } else {
        for sec in &src.transcript_sections {
            if let Some(ch_no) = sec.chapter_index {
                let _ = writeln!(
                    out,
                    "\n{}# {}. [{}] {}",
                    heading_prefix, ch_no, sec.timestamp_label, sec.chapter_title
                );
            } else {
                let _ = writeln!(
                    out,
                    "\n{}# [{}] {}",
                    heading_prefix, sec.timestamp_label, sec.chapter_title
                );
            }
            for seg in &sec.segments {
                let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text.trim());
            }
        }
    }
}

/// Renders a strictly tool-agnostic [`SourceDossier`] as clean, zero-emoji Markdown.
pub fn render_source_dossier_markdown(dossier: &SourceDossier, locale: Locale) -> String {
    let mut out = String::with_capacity(8_192);

    match dossier.scope {
        DossierScope::Single => {
            if let Some(src) = dossier.sources.first() {
                let _ = writeln!(
                    out,
                    "# {}: {}",
                    locale.pick("Source Dossier", "原始素材档案"),
                    src.title
                );
                let _ = writeln!(
                    out,
                    "\n> {}: `{}` | {}: `{}` | {}: `{}` | {}: {}\n",
                    locale.pick("Schema", "契约版本"),
                    dossier.schema_version,
                    locale.pick("Platform", "平台"),
                    dossier.platform,
                    locale.pick("Video ID", "视频 ID"),
                    src.video_id,
                    locale.pick("URL", "原片链接"),
                    src.url
                );
                render_single_fact_sheet_sections(&mut out, src, "##", locale);
            }
        }
        DossierScope::MultiSource => {
            let _ = writeln!(
                out,
                "# {} ({} {})",
                locale.pick("Cross-Source Dossier", "跨源合并原始素材档案"),
                dossier.video_count,
                locale.pick("Videos", "条来源视频")
            );
            let _ = writeln!(
                out,
                "\n> {}: `{}` | {}: `{}` | {}: {}\n",
                locale.pick("Schema", "契约版本"),
                dossier.schema_version,
                locale.pick("Platform", "平台"),
                dossier.platform,
                locale.pick("Sources", "合并样本数"),
                dossier.video_count
            );

            if let Some(ref syn) = dossier.cross_source_synthesis {
                let sum = &syn.metrics_summary;
                let _ = writeln!(
                    out,
                    "## {}",
                    locale.pick("Comparative Metrics Matrix", "跨源硬指标对比矩阵")
                );
                let _ = writeln!(
                    out,
                    "- {}: {} ({}: {}) | {}: {}/h ({}: {}/h) | {}: {}/d",
                    locale.pick("Median Views", "中位播放"),
                    format_compact_views(sum.median_views),
                    locale.pick("Max", "最高"),
                    format_compact_views(sum.max_views),
                    locale.pick("Median VPH", "中位 VPH"),
                    format_compact_views(sum.median_views_per_hour),
                    locale.pick("Max", "最高"),
                    format_compact_views(sum.max_views_per_hour),
                    locale.pick("Median Daily", "中位日均"),
                    format_compact_views(sum.median_views_per_day)
                );
                let _ = writeln!(
                    out,
                    "- {}: {:.2}x ({}: {:.2}x) | {}: {} | {}: {} -- {} ({}: {})",
                    locale.pick("Median Multiplier", "中位倍数"),
                    sum.median_multiplier,
                    locale.pick("Max", "最高"),
                    sum.max_multiplier,
                    locale.pick("Median Subs", "中位订阅"),
                    format_compact_views(sum.median_subs),
                    locale.pick("Duration Band", "时长区间"),
                    format_duration(sum.min_duration_sec),
                    format_duration(sum.max_duration_sec),
                    locale.pick("Avg", "均值"),
                    format_duration(sum.avg_duration_sec)
                );
                let _ = writeln!(
                    out,
                    "- {}: {}/{} {} | {}/{} {} | {}/{} {}\n",
                    locale.pick("Signal Coverage", "已采集信号覆盖"),
                    sum.sources_with_transcript,
                    dossier.video_count,
                    locale.pick("transcripts", "份逐字稿"),
                    sum.sources_with_comments,
                    dossier.video_count,
                    locale.pick("comment sets", "份评论"),
                    sum.sources_with_retention_peaks,
                    dossier.video_count,
                    locale.pick("Most Replayed curves", "条留存曲线")
                );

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
                    locale.pick("Published", "发布")
                );
                let _ = writeln!(
                    out,
                    "| ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |"
                );
                for src in &dossier.sources {
                    let m = &src.metrics;
                    let _ = writeln!(
                        out,
                        "| {} | [{}]({}) | {} ({}) | {} | {}/h | {}/d | {:.2}x | {} | {} |",
                        src.index,
                        src.title.replace('|', "/"),
                        src.url,
                        src.channel_title.replace('|', "/"),
                        format_compact_views(m.subs),
                        format_compact_views(m.views),
                        format_compact_views(m.views_per_hour),
                        format_compact_views(m.views_per_day),
                        m.outlier_multiplier,
                        m.duration_fmt,
                        m.published_at
                    );
                }

                // Shared & Merged References
                let _ = writeln!(
                    out,
                    "\n## {}",
                    locale.pick(
                        "Merged Products, Tools & Reference Links",
                        "跨源合并产品、工具与参考外链"
                    )
                );
                if syn.all_unique_references.is_empty() {
                    let _ = writeln!(
                        out,
                        "{}",
                        locale.pick(
                            "(No external links extracted from these descriptions.)",
                            "（所选视频简介中未提取到外部链接。）"
                        )
                    );
                } else {
                    if !syn.shared_references.is_empty() {
                        let _ = writeln!(
                            out,
                            "\n### {}",
                            locale.pick(
                                "Links Cited Across Multiple Sources",
                                "多条视频共同提及的外链"
                            )
                        );
                        for r in &syn.shared_references {
                            let _ = writeln!(
                                out,
                                "- [{} | {} {}] **{}** -- {} (`{}`)",
                                r.kind.label(locale),
                                r.source_video_ids.len(),
                                locale.pick("sources", "条视频提及"),
                                r.label,
                                r.url,
                                r.source_video_ids.join(", ")
                            );
                        }
                    }
                    let _ = writeln!(
                        out,
                        "\n### {}",
                        locale.pick("All Deduplicated External References", "全部去重外链清单")
                    );
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} |",
                        locale.pick("Category", "类型"),
                        locale.pick("Label", "名称"),
                        locale.pick("Cleaned URL", "清洗后外链"),
                        locale.pick("Sources", "来源视频")
                    );
                    let _ = writeln!(out, "| :--- | :--- | :--- | :--- |");
                    for r in &syn.all_unique_references {
                        let _ = writeln!(
                            out,
                            "| {} | {} | {} | {} |",
                            r.kind.label(locale),
                            r.label.replace('|', "/"),
                            r.url,
                            r.source_video_ids.join(", ")
                        );
                    }
                }

                // Shared Pain Points & Questions
                let _ = writeln!(
                    out,
                    "\n## {}",
                    locale.pick(
                        "Shared Audience Questions & Debate Pain Points",
                        "跨源观众共同追问与争议痛点"
                    )
                );
                if !syn.shared_pain_point_keywords.is_empty() {
                    let _ = writeln!(
                        out,
                        "- {}: {}\n",
                        locale.pick("Recurring Terms Across Sources", "跨视频高频痛点词"),
                        syn.shared_pain_point_keywords.join(", ")
                    );
                }
                if syn.shared_pain_points.is_empty() {
                    let _ = writeln!(
                        out,
                        "{}",
                        locale.pick(
                            "(No cached audience questions or debate points across these sources.)",
                            "（所选视频暂无已缓存的评论区追问或争议痛点。）"
                        )
                    );
                } else {
                    for p in &syn.shared_pain_points {
                        let _ = writeln!(
                            out,
                            "- [{} | `{}` | {} likes, {} replies] @{}: {}",
                            p.kind.label(locale),
                            p.source_video_id,
                            format_compact_views(p.like_count),
                            p.reply_count,
                            p.author,
                            p.excerpt
                        );
                    }
                }

                if !syn.cross_source_retention_peaks.is_empty() {
                    let _ = writeln!(
                        out,
                        "\n## {}",
                        locale.pick(
                            "Cross-Source Most Replayed Peaks",
                            "跨源 Most Replayed 留存波峰对照"
                        )
                    );
                    for pk in &syn.cross_source_retention_peaks {
                        let ch_part = pk
                            .chapter_title
                            .as_deref()
                            .map_or_else(String::new, |t| format!(" | {t}"));
                        let quote_part = pk
                            .verbatim_quote
                            .as_deref()
                            .map_or_else(String::new, |q| format!(" -- \"{q}\""));
                        let _ = writeln!(
                            out,
                            "- [`{}` #{rank}] [{}] ({}%){}{}",
                            pk.source_video_id,
                            pk.time_range_label,
                            pk.intensity_pct,
                            ch_part,
                            quote_part,
                            rank = pk.rank
                        );
                    }
                }
            }

            // Per-Source Full Fact Sheets
            for src in &dossier.sources {
                let _ = writeln!(
                    out,
                    "\n---\n\n## {} #{}: {} (`{}`)",
                    locale.pick("Source", "来源视频"),
                    src.index,
                    src.title,
                    src.video_id
                );
                let _ = writeln!(out, "- {}: {}\n", locale.pick("URL", "原片链接"), src.url);
                render_single_fact_sheet_sections(&mut out, src, "###", locale);
            }
        }
    }

    out
}
