//! JSON, Markdown, and AI prompt formatters for multi-video comparisons, local swipe atoms, watchlist, and scan feeds.

use super::{
    AtomSearchReport, ScanDiscoveryReport, TopicComparisonBrief, WatchlistHotReport,
    comparison::collapse_and_truncate,
};
use crate::{
    CoreResult,
    i18n::{Locale, tr},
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
#[must_use]
pub fn render_comparison_brief_markdown(brief: &TopicComparisonBrief, locale: Locale) -> String {
    let mut out = String::with_capacity(6_144);

    let _ = writeln!(out, "# {}", tr::briefing::cmp_md_title(locale));
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: {} | {}: {} | {}: {}x | {}: {} -- {}\n",
        tr::briefing::lbl_platform(locale),
        brief.platform,
        tr::briefing::cmp_lbl_videos_compared(locale),
        brief.video_count,
        tr::briefing::lbl_median_views(locale),
        format_compact_views(brief.summary.median_views),
        tr::briefing::cmp_lbl_median_mult(locale),
        brief.summary.median_multiplier,
        tr::briefing::cmp_lbl_duration_band(locale),
        format_duration(brief.summary.min_duration_sec),
        format_duration(brief.summary.max_duration_sec)
    );

    // 1. Side-by-side matrix
    let _ = writeln!(out, "## {}", tr::briefing::cmp_sec1_scorecard(locale));
    let _ = writeln!(
        out,
        "| # | {} | {} | {} | {} | {} | {} | {} |",
        tr::briefing::col_title(locale),
        tr::briefing::col_channel_subs(locale),
        tr::briefing::col_views(locale),
        tr::briefing::col_mult(locale),
        tr::briefing::col_v_sub(locale),
        tr::briefing::col_len(locale),
        tr::briefing::cmp_col_cached_signals(locale)
    );
    let _ = writeln!(
        out,
        "| ---: | :--- | :--- | ---: | ---: | ---: | ---: | :--- |"
    );
    for v in &brief.videos {
        let safe_title = v
            .title
            .replace(['|', '\r', '\n'], "/")
            .replace('[', "(")
            .replace(']', ")");
        let safe_url = v.url.replace('|', "%7C");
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
            safe_url,
            v.channel_title.replace(['|', '\r', '\n'], "/"),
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
    let _ = writeln!(out, "\n## {}", tr::briefing::cmp_sec2_packaging(locale));
    let _ = writeln!(
        out,
        "- {}: {}--{} {} ({}: {:.1})",
        tr::briefing::cmp_lbl_title_length(locale),
        pkg.title_char_min,
        pkg.title_char_max,
        tr::briefing::cmp_unit_chars(locale),
        tr::briefing::cmp_lbl_avg_lower(locale),
        pkg.avg_title_chars
    );
    let _ = writeln!(
        out,
        "- {}: {}/{} {} | {}/{} {} | {}/{} {} | {}/{} {} | {}/{} {}",
        tr::briefing::cmp_lbl_title_framing(locale),
        pkg.with_numbers_count,
        brief.video_count,
        tr::briefing::cmp_lbl_numbers(locale),
        pkg.with_questions_count,
        brief.video_count,
        tr::briefing::cmp_lbl_questions(locale),
        pkg.with_negative_warnings_count,
        brief.video_count,
        tr::briefing::cmp_lbl_neg_warning(locale),
        pkg.with_brackets_count,
        brief.video_count,
        tr::briefing::cmp_lbl_brackets(locale),
        pkg.chapter_structured_count,
        brief.video_count,
        tr::briefing::cmp_lbl_has_chapters(locale)
    );
    if !pkg.shared_keywords.is_empty() {
        let _ = writeln!(
            out,
            "- {}: {}",
            tr::briefing::cmp_lbl_shared_keywords(locale),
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
            tr::briefing::cmp_lbl_shared_prod_hints(locale),
            labels.join(" | ")
        );
    }

    // 3. Per-video hooks, chapters & retention peaks
    let _ = writeln!(out, "\n## {}", tr::briefing::cmp_sec3_per_video(locale));
    for v in &brief.videos {
        let _ = writeln!(
            out,
            "\n### {}. {} (`{}` | {:.2}x | {})",
            v.index, v.title, v.video_id, v.outlier_multiplier, v.duration_fmt
        );
        let _ = writeln!(
            out,
            "- {}: {} | {}: {}",
            tr::briefing::cmp_lbl_thumbnail(locale),
            v.thumbnail_url,
            tr::briefing::lbl_channel(locale),
            v.channel_handle
        );
        if let Some(ref note) = v.study_note
            && !note.takeaway_note.trim().is_empty()
        {
            let _ = writeln!(
                out,
                "- {}: [{}] {}",
                tr::briefing::cmp_lbl_creator_note(locale),
                note.workflow_status.label(locale),
                note.takeaway_note.trim()
            );
        }
        if let Some(ref hook) = v.golden_hook_excerpt {
            let _ = writeln!(
                out,
                "- {}: {}",
                tr::briefing::cmp_lbl_golden_hook(locale),
                hook
            );
        } else {
            let _ = writeln!(
                out,
                "- {}: {}",
                tr::briefing::cmp_lbl_golden_hook(locale),
                tr::briefing::cmp_hook_not_cached(locale)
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
                tr::briefing::cmp_lbl_chapters_short(locale),
                outline.join(" -> ")
            );
        }
        if !v.retention_peaks.is_empty() {
            let _ = writeln!(out, "- {}:", tr::briefing::cmp_lbl_most_replayed(locale));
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
    let _ = writeln!(out, "\n## {}", tr::briefing::cmp_sec4_demands(locale));
    if brief.shared_unmet_demands.is_empty() {
        let _ = writeln!(out, "{}", tr::briefing::cmp_empty_demands(locale));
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
        let _ = writeln!(out, "\n## {}", tr::briefing::cmp_sec5_hotspots(locale));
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
        let _ = writeln!(out, "\n## {}", tr::briefing::cmp_sec6_diff_notes(locale));
        for line in &brief.differentiation_angles {
            let _ = writeln!(out, "- {line}");
        }
    }

    out
}

/// Builds a ready-to-paste 5-locale AI Differentiation & Next-Video Synthesis Prompt from a [`TopicComparisonBrief`].
#[must_use]
pub fn build_comparison_ai_prompt(
    brief: &TopicComparisonBrief,
    target_niche: Option<&str>,
    locale: Locale,
) -> String {
    let md_brief = render_comparison_brief_markdown(brief, locale);
    let niche = target_niche
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| tr::briefing::cmp_default_target_niche(locale));

    tr::briefing::cmp_ai_prompt(locale, brief.video_count, niche, &md_brief)
}

/// Renders an [`AtomSearchReport`] as clean Markdown.
#[must_use]
pub fn render_atom_search_markdown(report: &AtomSearchReport, locale: Locale) -> String {
    let mut out = String::with_capacity(2_048);
    let _ = writeln!(out, "# {}", tr::briefing::atom_md_title(locale));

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
        tr::briefing::atom_filter_all_records(locale).to_owned()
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
        tr::briefing::atom_lbl_filters(locale),
        filter_desc,
        tr::briefing::atom_lbl_total_matches(locale),
        report.total_matches
    );

    if !report.atoms.is_empty() {
        let _ = writeln!(
            out,
            "## {} ({})",
            tr::briefing::atom_sec_swipe_library(locale),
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
                    tr::briefing::atom_lbl_note(locale),
                    atom.takeaway_note.trim()
                );
            }
        }
    }

    if !report.study_notes.is_empty() {
        let _ = writeln!(
            out,
            "\n## {} ({})",
            tr::briefing::atom_sec_study_notes(locale),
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
                    tr::briefing::atom_lbl_takeaway(locale),
                    note.takeaway_note.trim()
                );
            }
        }
    }

    if report.total_matches == 0 {
        let _ = writeln!(out, "{}", tr::briefing::atom_empty_results(locale));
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
#[must_use]
pub fn render_watchlist_hot_markdown(report: &WatchlistHotReport, locale: Locale) -> String {
    let mut out = String::with_capacity(4_096);
    let _ = writeln!(out, "# {}", tr::briefing::wl_md_title(locale));
    let group_label = report
        .group
        .as_deref()
        .unwrap_or_else(|| tr::briefing::wl_all_groups(locale));
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: `{}d` | {}: {} | {}: {} | {}: {} | {}: {} | {}: {}\n",
        tr::briefing::wl_lbl_data_source(locale),
        report.data_source,
        tr::briefing::lbl_window(locale),
        report.days,
        tr::briefing::wl_lbl_group(locale),
        group_label,
        tr::briefing::lbl_duration(locale),
        report.duration_mode.label(locale),
        tr::briefing::wl_lbl_sort(locale),
        report.sort_by.label(locale),
        tr::briefing::wl_lbl_channels(locale),
        report.tracked_channel_count,
        tr::briefing::wl_lbl_videos(locale),
        report.video_count
    );

    if !report.rss_failed_channels.is_empty() {
        let _ = writeln!(
            out,
            "- {}: {} ({})\n",
            tr::briefing::wl_lbl_skipped_rss(locale),
            report.rss_failed_channels.len(),
            report.rss_failed_channels.join(", ")
        );
    }

    if report.videos.is_empty() {
        let _ = writeln!(out, "{}", tr::briefing::wl_empty_results(locale));
        return out;
    }

    let _ = writeln!(
        out,
        "| # | {} | {} | {} | {} | {} | {} | {} | {} |",
        tr::briefing::col_title(locale),
        tr::briefing::col_channel_subs(locale),
        tr::briefing::col_views(locale),
        tr::briefing::lbl_vph(locale),
        tr::briefing::col_daily(locale),
        tr::briefing::col_mult(locale),
        tr::briefing::col_len(locale),
        tr::briefing::col_age(locale)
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
#[must_use]
pub fn render_scan_discovery_markdown(report: &ScanDiscoveryReport, locale: Locale) -> String {
    let mut out = String::with_capacity(4_096);
    let _ = writeln!(
        out,
        "# {}: {}",
        tr::briefing::scan_md_title(locale),
        report.pack_name
    );
    let dur_scope = if report.include_long {
        tr::briefing::scan_dur_4m_plus(locale)
    } else {
        tr::briefing::scan_dur_4_20m(locale)
    };
    let _ = writeln!(
        out,
        "\n> {}: `{}` (`{}`) | {}: {} | {}: `{}d` | {}: `{}` | {}: {} | {}: {} | {}: `{}` | {}: {} | {}: {}\n",
        tr::briefing::scan_lbl_target(locale),
        report.pack_id,
        report.target_kind,
        tr::briefing::scan_lbl_mode(locale),
        report.mode.label(locale),
        tr::briefing::lbl_window(locale),
        report.days,
        tr::briefing::scan_lbl_order(locale),
        report.search_order.as_api_param(),
        tr::briefing::scan_lbl_duration(locale),
        dur_scope,
        tr::briefing::scan_lbl_local_sort(locale),
        report.sort_by.label(locale),
        tr::briefing::scan_lbl_source(locale),
        report.data_source,
        tr::briefing::scan_lbl_quota_spent(locale),
        report.quota_units_spent,
        tr::briefing::scan_lbl_hit_count(locale),
        report.video_count
    );

    if report.videos.is_empty() {
        let _ = writeln!(out, "{}", tr::briefing::scan_empty_results(locale));
        return out;
    }

    let _ = writeln!(
        out,
        "| # | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
        tr::briefing::col_title(locale),
        tr::briefing::col_channel_subs(locale),
        tr::briefing::col_views(locale),
        tr::briefing::lbl_vph(locale),
        tr::briefing::scan_col_vel_mult(locale),
        tr::briefing::scan_col_mult_median(locale),
        tr::briefing::col_v_sub(locale),
        tr::briefing::col_len(locale),
        tr::briefing::col_age(locale)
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
