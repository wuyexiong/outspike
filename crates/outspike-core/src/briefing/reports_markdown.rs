//! JSON, Markdown, and AI prompt formatters for multi-video comparisons, local swipe atoms, watchlist, and scan feeds.

use super::{
    AtomSearchReport, ScanDiscoveryReport, TopicComparisonBrief, WatchlistHotReport,
    comparison::collapse_and_truncate,
};
use crate::{
    CoreResult,
    i18n::Locale,
    models::VideoOutlier,
    scoring::{format_compact_views, format_duration, round2},
};
use std::{collections::BTreeMap, fmt::Write as _};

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
