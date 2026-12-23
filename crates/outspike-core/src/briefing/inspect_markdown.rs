//! Markdown formatters for single-video forensic inspect and Creator Lab channel DNA reports.

use super::{ChannelLabReport, VideoInspectReport};
use crate::{
    i18n::{Locale, tr},
    models::TranscriptSegment,
    scoring::{format_compact_views, format_duration, round2},
};
use std::fmt::Write as _;

/// Renders a [`VideoInspectReport`] as clean, zero-emoji Markdown ready for humans or LLM pipelines.
#[must_use]
pub fn render_video_inspect_markdown(report: &VideoInspectReport, locale: Locale) -> String {
    let v = &report.video;
    let mut out = String::with_capacity(4_096);

    let _ = writeln!(out, "# {}", v.title);
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: {} | {}: {}\n",
        tr::briefing::lbl_platform(locale),
        report.platform,
        tr::briefing::lbl_video_id(locale),
        v.video_id,
        tr::briefing::lbl_source_url(locale),
        v.url
    );

    let _ = writeln!(out, "## {}", tr::briefing::insp_sec_baseline(locale));
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {}",
        tr::briefing::lbl_channel(locale),
        v.channel_title,
        v.channel_handle,
        tr::briefing::lbl_subscribers(locale),
        format_compact_views(v.subs)
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {} | {}: {}x | {}: {}x | {}: {}x",
        tr::briefing::insp_lbl_views(locale),
        format_compact_views(v.views),
        tr::briefing::insp_lbl_median_15(locale),
        format_compact_views(v.median_views),
        tr::briefing::insp_lbl_multiplier(locale),
        round2(v.outlier_multiplier),
        tr::briefing::insp_lbl_vel_multiplier(locale),
        round2(v.effective_velocity_multiplier()),
        tr::briefing::insp_lbl_views_subs(locale),
        round2(v.views_to_subs)
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {} ({} {}) | {}: {}/h | {}: {}/d",
        tr::briefing::lbl_duration(locale),
        v.duration_fmt,
        tr::briefing::insp_lbl_published_date(locale),
        v.published_at,
        v.age_days.round() as u32,
        tr::briefing::insp_unit_days_ago(locale),
        tr::briefing::lbl_vph(locale),
        format_compact_views(v.effective_views_per_hour()),
        tr::briefing::insp_lbl_daily_velocity(locale),
        format_compact_views(v.views_per_day)
    );
    let _ = writeln!(
        out,
        "- {}: {} likes / {} comments | {}: {}",
        tr::briefing::insp_lbl_engagement(locale),
        format_compact_views(v.likes),
        format_compact_views(v.comments),
        tr::briefing::insp_lbl_style(locale),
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
            tr::briefing::insp_lbl_prod_hints(locale),
            hints.join(" | ")
        );
    }

    if let Some(ref note) = report.study_note {
        let _ = writeln!(
            out,
            "- {}: [{}] {}",
            tr::briefing::insp_lbl_study_note(locale),
            note.workflow_status.label(locale),
            if note.takeaway_note.trim().is_empty() {
                "-"
            } else {
                note.takeaway_note.trim()
            }
        );
    }

    if !report.chapters.is_empty() {
        let _ = writeln!(out, "\n## {}", tr::briefing::insp_sec_chapters(locale));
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
        let _ = writeln!(out, "\n## {}", tr::briefing::insp_sec_peaks(locale));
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
                tr::briefing::insp_lbl_peak(locale),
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
                    tr::briefing::insp_lbl_spoken_line(locale),
                    spoken.trim()
                );
            }
            if let Some(anchor_sec) = peak.comment_anchor_sec {
                let _ = writeln!(
                    out,
                    "   - {}: [{}] ({} {}, {} likes)",
                    tr::briefing::insp_lbl_comment_anchor(locale),
                    format_duration(anchor_sec),
                    peak.comment_anchor_mentions,
                    tr::briefing::unit_mentions(locale),
                    format_compact_views(peak.comment_anchor_likes)
                );
            }
        }
    }

    if report.pacing.is_some() || report.sponsor_summary.is_some() {
        let _ = writeln!(out, "\n## {}", tr::briefing::insp_sec_pacing(locale));
        if let Some(ref p) = report.pacing {
            let unit = p.unit.short_label(locale);
            let _ = writeln!(
                out,
                "- {}: {} {} {} | {} {} {}",
                tr::briefing::insp_lbl_speaking_pace(locale),
                tr::briefing::insp_lbl_hook_45s(locale),
                p.hook_pace.round() as u64,
                unit,
                tr::briefing::insp_lbl_body_45s(locale),
                p.body_pace.round() as u64,
                unit
            );
            let _ = writeln!(
                out,
                "- {}: {} ({:.1}/min) | {}: {:.2}s ({} pauses)",
                tr::briefing::insp_lbl_numeric_evidence(locale),
                p.numeric_evidence_count,
                p.numeric_density_per_min,
                tr::briefing::insp_lbl_avg_gap(locale),
                p.avg_gap_sec,
                p.pause_count
            );
            if !p.opening_15s_excerpt.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "- {}: \"{}\"",
                    tr::briefing::insp_lbl_click_to_hook_15s(locale),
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
                tr::briefing::insp_lbl_first_cut_in(locale),
                first,
                sb.segment_count,
                tr::briefing::insp_unit_segments(locale),
                sb.total_skippable_sec,
                tr::briefing::insp_lbl_effective_ratio(locale),
                ratio
            );
        }
    }

    if !report.comment_insights.is_empty() {
        let _ = writeln!(out, "\n## {}", tr::briefing::insp_sec_comments(locale));
        if !report.comment_insights.demand_signals.is_empty() {
            let _ = writeln!(out, "\n### {}", tr::briefing::insp_sub_demands(locale));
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
            let _ = writeln!(out, "\n### {}", tr::briefing::insp_sub_hotspots(locale));
            for anchor in &report.comment_insights.timestamp_anchors {
                let quote = anchor.sample_quotes.first().map_or_else(String::new, |q| {
                    format!(" @{}: \"{}\"", q.author, q.excerpt)
                });
                let _ = writeln!(
                    out,
                    "- [{}] ({} {}, {} likes){}",
                    anchor.timestamp_label(),
                    anchor.mention_count,
                    tr::briefing::unit_mentions(locale),
                    format_compact_views(anchor.total_likes),
                    quote
                );
            }
        }
    }

    if !report.transcript.is_empty() {
        let _ = writeln!(out, "\n## {}", tr::briefing::insp_sec_transcript(locale));
        if !report.golden_hook_transcript.is_empty() {
            let _ = writeln!(out, "\n### {}", tr::briefing::insp_sub_hook_zone(locale));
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
            let _ = writeln!(out, "\n### {}", tr::briefing::insp_sub_main_body(locale));
            for seg in body_segs {
                let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text);
            }
        }
    }

    out
}

/// Renders a [`ChannelLabReport`] as clean Markdown for terminal or LLM consumption.
#[must_use]
pub fn render_channel_dna_markdown(report: &ChannelLabReport, locale: Locale) -> String {
    let p = &report.profile;
    let c = &p.contrast;
    let clean = &c.cleaning;
    let mut out = String::with_capacity(4_096);

    let _ = writeln!(out, "# {} ({})", p.channel_title, p.channel_handle);
    let _ = writeln!(
        out,
        "\n> {}: `{}` | {}: `{}` | {}: {}\n",
        tr::briefing::lbl_platform(locale),
        report.platform,
        tr::briefing::dna_lbl_channel_id(locale),
        p.channel_id,
        tr::briefing::dna_lbl_home_url(locale),
        p.channel_url
    );

    let _ = writeln!(out, "## {}", tr::briefing::dna_sec_baseline(locale));
    let _ = writeln!(
        out,
        "- {}: {} | {}: {} | {}: {:.1}% | {}: {:.1}d | {}: {}",
        tr::briefing::lbl_subscribers(locale),
        format_compact_views(p.subs),
        tr::briefing::dna_lbl_longform_median(locale),
        format_compact_views(p.median_views),
        tr::briefing::dna_lbl_breakout_rate(locale),
        c.breakout_rate_2x_pct,
        tr::briefing::dna_lbl_median_cadence(locale),
        c.median_cadence_days,
        tr::briefing::dna_lbl_avg_film_duration(locale),
        format_duration(c.avg_duration_sec)
    );
    let _ = writeln!(
        out,
        "- {}: {} fetched -> {} organic long-form, {} matured (>=7d) [dropped: {} Shorts (<180s), {} cold-start (<7d), {} paid-ad (<0.15%)]",
        tr::briefing::dna_lbl_sample_cleaning(locale),
        clean.total_fetched,
        clean.organic_longform_count,
        clean.matured_sample_count,
        clean.dropped_shorts,
        clean.dropped_cold_start,
        clean.dropped_paid_ad
    );

    if let Some(ref cmp) = report.self_comparison {
        let _ = writeln!(out, "\n## {}", tr::briefing::dna_sec_vs_my_channel(locale));
        let _ = writeln!(
            out,
            "- {}: {} ({}) | {}: {} ({:.2}x) | {}: {} ({:.2}x) | {}: {:+}s | {}: {:+.1}d | {}: {:+.1}%",
            tr::briefing::dna_lbl_my_channel(locale),
            cmp.self_channel_title,
            cmp.self_channel_handle,
            tr::briefing::dna_lbl_subs_short(locale),
            format_compact_views(cmp.self_subs),
            cmp.subs_ratio,
            tr::briefing::dna_lbl_median_short(locale),
            format_compact_views(cmp.self_median_views),
            cmp.median_views_ratio,
            tr::briefing::dna_lbl_duration_delta(locale),
            cmp.duration_delta_sec,
            tr::briefing::dna_lbl_cadence_delta(locale),
            cmp.cadence_delta_days,
            tr::briefing::dna_lbl_breakout_delta(locale),
            cmp.breakout_rate_delta_pct
        );
    }

    let _ = writeln!(out, "\n## {}", tr::briefing::dna_sec_top_bottom(locale));
    if let (Some(top), Some(bot)) = (&c.top_20, &c.bottom_20) {
        let _ = writeln!(
            out,
            "| {} | Top 20% (n={}) | Bottom 20% (n={}) |",
            tr::briefing::dna_col_metric(locale),
            top.video_count,
            bot.video_count
        );
        let _ = writeln!(out, "| :--- | ---: | ---: |");
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            tr::briefing::lbl_median_views(locale),
            format_compact_views(top.median_views),
            format_compact_views(bot.median_views)
        );
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            tr::briefing::dna_row_avg_duration(locale),
            format_duration(top.avg_duration_sec),
            format_duration(bot.avg_duration_sec)
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}d | {:.1}d |",
            tr::briefing::dna_row_avg_upload_gap(locale),
            top.avg_upload_gap_days,
            bot.avg_upload_gap_days
        );
        let _ = writeln!(
            out,
            "| {} | {:.1} | {:.1} |",
            tr::briefing::dna_row_avg_title_chars(locale),
            top.title_style.avg_title_chars,
            bot.title_style.avg_title_chars
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            tr::briefing::dna_row_has_number(locale),
            top.title_style.has_number_pct,
            bot.title_style.has_number_pct
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            tr::briefing::dna_row_has_question(locale),
            top.title_style.has_question_pct,
            bot.title_style.has_question_pct
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            tr::briefing::dna_row_negative_warning(locale),
            top.title_style.has_negative_warning_pct,
            bot.title_style.has_negative_warning_pct
        );
        let _ = writeln!(
            out,
            "| {} | {:.1}% | {:.1}% |",
            tr::briefing::dna_row_has_brackets(locale),
            top.title_style.has_brackets_pct,
            bot.title_style.has_brackets_pct
        );
    } else {
        let _ = writeln!(out, "{}", tr::briefing::dna_empty_top_bottom(locale));
    }

    if !p.series_clusters.is_empty() {
        let _ = writeln!(out, "\n## {}", tr::briefing::dna_sec_series(locale));
        for cluster in &p.series_clusters {
            let _ = writeln!(
                out,
                "- **{}** ({} {}, {} {}, {:.2}x avg) -- {}",
                cluster.pattern_label,
                cluster.video_count,
                tr::briefing::dna_unit_episodes(locale),
                tr::briefing::dna_lbl_median_lower(locale),
                format_compact_views(cluster.median_views),
                cluster.avg_multiplier,
                cluster.sample_titles.join(" / ")
            );
        }
    }

    if let Some(ref inf) = p.inflection {
        let _ = writeln!(out, "\n## {}", tr::briefing::dna_sec_inflection(locale));
        let _ = writeln!(
            out,
            "- **{}** (`{}` | {})",
            inf.title, inf.video_id, inf.published_at
        );
        let _ = writeln!(
            out,
            "  - {}: {} ({:.2}x vs prior median {}) -> post median {} ({:.2}x baseline lift)",
            tr::briefing::dna_lbl_trajectory(locale),
            format_compact_views(inf.views),
            inf.spike_vs_prior,
            format_compact_views(inf.prior_median_views),
            format_compact_views(inf.post_median_views),
            inf.baseline_lift_ratio
        );
    }

    if !p.recent_uploads.is_empty() {
        let _ = writeln!(out, "\n## {}", tr::briefing::dna_sec_recent_uploads(locale));
        let _ = writeln!(
            out,
            "| # | {} | {} | {} | {} | {} |",
            tr::briefing::col_title(locale),
            tr::briefing::col_views(locale),
            tr::briefing::col_mult(locale),
            tr::briefing::col_len(locale),
            tr::briefing::col_published(locale)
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
