use crate::{
    forensics::{
        CommentInsights, VideoChapter, extract_comment_insights, find_transcript_excerpt_at,
        parse_description_chapters,
    },
    i18n::Locale,
    models::{
        HotComment, PromptTemplateKind, TeardownMaterials, TranscriptSegment, VideoOutlier,
        VideoStudyNote,
    },
    retention::{
        PacingTelemetry, VideoForensicsExt, bind_retention_peaks, compute_pacing_telemetry,
        extract_production_hints, summarize_sponsor_segments,
    },
    scoring::{format_compact_views, format_duration},
    transcript::partition_golden_hook,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Controls how much of the `00:45+` main-body timeline transcript is embedded into AI prompts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptBudget {
    /// Embed the complete timeline transcript segmented by official chapters (Step 1.1 default).
    #[default]
    Full,
    /// Cap the `00:45+` main-body excerpt at 12,000 characters for tighter context windows.
    Compact12k,
}

impl TranscriptBudget {
    pub const COMPACT_MAX_CHARS: usize = 12_000;

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Full => locale.pick("Full Script", "完整逐字稿"),
            Self::Compact12k => locale.pick("Compact 12K", "精简 12K"),
        }
    }
}

/// Input context assembled by the right-pane Teardown Inspector for one-click AI prompt generation.
#[derive(Clone, Copy, Debug)]
pub struct PromptContext<'a> {
    pub outlier: &'a VideoOutlier,
    pub materials: Option<&'a TeardownMaterials>,
    pub forensics: Option<&'a VideoForensicsExt>,
    pub target_niche: Option<&'a str>,
    pub study_note: Option<&'a VideoStudyNote>,
    pub locale: Locale,
    pub transcript_budget: TranscriptBudget,
}

impl<'a> PromptContext<'a> {
    pub const fn new(outlier: &'a VideoOutlier, locale: Locale) -> Self {
        Self {
            outlier,
            materials: None,
            forensics: None,
            target_niche: None,
            study_note: None,
            locale,
            transcript_budget: TranscriptBudget::Full,
        }
    }

    #[must_use]
    pub const fn with_materials(mut self, materials: &'a TeardownMaterials) -> Self {
        self.materials = Some(materials);
        self
    }

    #[must_use]
    pub const fn with_forensics(mut self, forensics: &'a VideoForensicsExt) -> Self {
        self.forensics = Some(forensics);
        self
    }

    #[must_use]
    pub const fn with_target_niche(mut self, target_niche: &'a str) -> Self {
        self.target_niche = Some(target_niche);
        self
    }

    #[must_use]
    pub const fn with_study_note(mut self, note: &'a VideoStudyNote) -> Self {
        self.study_note = Some(note);
        self
    }

    #[must_use]
    pub const fn with_transcript_budget(mut self, budget: TranscriptBudget) -> Self {
        self.transcript_budget = budget;
        self
    }
}

fn active_chapter_for_time(chapters: &[VideoChapter], start_sec: f64) -> Option<usize> {
    if chapters.is_empty() {
        return None;
    }
    let threshold = start_sec + 1.0;
    chapters
        .iter()
        .rposition(|ch| f64::from(ch.start_sec) <= threshold)
}

fn format_chapters_outline(chapters: &[VideoChapter], locale: Locale) -> String {
    let mut buf = String::new();
    for ch in chapters {
        if let Some(dur) = ch.duration_sec() {
            let _ = writeln!(
                buf,
                "- [{}] {} ({}: {})",
                ch.timestamp_label(),
                ch.title,
                locale.pick("len", "时长"),
                format_duration(dur)
            );
        } else {
            let _ = writeln!(buf, "- [{}] {}", ch.timestamp_label(), ch.title);
        }
    }
    buf
}

fn format_transcript_sections(
    segments: &[TranscriptSegment],
    chapters: &[VideoChapter],
    budget: TranscriptBudget,
    locale: Locale,
) -> String {
    if segments.is_empty() {
        return locale
            .pick(
                "(Transcript not loaded yet -- click Extract Transcript in Outspike to include verbatim timeline.)",
                "（尚未加载时间轴字幕 -- 可在 Outspike 拆解台点击提取字幕后自动嵌入逐字稿。）",
            )
            .to_owned();
    }

    let (hook_segs, body_segs) = partition_golden_hook(segments);
    let mut buf = String::new();

    let _ = writeln!(
        buf,
        "### {}",
        locale.pick(
            "Golden Opening Hook Zone (00:00 - 00:45)",
            "黄金开场留存钩子区 (00:00 - 00:45)"
        )
    );
    if hook_segs.is_empty() {
        let _ = writeln!(
            buf,
            "{}",
            locale.pick(
                "(No spoken lines in 00:00 - 00:45)",
                "（前 45 秒内无口播字幕）"
            )
        );
    } else {
        for seg in hook_segs {
            let _ = writeln!(buf, "[{}] {}", seg.timestamp_label(), seg.text);
        }
    }

    if !body_segs.is_empty() {
        let body_heading = match (budget, !chapters.is_empty()) {
            (TranscriptBudget::Full, true) => locale.pick(
                "Full Main Body Timeline (00:45+, Chapter-Segmented)",
                "正片完整时间轴逐字稿 (00:45+，按官方章节分段)",
            ),
            (TranscriptBudget::Full, false) => locale.pick(
                "Full Main Body Timeline (00:45+)",
                "正片完整时间轴逐字稿 (00:45+)",
            ),
            (TranscriptBudget::Compact12k, true) => locale.pick(
                "Main Body Timeline (00:45+, Chapter-Segmented, 12K Compact Cap)",
                "正片时间轴逐字稿 (00:45+，按官方章节分段，12K 精简上限)",
            ),
            (TranscriptBudget::Compact12k, false) => locale.pick(
                "Main Body Timeline (00:45+, 12K Compact Cap)",
                "正片时间轴逐字稿 (00:45+，12K 精简上限)",
            ),
        };
        let _ = writeln!(buf, "\n### {body_heading}");

        let max_chars = match budget {
            TranscriptBudget::Full => None,
            TranscriptBudget::Compact12k => Some(TranscriptBudget::COMPACT_MAX_CHARS),
        };
        let mut char_budget: usize = 0;
        let mut current_chapter: Option<usize> = None;

        for seg in body_segs {
            if let Some(ch_idx) = active_chapter_for_time(chapters, seg.start_sec)
                && current_chapter != Some(ch_idx)
            {
                let ch = &chapters[ch_idx];
                let header = format!("\n#### [{}] {}", ch.timestamp_label(), ch.title);
                if let Some(cap) = max_chars
                    && char_budget + header.chars().count() > cap
                {
                    let _ = writeln!(
                        buf,
                        "{}",
                        locale.pick(
                            "... [truncated remaining body segments at 12K compact budget; switch to Full Script for complete transcript]",
                            "... [已达 12K 精简上限截断后续正片；切换至「完整逐字稿」可输出全片文本]"
                        )
                    );
                    break;
                }
                let _ = writeln!(buf, "{header}");
                char_budget += header.chars().count();
                current_chapter = Some(ch_idx);
            }

            let line = format!("[{}] {}", seg.timestamp_label(), seg.text);
            let line_chars = line.chars().count();
            if let Some(cap) = max_chars
                && char_budget + line_chars > cap
            {
                let _ = writeln!(
                    buf,
                    "{}",
                    locale.pick(
                        "... [truncated remaining body segments at 12K compact budget; switch to Full Script for complete transcript]",
                        "... [已达 12K 精简上限截断后续正片；切换至「完整逐字稿」可输出全片文本]"
                    )
                );
                break;
            }
            char_budget += line_chars;
            let _ = writeln!(buf, "{line}");
        }
    }

    buf
}

fn format_hot_comments(comments: &[HotComment], locale: Locale) -> String {
    if comments.is_empty() {
        return locale
            .pick(
                "(Top 20 hot comments not loaded yet -- click Fetch Hot Comments in Outspike to include audience sentiment.)",
                "（尚未加载 Top 20 高赞评论 -- 可在 Outspike 拆解台点击拉取热评后自动附带观众情绪样本。）",
            )
            .to_owned();
    }

    let mut buf = String::new();
    for (idx, c) in comments.iter().take(20).enumerate() {
        let clean_text = c.text.replace('\n', " ");
        let _ = writeln!(
            buf,
            "{}. [{} {}, {} {}] @{}: {}",
            idx + 1,
            c.like_count,
            locale.pick("likes", "赞"),
            c.reply_count,
            locale.pick("replies", "回复"),
            c.author,
            clean_text
        );
    }
    buf
}

fn format_comment_insights_section(
    insights: &CommentInsights,
    transcript: &[TranscriptSegment],
    locale: Locale,
) -> String {
    if insights.is_empty() {
        return String::new();
    }

    let mut buf = String::new();
    if !insights.timestamp_anchors.is_empty() {
        let _ = writeln!(
            buf,
            "\n### {}",
            locale.pick(
                "Audience Timestamp Hotspots (Comment-Cited Moments)",
                "评论区时间戳共鸣热点（观众自发高亮瞬间）"
            )
        );
        for anchor in &insights.timestamp_anchors {
            let lead_quote = anchor.sample_quotes.first().map_or_else(String::new, |q| {
                format!(" @{}: \"{}\"", q.author, q.excerpt)
            });
            let _ = writeln!(
                buf,
                "- [{}] ({} {}, {} {}){}",
                anchor.timestamp_label(),
                anchor.mention_count,
                locale.pick("mentions", "条提及"),
                format_compact_views(anchor.total_likes),
                locale.pick("likes", "总赞"),
                lead_quote
            );
            if let Some(spoken) = find_transcript_excerpt_at(transcript, anchor.anchor_sec) {
                let _ = writeln!(
                    buf,
                    "  - {}: \"{}\"",
                    locale.pick("Spoken line around this moment", "该时间点原片口播"),
                    spoken
                );
            }
        }
    }

    if !insights.demand_signals.is_empty() {
        let _ = writeln!(
            buf,
            "\n### {}",
            locale.pick(
                "Audience Unmet Demands, Questions & Debates (Next-Video Goldmine)",
                "观众追问、未满足痛点与争议矿脉（下期差异化选题弹药）"
            )
        );
        for sig in &insights.demand_signals {
            let _ = writeln!(
                buf,
                "- [{} | {} {}, {} {}] @{}: {}",
                sig.kind.label(locale),
                format_compact_views(sig.like_count),
                locale.pick("likes", "赞"),
                sig.reply_count,
                locale.pick("replies", "回复"),
                sig.author,
                sig.excerpt
            );
        }
    }

    buf
}

fn format_retention_and_reference_section(
    forensics: Option<&VideoForensicsExt>,
    transcript: &[TranscriptSegment],
    chapters: &[VideoChapter],
    comment_insights: &CommentInsights,
    video_duration_sec: u32,
    locale: Locale,
) -> String {
    let mut buf = String::new();

    // 1. Most Replayed Top 3 Retention Peak Windows (cross-bound on the fly to latest transcript/comments)
    if let Some(ext) = forensics
        && let Some(ref raw_curve) = ext.heatmap
        && !raw_curve.peak_windows.is_empty()
    {
        let mut bound_curve = raw_curve.clone();
        bind_retention_peaks(&mut bound_curve, transcript, chapters, comment_insights);

        let _ = writeln!(
            buf,
            "\n## {}",
            locale.pick(
                "Most Replayed Retention Peaks (Top 3 Verified Replay Hotspots)",
                "Most Replayed 真实留存波峰（Top 3 高频回看原话）"
            )
        );
        for peak in &bound_curve.peak_windows {
            let chapter_suffix = peak.chapter_title.as_deref().map_or_else(String::new, |t| {
                format!(" | {}: {t}", locale.pick("Chapter", "所属章节"))
            });
            let _ = writeln!(
                buf,
                "{}. [{}] ({}: {}, {} {}%{} )",
                peak.rank,
                peak.time_range_label(),
                locale.pick("Peak", "波峰"),
                peak.peak_timestamp_label(),
                locale.pick("Intensity", "回看强度"),
                peak.intensity_pct(),
                chapter_suffix,
            );
            if let Some(ref excerpt) = peak.transcript_excerpt
                && !excerpt.trim().is_empty()
            {
                let _ = writeln!(
                    buf,
                    "   - {}: \"{}\"",
                    locale.pick("Replayed spoken line", "波峰原片口播"),
                    excerpt.trim()
                );
            }
            if let Some(anchor_sec) = peak.comment_anchor_sec {
                let _ = writeln!(
                    buf,
                    "   - {}: [{}] ({} {}, {} {})",
                    locale.pick("Comment corroboration", "评论区时间戳印证"),
                    format_duration(anchor_sec),
                    peak.comment_anchor_mentions,
                    locale.pick("mentions", "条提及"),
                    format_compact_views(peak.comment_anchor_likes),
                    locale.pick("likes", "赞")
                );
            }
        }
    }

    // 2. Neutral Offline PacingTelemetry + Click-to-Hook Opening 15s + Optional SponsorBlock
    let pacing_owned: Option<PacingTelemetry> = forensics
        .and_then(|f| f.pacing.clone())
        .or_else(|| compute_pacing_telemetry(transcript));
    let sponsor_summary =
        forensics.and_then(|f| summarize_sponsor_segments(&f.sponsor_segments, video_duration_sec));

    if pacing_owned.is_some() || sponsor_summary.is_some() {
        let _ = writeln!(
            buf,
            "\n## {}",
            locale.pick(
                "Retention Pacing & Optional Signals (Neutral Reference, Not a Score)",
                "节奏参考指标与辅助信号（客观中性参考，非优劣打分）"
            )
        );
        if let Some(ref p) = pacing_owned {
            let unit_lbl = p.unit.short_label(locale);
            let ratio_str = p.hook_to_body_pace_ratio.map_or_else(String::new, |r| {
                format!(
                    " ({}: {r:.2}x)",
                    locale.pick("Hook/Body ratio", "钩子/正片语速比")
                )
            });
            let _ = writeln!(
                buf,
                "- {}: {} {} {} | {} {} {}{}",
                locale.pick("Speaking Pace", "口播语速"),
                locale.pick("00:00-00:45 Hook", "前45秒钩子"),
                p.hook_pace as u64,
                unit_lbl,
                locale.pick("00:45+ Body", "正片"),
                p.body_pace as u64,
                unit_lbl,
                ratio_str
            );
            let _ = writeln!(
                buf,
                "- {}: {} {} ({:.1} / min) | {}: {:.2}s ({} {} >= 1.5s)",
                locale.pick("Numeric Evidence Density", "数字实证密度"),
                p.numeric_evidence_count,
                locale.pick("concrete figures", "处具体数字"),
                p.numeric_density_per_min,
                locale.pick("Avg Pause Gap", "平均停顿间隔"),
                p.avg_gap_sec,
                p.pause_count,
                locale.pick("pauses", "次停顿")
            );
            if !p.opening_15s_excerpt.trim().is_empty() {
                let _ = writeln!(
                    buf,
                    "- {}: \"{}\" ({} {})",
                    locale.pick(
                        "00:00-00:15 Click-to-Hook Delivery",
                        "前15秒标题承诺兑现原话"
                    ),
                    p.opening_15s_excerpt.trim(),
                    p.opening_15s_units,
                    locale.pick("units", "字词")
                );
            }
        }
        if let Some(ref sb) = sponsor_summary {
            let cut_in = sb
                .first_sponsor_timestamp_label()
                .unwrap_or_else(|| "-".to_owned());
            let ratio_txt = sb
                .effective_content_ratio_pct
                .map_or_else(|| "-".to_owned(), |pct| format!("{pct:.1}%"));
            let _ = writeln!(
                buf,
                "- {}: {} {} | {} {} ({:.0}s) | {}: {}",
                locale.pick(
                    "SponsorBlock Community Markers",
                    "SponsorBlock 恰饭/跳过段标注"
                ),
                locale.pick("First cut-in at", "首次切入"),
                cut_in,
                sb.segment_count,
                locale.pick("marked segments", "段标注"),
                sb.total_skippable_sec,
                locale.pick("Effective content ratio", "有效干货时长占比"),
                ratio_txt
            );
        }
    }

    buf
}

fn format_evidence_dossier(ctx: &PromptContext<'_>) -> String {
    let v = ctx.outlier;
    let loc = ctx.locale;
    let mut buf = String::with_capacity(4_096);

    let streak_str = if v.is_consistent_winner {
        loc.pick(
            "Yes (Consistent Multi-Hit Streak Channel)",
            "是（连爆体质黑马频道）",
        )
    } else {
        loc.pick("Single Breakout Spike", "单点异常爆款突围")
    };

    let _ = writeln!(
        buf,
        "## {}",
        loc.pick(
            "Outlier Telemetry & Evidence Dossier",
            "异常爆款硬核数据与证据档案"
        )
    );
    let _ = writeln!(buf, "- {}: {}", loc.pick("Title", "视频标题"), v.title);
    let _ = writeln!(buf, "- {}: {}", loc.pick("Video URL", "原片链接"), v.url);
    let _ = writeln!(
        buf,
        "- {}: {}",
        loc.pick("Thumbnail URL", "高清封面原图"),
        v.thumbnail_url
    );
    let _ = writeln!(
        buf,
        "- {}: {} ({})",
        loc.pick("Content Archetype", "内容形态"),
        v.content_style.label(loc),
        v.lane_label
    );
    let _ = writeln!(
        buf,
        "- {}: {} ({}) | {}: {}",
        loc.pick("Channel", "频道"),
        v.channel_title,
        v.channel_handle,
        loc.pick("Subscribers", "当前订阅数"),
        format_compact_views(v.subs)
    );
    let age_h = v.effective_age_hours();
    let vph = v.effective_views_per_hour();
    let age_label = if age_h < 48.0 {
        format!("{age_h:.1} {}", loc.pick("hours old", "小时前发布"))
    } else {
        format!("{} {}", v.age_days, loc.pick("days old", "天前发布"))
    };
    let _ = writeln!(
        buf,
        "- {}: {} ({}, {} {}/hr VPH, {} {}/day, {} {})",
        loc.pick("Total Views", "该片总播放"),
        format_compact_views(v.views),
        age_label,
        format_compact_views(vph),
        loc.pick("views", "播放"),
        format_compact_views(v.views_per_day),
        loc.pick("views", "播放"),
        loc.pick("Duration", "片长"),
        v.duration_fmt
    );
    let _ = writeln!(
        buf,
        "- {}: {} -> {}: {}x | {}: {:.2}x ({}/h) | {}: {}x",
        loc.pick("Channel Long-Form Median", "频道近15期长片中位数"),
        format_compact_views(v.median_views),
        loc.pick("Outlier Multiplier", "中位数异常倍数"),
        v.outlier_multiplier,
        loc.pick("Velocity Multiplier", "相对流速倍数"),
        v.effective_velocity_multiplier(),
        format_compact_views(v.effective_views_per_hour()),
        loc.pick("Views-to-Subs Ratio", "播粉比"),
        v.views_to_subs
    );
    let _ = writeln!(
        buf,
        "- {}: {} {}: {} | {}: {}",
        loc.pick("Engagement", "互动指标"),
        format_compact_views(v.likes),
        loc.pick("likes, comments", "点赞，评论数"),
        format_compact_views(v.comments),
        loc.pick("Channel Pattern", "爆款模式"),
        streak_str
    );

    if !v.recent_uploads.is_empty() {
        let samples: Vec<String> = v
            .recent_uploads
            .iter()
            .take(8)
            .map(|u| format!("{} ({})", format_compact_views(u.views), u.title))
            .collect();
        let _ = writeln!(
            buf,
            "- {}: {}",
            loc.pick("Recent Sibling Uploads Baseline", "同频道近期作品播放基线"),
            samples.join(" | ")
        );
    }

    if !v.description.trim().is_empty() {
        let collapsed = v
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut chars = collapsed.chars();
        let excerpt: String = chars.by_ref().take(320).collect();
        let one_line = if chars.next().is_some() {
            format!("{}...", excerpt.trim_end())
        } else {
            excerpt
        };
        let _ = writeln!(
            buf,
            "- {}: {}",
            loc.pick("Description Excerpt", "简介摘要"),
            one_line
        );
    }

    let comments_slice: &[HotComment] = ctx.materials.map_or(&[], |m| m.comments.as_slice());
    let transcript_slice: &[TranscriptSegment] =
        ctx.materials.map_or(&[], |m| m.transcript.as_slice());

    let chapters = {
        let parsed = parse_description_chapters(&v.description, Some(v.duration_sec));
        if parsed.is_empty() {
            ctx.forensics.map_or_else(Vec::new, |f| f.chapters.clone())
        } else {
            parsed
        }
    };

    let prod_hints = ctx
        .forensics
        .filter(|f| !f.production_hints.is_empty())
        .map_or_else(
            || extract_production_hints(v, &chapters, transcript_slice),
            |f| f.production_hints.clone(),
        );
    if !prod_hints.is_empty() {
        let labels: Vec<&str> = prod_hints.iter().map(|h| h.label(loc)).collect();
        let _ = writeln!(
            buf,
            "- {}: {}",
            loc.pick("Production Format Hints", "制作形态提示标签"),
            labels.join(" · ")
        );
    }

    if let Some(note) = ctx.study_note
        && !note.takeaway_note.trim().is_empty()
    {
        let _ = writeln!(
            buf,
            "- {}: [{}] {}",
            loc.pick("Creator Study Note", "我的拉片笔记"),
            note.workflow_status.label(loc),
            note.takeaway_note.trim()
        );
    }

    if !chapters.is_empty() {
        let _ = writeln!(
            buf,
            "\n## {}\n{}",
            loc.pick(
                "Official Video Chapters (Narrative Skeleton)",
                "官方章节骨架（全片叙事目录）"
            ),
            format_chapters_outline(&chapters, loc)
        );
    }

    let comment_insights = extract_comment_insights(comments_slice, Some(v.duration_sec));

    let retention_block = format_retention_and_reference_section(
        ctx.forensics,
        transcript_slice,
        &chapters,
        &comment_insights,
        v.duration_sec,
        loc,
    );
    if !retention_block.is_empty() {
        buf.push_str(&retention_block);
    }

    let _ = writeln!(
        buf,
        "\n## {}\n{}{}",
        loc.pick("Top Audience Hot Comments", "高赞观众热评样本 (Top 20)"),
        format_hot_comments(comments_slice, loc),
        format_comment_insights_section(&comment_insights, transcript_slice, loc)
    );
    let _ = writeln!(
        buf,
        "\n## {}\n{}",
        loc.pick("Timeline Transcript", "时间轴字幕逐字稿"),
        format_transcript_sections(transcript_slice, &chapters, ctx.transcript_budget, loc)
    );

    buf
}

/// Assembles one of the 4 built-in bilingual forensic AI teardown prompts (strictly zero Emoji).
pub fn build_forensic_prompt(kind: PromptTemplateKind, ctx: &PromptContext<'_>) -> String {
    let dossier = format_evidence_dossier(ctx);
    let target_niche = ctx
        .target_niche
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            ctx.locale.pick(
                "my creator channel / independent product niche",
                "我的自媒体频道 / 目标创作赛道",
            )
        });

    match (kind, ctx.locale) {
        (PromptTemplateKind::FullForensicTeardown, Locale::En) => format!(
            "# Role: YouTube Low-Subscriber Outlier Forensic Analyst\n\
             Analyze why this low-subscriber video achieved a massive algorithmic breakout ({mult}x channel median, {v2s}x subscriber base) without relying on existing creator fame.\n\n\
             {dossier}\n\
             ## Required Forensic Deliverables\n\
             1. **Algorithmic Breakout Root Cause**: Identify the exact market/psychological demand validated by this topic that allowed a small channel to pierce cold-start recommendation pools.\n\
             2. **Packaging Synergy (Title x Thumbnail)**: Explain how the title and visual composition create an immediate curiosity gap without repeating words.\n\
             3. **Full-Arc Retention & Chapter Architecture**: Dissect the 00:00 - 00:15 Click-to-Hook promise confirmation, the 00:00 - 00:45 opening hook, AND the full-video mid-roll pivots, `Most Replayed` peak moments (when available), chapter pacing, timestamp hotspots, and payoff/CTA across the entire transcript.\n\
             4. **Audience Resonance & Unmet Demand Goldmine**: Use the extracted viewer timestamp hotspots, follow-up requests, questions, and debates to pinpoint what triggered peak reactions and what gaps remain unanswered for a superior follow-up video.\n\
             5. **Replicable Playbook**: Distill a concrete, reusable topic + packaging + act-by-act narrative intent blueprint tailored for {target_niche}.\n",
            mult = ctx.outlier.outlier_multiplier,
            v2s = ctx.outlier.views_to_subs,
        ),
        (PromptTemplateKind::FullForensicTeardown, Locale::ZhCn) => format!(
            "# 角色设定：YouTube 低粉黑马爆款法医级拆解专家\n\
             请站在摆脱“大 V 粉丝滤镜偏差”的客观算法视角，深度逆向这条低订阅视频为何能跑出频道平时中位数 {mult}x、播粉比 {v2s}x 的极端突围表现。\n\n\
             {dossier}\n\
             ## 必须输出的五步法医拆解报告\n\
             1. **冷启动破圈底层归因**：该选题切中了哪一个高密度认知盲区、利益痛点或反常识冲突，使其在无粉丝基数的情况下打穿首页推荐池？\n\
             2. **外包装点击协同（封面 x 标题）**：标题与封面视觉锚点是如何分工制造“好奇心缺口”而非机械复读的？\n\
             3. **全片留存与章节叙事骨架**：结合前 15 秒 Click-to-Hook 标题承诺兑现、`00:00 - 00:45` 钩子、`Most Replayed` 高频回看波峰原话（如有）、官方章节与完整正片逐字稿，拆解作者如何在中段设置反转与证据升级、并在结尾完成情绪闭环与 CTA。\n\
             4. **评论区共鸣点与下期选题矿脉**：结合上方自动提炼的“时间戳共鸣热点”与“观众追问/遗漏争议”，精准定位全场最炸瞬间以及观众尚未被满足的痛点（直接转化为下一期超越原片的差异化切角）。\n\
             5. **可复用爆款母版公式**：提炼一套可直接迁移到【{target_niche}】的“选题句式 + 封面构图 + 分幕叙事意图”执行清单。\n",
            mult = ctx.outlier.outlier_multiplier,
            v2s = ctx.outlier.views_to_subs,
        ),
        (PromptTemplateKind::CtrPackagingDiagnosis, Locale::En) => format!(
            "# Role: High-CTR YouTube Packaging & 180px Mobile Feed Strategist\n\
             Conduct a surgical CTR packaging audit on this proven outlier video.\n\n\
             {dossier}\n\
             ## Required CTR Packaging Audit\n\
             1. **Title x Thumbnail Complementarity (Anti-Parrot Test)**: Map what the thumbnail shows visually versus what the title reveals verbally, and pinpoint the exact cognitive gap between them.\n\
             2. **180px Mobile Feed Legibility Diagnosis**: Evaluate focal contrast, visual hierarchy, number/entity anchors, and cognitive load within a 0.8-second scroll window.\n\
             3. **Click-to-Hook Promise Alignment**: Verify whether the opening 00:00 - 00:15 lines immediately validate the packaging promise without clickbait bounce.\n\
             4. **5 High-CTR Packaging Variations**: Generate 5 upgraded [Thumbnail Visual Brief + Non-Repeating Title] pairs adapted for {target_niche}, incorporating unmet audience angles found in the comments.\n"
        ),
        (PromptTemplateKind::CtrPackagingDiagnosis, Locale::ZhCn) => format!(
            "# 角色设定：高点击率（High-CTR）封面与标题包装诊断总监\n\
             请对这条已获真实流量验证的低粉爆款进行外包装点击率缺口（Curiosity Gap）专项解剖。\n\n\
             {dossier}\n\
             ## 必须输出的 CTR 外包装诊断报告\n\
             1. **图文互补与反鹦鹉学舌检验**：拆解封面画面承担了什么直觉冲击，标题文字补充了什么反差信息，两者合体产生了怎样的推理缺口？\n\
             2. **180px 手机信息流微缩可读性审计**：评估在移动端 0.8 秒划屏视窗下的视觉主次焦点、数字/实体锚点对比度与极简信息密度。\n\
             3. **点击预期与前 15 秒兑现度检验**：核验前 15 秒口播是否立刻承接了封面标题的悬念承诺，避免标题党导致的秒退流失。\n\
             4. **5 组高点击包装实战变体**：面向【{target_niche}】，结合评论区观众高频痛点，严格遵循“封面极简视觉锚点 + 标题不复读互补”原则，给出 5 组可直接落地的【封面构图指令 + 标题】组合。\n"
        ),
        (PromptTemplateKind::GoldenHookReverse, Locale::En) => format!(
            "# Role: YouTube Retention Engineer (Opening Hook & Full-Arc Pacing Specialist)\n\
             Perform a line-by-line retention reverse-engineering of the opening 45 seconds and trace how the open loops pay off across the chapters and comment-cited hotspots.\n\n\
             {dossier}\n\
             ## Required Hook Engineering Breakdown\n\
             1. **00:00 - 00:05 Click Confirmation & Pattern Interrupt**: How does the very first sentence validate the viewer's click while avoiding generic greetings?\n\
             2. **Sentence-by-Sentence Beat Map (00:00 - 00:45)**: Tag every line in the Golden Hook Zone by its psychological function (Click Payoff / Credibility Proof / Stakes Escalation / Open Loop / Act-1 Pivot).\n\
             3. **Open-Loop Payoff & Peak Moments**: Trace where the opening loops pay off across the full transcript and why viewer-cited timestamp hotspots triggered spikes in engagement.\n\
             4. **Reusable 45-Second Hook Blueprint**: Write a structural 45-second beat outline (intent per 10-second block, without stiff filler) adapted to {target_niche}.\n"
        ),
        (PromptTemplateKind::GoldenHookReverse, Locale::ZhCn) => format!(
            "# 角色设定：YouTube 黄金前 45 秒留存与全片节奏逆向工程师\n\
             请聚焦上方档案中的 `00:00 - 00:45` 黄金开场钩子区逐字稿，并结合完整正片与评论区时间戳热点，逆向其防划走留存与开环兑现机制。\n\n\
             {dossier}\n\
             ## 必须输出的前 45 秒钩子逆向工程报告\n\
             1. **00:00 - 00:05 首句兑现与零废话切入**：作者是如何砍掉传统寒暄自嗨、在头 5 秒内瞬间兑现封面标题承诺的？\n\
             2. **00:00 - 00:45 逐句节拍拆解表**：按时间轴逐句标注每一段话承担的心理职能（兑现预期 / 亮出硬核证据或工作量 / 拉高代价与冲突 / 抛出主悬念开环 / 丝滑切入第一幕）。\n\
             3. **悬念回收与高光节点追踪**：对照全片章节与评论区时间戳共鸣热点，分析开场埋下的悬念在后半段何时升级、何时兑现。\n\
             4. **45 秒留存钩子迁移大纲**：针对【{target_niche}】，输出一份按 10 秒为单位的开场视听与叙事意图分镜骨架（锁定每拍心理抓手，不写生硬套话）。\n"
        ),
        (PromptTemplateKind::CrossNicheAdaptation, Locale::En) => format!(
            "# Role: Cross-Niche Viral Structural Architect\n\
             Extract the domain-agnostic viral skeleton from this outlier video (chapters, full arc, and unmet viewer demands) and transplant it cleanly into **{target_niche}**.\n\n\
             {dossier}\n\
             ## Required Cross-Niche Adaptation Blueprint\n\
             1. **Skeleton Extraction (De-Domainization)**: Strip away the original industry nouns and express the pure structural tension formula and act progression in 3 concise bullets.\n\
             2. **Audience Equivalency & Differentiation Mapping**: Map the original video's villain/friction, proof mechanism, payoff, and unanswered comment gaps onto concrete equivalents inside **{target_niche}**.\n\
             3. **3 Concrete Adapted Episode Proposals**: For **{target_niche}**, propose 3 distinct outlier concepts, each including:\n\
                - Adapted Title + 180px Thumbnail Visual Anchor\n\
                - Core Contrarian Thesis & Proof Asset Needed\n\
                - 00:00 - 00:45 Opening Hook Beat Sequence & Full Chapter Progression\n"
        ),
        (PromptTemplateKind::CrossNicheAdaptation, Locale::ZhCn) => format!(
            "# 角色设定：跨赛道“借骨还魂”爆款结构移植总师\n\
             请结合原片完整章节逐字稿与评论区观众未满足需求，剥离行业名词，提取经过算法验证的底层爆款叙事骨架，并将其跨界移植到目标赛道：**【{target_niche}】**。\n\n\
             {dossier}\n\
             ## 必须输出的跨赛道借骨改编蓝图\n\
             1. **去行业化母体骨架提取**：抽掉原片的具体名词，用 3 条精炼要点概括其底层“反差张力结构 + 分幕证据升级逻辑 + 结尾情绪收束”。\n\
             2. **跨界角色与差异化增量映射表**：将原片中的“靶子/痛点、硬核实证筹码、高潮爽点”以及评论区暴露的“原片遗漏/追问盲区”逐一映射为【{target_niche}】中的升级版等价物。\n\
             3. **3 套可直接开拍的跨界改编企划**：围绕【{target_niche}】给出 3 个差异化爆款选题方案，每个方案必须包含：\n\
                - 互补型标题 + 180px 手机端高辨识度封面视觉锚点\n\
                - 核心反常识论点与需要准备的实证素材\n\
                - `00:00 - 00:45` 开场钩子节拍推进与完整分幕章节大纲\n"
        ),
    }
}
