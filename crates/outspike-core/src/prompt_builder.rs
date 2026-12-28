use crate::{
    forensics::{
        CommentInsights, VideoChapter, extract_comment_insights, find_transcript_excerpt_at,
        parse_description_chapters,
    },
    i18n::{Locale, tr},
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

    #[must_use]
    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Full => tr::prompts::budget_full_script(locale),
            Self::Compact12k => tr::prompts::budget_compact_12k(locale),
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
    #[must_use]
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
        .partition_point(|ch| f64::from(ch.start_sec) <= threshold)
        .checked_sub(1)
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
                tr::prompts::chapter_len(locale),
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
        return tr::prompts::transcript_not_loaded(locale).to_owned();
    }

    let (hook_segs, body_segs) = partition_golden_hook(segments);
    let mut buf = String::new();

    let _ = writeln!(buf, "### {}", tr::prompts::heading_golden_hook_zone(locale));
    if hook_segs.is_empty() {
        let _ = writeln!(buf, "{}", tr::prompts::hook_no_spoken_lines(locale));
    } else {
        for seg in hook_segs {
            let _ = writeln!(buf, "[{}] {}", seg.timestamp_label(), seg.text);
        }
    }

    if !body_segs.is_empty() {
        let body_heading = match (budget, !chapters.is_empty()) {
            (TranscriptBudget::Full, true) => tr::prompts::heading_body_full_chaptered(locale),
            (TranscriptBudget::Full, false) => tr::prompts::heading_body_full(locale),
            (TranscriptBudget::Compact12k, true) => {
                tr::prompts::heading_body_compact_chaptered(locale)
            }
            (TranscriptBudget::Compact12k, false) => tr::prompts::heading_body_compact(locale),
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
                    let _ = writeln!(buf, "{}", tr::prompts::transcript_truncated_12k(locale));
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
                let _ = writeln!(buf, "{}", tr::prompts::transcript_truncated_12k(locale));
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
        return tr::prompts::comments_not_loaded(locale).to_owned();
    }

    let mut buf = String::new();
    for (idx, c) in comments.iter().take(20).enumerate() {
        let clean_text = c.text.replace('\n', " ");
        let _ = writeln!(
            buf,
            "{}. [{} {}, {} {}] @{}: {}",
            idx + 1,
            c.like_count,
            tr::prompts::unit_likes(locale),
            c.reply_count,
            tr::prompts::unit_replies(locale),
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
            tr::prompts::heading_comment_timestamp_hotspots(locale)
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
                tr::prompts::unit_mentions(locale),
                format_compact_views(anchor.total_likes),
                tr::prompts::unit_total_likes(locale),
                lead_quote
            );
            if let Some(spoken) = find_transcript_excerpt_at(transcript, anchor.anchor_sec) {
                let _ = writeln!(
                    buf,
                    "  - {}: \"{}\"",
                    tr::prompts::label_spoken_around_moment(locale),
                    spoken
                );
            }
        }
    }

    if !insights.demand_signals.is_empty() {
        let _ = writeln!(
            buf,
            "\n### {}",
            tr::prompts::heading_audience_unmet_demands(locale)
        );
        for sig in &insights.demand_signals {
            let _ = writeln!(
                buf,
                "- [{} | {} {}, {} {}] @{}: {}",
                sig.kind.label(locale),
                format_compact_views(sig.like_count),
                tr::prompts::unit_likes(locale),
                sig.reply_count,
                tr::prompts::unit_replies(locale),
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
            tr::prompts::heading_most_replayed_peaks(locale)
        );
        for peak in &bound_curve.peak_windows {
            let chapter_suffix = peak.chapter_title.as_deref().map_or_else(String::new, |t| {
                format!(" | {}: {t}", tr::prompts::label_peak_chapter(locale))
            });
            let _ = writeln!(
                buf,
                "{}. [{}] ({}: {}, {} {}%{} )",
                peak.rank,
                peak.time_range_label(),
                tr::prompts::label_peak(locale),
                peak.peak_timestamp_label(),
                tr::prompts::label_replay_intensity(locale),
                peak.intensity_pct(),
                chapter_suffix,
            );
            if let Some(ref excerpt) = peak.transcript_excerpt
                && !excerpt.trim().is_empty()
            {
                let _ = writeln!(
                    buf,
                    "   - {}: \"{}\"",
                    tr::prompts::label_replayed_spoken_line(locale),
                    excerpt.trim()
                );
            }
            if let Some(anchor_sec) = peak.comment_anchor_sec {
                let _ = writeln!(
                    buf,
                    "   - {}: [{}] ({} {}, {} {})",
                    tr::prompts::label_comment_corroboration(locale),
                    format_duration(anchor_sec),
                    peak.comment_anchor_mentions,
                    tr::prompts::unit_mentions(locale),
                    format_compact_views(peak.comment_anchor_likes),
                    tr::prompts::unit_likes(locale)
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
            tr::prompts::heading_retention_pacing(locale)
        );
        if let Some(ref p) = pacing_owned {
            let unit_lbl = p.unit.short_label(locale);
            let ratio_str = p.hook_to_body_pace_ratio.map_or_else(String::new, |r| {
                format!(" ({}: {r:.2}x)", tr::prompts::label_hook_body_ratio(locale))
            });
            let _ = writeln!(
                buf,
                "- {}: {} {} {} | {} {} {}{}",
                tr::prompts::label_speaking_pace(locale),
                tr::prompts::label_hook_45s(locale),
                p.hook_pace as u64,
                unit_lbl,
                tr::prompts::label_body_45s_plus(locale),
                p.body_pace as u64,
                unit_lbl,
                ratio_str
            );
            let _ = writeln!(
                buf,
                "- {}: {} {} ({:.1} / min) | {}: {:.2}s ({} {} >= 1.5s)",
                tr::prompts::label_numeric_evidence_density(locale),
                p.numeric_evidence_count,
                tr::prompts::unit_concrete_figures(locale),
                p.numeric_density_per_min,
                tr::prompts::label_avg_pause_gap(locale),
                p.avg_gap_sec,
                p.pause_count,
                tr::prompts::unit_pauses(locale)
            );
            if !p.opening_15s_excerpt.trim().is_empty() {
                let _ = writeln!(
                    buf,
                    "- {}: \"{}\" ({} {})",
                    tr::prompts::label_opening_15s_delivery(locale),
                    p.opening_15s_excerpt.trim(),
                    p.opening_15s_units,
                    tr::prompts::unit_spoken_units(locale)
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
                tr::prompts::label_sponsorblock_markers(locale),
                tr::prompts::label_first_cut_in(locale),
                cut_in,
                sb.segment_count,
                tr::prompts::unit_marked_segments(locale),
                sb.total_skippable_sec,
                tr::prompts::label_effective_content_ratio(locale),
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
        tr::prompts::streak_consistent_winner(loc)
    } else {
        tr::prompts::streak_single_breakout(loc)
    };

    let _ = writeln!(buf, "## {}", tr::prompts::heading_evidence_dossier(loc));
    let _ = writeln!(
        buf,
        "- {}: {}",
        tr::prompts::label_video_title(loc),
        v.title
    );
    let _ = writeln!(buf, "- {}: {}", tr::prompts::label_video_url(loc), v.url);
    let _ = writeln!(
        buf,
        "- {}: {}",
        tr::prompts::label_thumbnail_url(loc),
        v.thumbnail_url
    );
    let _ = writeln!(
        buf,
        "- {}: {} ({})",
        tr::prompts::label_content_archetype(loc),
        v.content_style.label(loc),
        v.lane_label
    );
    let _ = writeln!(
        buf,
        "- {}: {} ({}) | {}: {}",
        tr::prompts::label_channel(loc),
        v.channel_title,
        v.channel_handle,
        tr::prompts::label_subscribers_current(loc),
        format_compact_views(v.subs)
    );
    let age_h = v.effective_age_hours();
    let vph = v.effective_views_per_hour();
    let age_label = if age_h < 48.0 {
        format!("{age_h:.1} {}", tr::prompts::unit_hours_old(loc))
    } else {
        format!("{} {}", v.age_days, tr::prompts::unit_days_old(loc))
    };
    let _ = writeln!(
        buf,
        "- {}: {} ({}, {} {}/hr VPH, {} {}/day, {} {})",
        tr::prompts::label_total_views(loc),
        format_compact_views(v.views),
        age_label,
        format_compact_views(vph),
        tr::prompts::unit_views(loc),
        format_compact_views(v.views_per_day),
        tr::prompts::unit_views(loc),
        tr::prompts::label_duration(loc),
        v.duration_fmt
    );
    let _ = writeln!(
        buf,
        "- {}: {} -> {}: {}x | {}: {:.2}x ({}/h) | {}: {}x",
        tr::prompts::label_channel_longform_median(loc),
        format_compact_views(v.median_views),
        tr::prompts::label_outlier_multiplier(loc),
        v.outlier_multiplier,
        tr::prompts::label_velocity_multiplier(loc),
        v.effective_velocity_multiplier(),
        format_compact_views(v.effective_views_per_hour()),
        tr::prompts::label_views_to_subs(loc),
        v.views_to_subs
    );
    let _ = writeln!(
        buf,
        "- {}: {} {}: {} | {}: {}",
        tr::prompts::label_engagement(loc),
        format_compact_views(v.likes),
        tr::prompts::label_likes_comments_sep(loc),
        format_compact_views(v.comments),
        tr::prompts::label_channel_pattern(loc),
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
            tr::prompts::label_recent_sibling_baseline(loc),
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
            tr::prompts::label_description_excerpt(loc),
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
            tr::prompts::label_production_hints(loc),
            labels.join(" · ")
        );
    }

    if let Some(note) = ctx.study_note
        && (!note.takeaway_note.trim().is_empty() || !note.tags.is_empty())
    {
        let clean_note = note.takeaway_note.trim();
        let formatted_tags = if note.tags.is_empty() {
            String::new()
        } else {
            note.tags
                .iter()
                .map(|t| format!("#{}", t.trim().trim_start_matches('#')))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let body = match (!clean_note.is_empty(), !formatted_tags.is_empty()) {
            (true, false) => clean_note.to_owned(),
            (true, true) => format!("{clean_note} ({formatted_tags})"),
            (false, true) => formatted_tags,
            (false, false) => String::new(),
        };
        let _ = writeln!(
            buf,
            "- {}: [{}] {}",
            tr::prompts::label_creator_study_note(loc),
            note.workflow_status.label(loc),
            body
        );
    }

    if !chapters.is_empty() {
        let _ = writeln!(
            buf,
            "\n## {}\n{}",
            tr::prompts::heading_official_chapters(loc),
            format_chapters_outline(&chapters, loc)
        );
    }

    let comment_insights = if !comments_slice.is_empty() {
        extract_comment_insights(comments_slice, Some(v.duration_sec))
    } else if let Some(ext) = ctx.forensics {
        ext.comment_insights.clone()
    } else {
        extract_comment_insights(comments_slice, Some(v.duration_sec))
    };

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
        tr::prompts::heading_top_hot_comments(loc),
        format_hot_comments(comments_slice, loc),
        format_comment_insights_section(&comment_insights, transcript_slice, loc)
    );
    let _ = writeln!(
        buf,
        "\n## {}\n{}",
        tr::prompts::heading_timeline_transcript(loc),
        format_transcript_sections(transcript_slice, &chapters, ctx.transcript_budget, loc)
    );

    buf
}

/// Assembles one of the 4 built-in 5-locale forensic AI teardown prompts (strictly zero Emoji).
#[must_use]
pub fn build_forensic_prompt(kind: PromptTemplateKind, ctx: &PromptContext<'_>) -> String {
    let dossier = format_evidence_dossier(ctx);
    let target_niche = ctx
        .target_niche
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| tr::prompts::default_target_niche(ctx.locale));

    match kind {
        PromptTemplateKind::FullForensicTeardown => tr::prompts::tpl_full_forensic(
            ctx.locale,
            ctx.outlier.outlier_multiplier,
            ctx.outlier.views_to_subs,
            &dossier,
            target_niche,
        ),
        PromptTemplateKind::CtrPackagingDiagnosis => {
            tr::prompts::tpl_ctr_diagnosis(ctx.locale, &dossier, target_niche)
        }
        PromptTemplateKind::GoldenHookReverse => {
            tr::prompts::tpl_hook_reverse(ctx.locale, &dossier, target_niche)
        }
        PromptTemplateKind::CrossNicheAdaptation => {
            tr::prompts::tpl_cross_niche(ctx.locale, target_niche, &dossier)
        }
    }
}
