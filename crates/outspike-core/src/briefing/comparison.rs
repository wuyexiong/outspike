//! Multi-video horizontal topic comparison signal extraction, cohort synthesis, and differentiation heuristics.

use super::{
    AggregatedDemandTheme, CompareVideoInput, ComparedVideoDossier, ComparisonSummaryMetrics,
    CrossVideoHotspot, MAX_COMPARE_VIDEOS, MIN_COMPARE_VIDEOS, PackagingComparisonMatrix,
    TitlePackagingSignals, TopicComparisonBrief,
};
use crate::{
    CoreError, CoreResult,
    forensics::{
        CommentInsights, DemandSignalKind, extract_comment_insights, find_transcript_excerpt_at,
        parse_description_chapters,
    },
    i18n::Locale,
    models::{HotComment, PLATFORM_YOUTUBE, TranscriptSegment},
    retention::{
        ProductionHintKind, bind_retention_peaks, compute_pacing_telemetry,
        extract_production_hints,
    },
    scoring::{compute_median_u64, format_compact_views, format_duration, round2},
    transcript::partition_golden_hook,
};
use std::collections::{HashMap, HashSet};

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

pub(super) fn analyze_title_signals(title: &str) -> TitlePackagingSignals {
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

pub(super) fn collapse_and_truncate(text: &str, max_chars: usize) -> String {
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
