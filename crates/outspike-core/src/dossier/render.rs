//! JSON serialization and tool-agnostic Markdown rendering for [`SourceDossier`].

use super::{DossierScope, ObjectiveVideoMetrics, SourceDossier, VideoSourceFactSheet};
use crate::{
    CoreResult,
    i18n::{Locale, tr},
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
            tr::dossier::age_hours_ago_suffix(locale)
        )
    } else {
        format!(
            "{}{}",
            metrics.age_days.round() as u32,
            tr::dossier::age_days_ago_suffix(locale)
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
        tr::dossier::sec_hard_metrics(locale)
    );
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {}",
        tr::dossier::lbl_channel(locale),
        src.channel_title,
        src.channel_handle,
        tr::dossier::lbl_subscribers(locale),
        format_compact_views(m.subs)
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {}/h | {}: {}/d",
        tr::dossier::lbl_views_full(locale),
        format_compact_views(m.views),
        tr::dossier::lbl_vph_full(locale),
        format_compact_views(m.views_per_hour),
        tr::dossier::lbl_daily_velocity(locale),
        format_compact_views(m.views_per_day)
    );
    let _ = writeln!(
        out,
        "- {}: {} ({} {}) | {}: {:.2}x | {}: {:.2}x | {}: {:.2}x",
        tr::dossier::lbl_channel_median(locale),
        format_compact_views(m.channel_median_views),
        m.recent_longform_count,
        tr::dossier::unit_uploads_sample(locale),
        tr::dossier::lbl_channel_multiplier(locale),
        m.outlier_multiplier,
        tr::dossier::lbl_velocity_multiplier(locale),
        m.velocity_multiplier,
        tr::dossier::lbl_views_subs(locale),
        m.views_to_subs
    );
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {} ({}s)",
        tr::dossier::lbl_published_time(locale),
        m.published_at,
        format_age_label(m, locale),
        tr::dossier::lbl_video_duration(locale),
        m.duration_fmt,
        m.duration_sec
    );
    let _ = writeln!(
        out,
        "- {}: {} likes ({:.2}%) / {} comments | {}: {}",
        tr::dossier::lbl_engagement_data(locale),
        format_compact_views(m.likes),
        m.like_to_view_ratio_pct,
        format_compact_views(m.comments),
        tr::dossier::lbl_thumbnail_link(locale),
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
            tr::dossier::sb_first_segment_at(locale),
            first,
            sb.segment_count,
            tr::dossier::sb_unit_segments(locale),
            sb.total_skippable_sec,
            tr::dossier::sb_non_sponsor_ratio(locale),
            ratio
        );
    }
    if let Some(ref p) = src.pacing {
        let unit = p.unit.short_label(locale);
        let _ = writeln!(
            out,
            "- {}: {} {} {} / {} {} {} | {}: {}",
            tr::dossier::lbl_speaking_pace(locale),
            tr::dossier::lbl_first_45s(locale),
            p.hook_pace.round() as u64,
            unit,
            tr::dossier::lbl_body_45s_plus(locale),
            p.body_pace.round() as u64,
            unit,
            tr::dossier::lbl_numeric_mentions(locale),
            p.numeric_evidence_count
        );
    }
    if let Some(ref note) = src.study_note
        && !note.takeaway_note.trim().is_empty()
    {
        let _ = writeln!(
            out,
            "- {}: [{}] {}",
            tr::dossier::lbl_saved_note(locale),
            note.workflow_status.label(locale),
            note.takeaway_note.trim()
        );
    }

    // 2. Description Products, Tools & Reference Links
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        tr::dossier::sec_extracted_links(locale)
    );
    if src.description_references.is_empty() {
        let _ = writeln!(out, "{}", tr::dossier::empty_desc_links(locale));
    } else {
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            tr::dossier::col_category(locale),
            tr::dossier::col_label_context(locale),
            tr::dossier::col_cleaned_url(locale)
        );
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        for r in &src.description_references {
            let safe_label = r.label.replace(['|', '\r', '\n'], "/");
            let safe_url = r.url.replace('|', "%7C");
            let _ = writeln!(
                out,
                "| {} | {} | {} |",
                r.kind.label(locale),
                safe_label,
                safe_url
            );
        }
    }

    // 3. Official Chapters Outline
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        tr::dossier::sec_chapters_outline(locale)
    );
    if src.chapters.is_empty() {
        let _ = writeln!(out, "{}", tr::dossier::empty_chapters(locale));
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
        tr::dossier::sec_retention_peaks(locale)
    );
    if src.retention_peaks.is_empty() {
        let _ = writeln!(out, "{}", tr::dossier::empty_retention_peaks(locale));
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
                tr::dossier::lbl_peak(locale),
                peak.peak_timestamp_label,
                peak.intensity_pct,
                ch_part
            );
            if let Some(ref quote) = peak.verbatim_quote {
                let _ = writeln!(
                    out,
                    "   - {}: \"{}\"",
                    tr::dossier::lbl_verbatim_line(locale),
                    quote
                );
            }
            if let Some(anchor_sec) = peak.comment_anchor_sec {
                let _ = writeln!(
                    out,
                    "   - {}: [{}] ({} {}, {} likes)",
                    tr::dossier::lbl_corroborating_comment(locale),
                    format_duration(anchor_sec),
                    peak.comment_anchor_mentions,
                    tr::dossier::unit_mentions(locale),
                    format_compact_views(peak.comment_anchor_likes)
                );
            }
        }
    }

    // 5. Audience Questions & Debate Pain Points
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        tr::dossier::sec_audience_questions(locale)
    );
    if src.audience_questions_and_debates.is_empty() && src.comment_timestamp_hotspots.is_empty() {
        let _ = writeln!(out, "{}", tr::dossier::empty_audience_questions(locale));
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
                "\n{heading_prefix}# {}",
                tr::dossier::sub_viewer_hotspots(locale)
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
                    tr::dossier::unit_mentions(locale),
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
        tr::dossier::sec_complete_transcript(locale)
    );
    if src.transcript_sections.is_empty() {
        let _ = writeln!(out, "{}", tr::dossier::empty_transcript(locale));
    } else {
        for sec in &src.transcript_sections {
            if let Some(ch_no) = sec.chapter_index {
                let _ = writeln!(
                    out,
                    "\n{heading_prefix}# {ch_no}. [{}] {}",
                    sec.timestamp_label, sec.chapter_title
                );
            } else {
                let _ = writeln!(
                    out,
                    "\n{heading_prefix}# [{}] {}",
                    sec.timestamp_label, sec.chapter_title
                );
            }
            for seg in &sec.segments {
                let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text.trim());
            }
        }
    }
}

/// Renders a strictly tool-agnostic [`SourceDossier`] as clean, zero-emoji Markdown.
#[must_use]
pub fn render_source_dossier_markdown(dossier: &SourceDossier, locale: Locale) -> String {
    let mut out = String::with_capacity(8_192);

    match dossier.scope {
        DossierScope::Single => {
            if let Some(src) = dossier.sources.first() {
                let _ = writeln!(
                    out,
                    "# {}: {}",
                    tr::dossier::single_md_title(locale),
                    src.title
                );
                let _ = writeln!(
                    out,
                    "\n> {}: `{}` | {}: `{}` | {}: `{}` | {}: {}\n",
                    tr::dossier::lbl_schema(locale),
                    dossier.schema_version,
                    tr::dossier::lbl_platform(locale),
                    dossier.platform,
                    tr::dossier::lbl_video_id(locale),
                    src.video_id,
                    tr::dossier::lbl_url(locale),
                    src.url
                );
                render_single_fact_sheet_sections(&mut out, src, "##", locale);
            }
        }
        DossierScope::MultiSource => {
            let _ = writeln!(
                out,
                "# {} ({} {})",
                tr::dossier::multi_md_title(locale),
                dossier.video_count,
                tr::dossier::multi_title_videos_unit(locale)
            );
            let _ = writeln!(
                out,
                "\n> {}: `{}` | {}: `{}` | {}: {}\n",
                tr::dossier::lbl_schema(locale),
                dossier.schema_version,
                tr::dossier::lbl_platform(locale),
                dossier.platform,
                tr::dossier::multi_lbl_sources_count(locale),
                dossier.video_count
            );

            if let Some(ref syn) = dossier.cross_source_synthesis {
                let sum = &syn.metrics_summary;
                let _ = writeln!(out, "## {}", tr::dossier::multi_sec_metrics_matrix(locale));
                let _ = writeln!(
                    out,
                    "- {}: {} ({}: {}) | {}: {}/h ({}: {}/h) | {}: {}/d",
                    tr::dossier::lbl_median_views(locale),
                    format_compact_views(sum.median_views),
                    tr::dossier::lbl_max(locale),
                    format_compact_views(sum.max_views),
                    tr::dossier::lbl_median_vph(locale),
                    format_compact_views(sum.median_views_per_hour),
                    tr::dossier::lbl_max(locale),
                    format_compact_views(sum.max_views_per_hour),
                    tr::dossier::lbl_median_daily(locale),
                    format_compact_views(sum.median_views_per_day)
                );
                let _ = writeln!(
                    out,
                    "- {}: {:.2}x ({}: {:.2}x) | {}: {} | {}: {} -- {} ({}: {})",
                    tr::dossier::lbl_median_multiplier(locale),
                    sum.median_multiplier,
                    tr::dossier::lbl_max(locale),
                    sum.max_multiplier,
                    tr::dossier::lbl_median_subs(locale),
                    format_compact_views(sum.median_subs),
                    tr::dossier::lbl_duration_band(locale),
                    format_duration(sum.min_duration_sec),
                    format_duration(sum.max_duration_sec),
                    tr::dossier::lbl_avg(locale),
                    format_duration(sum.avg_duration_sec)
                );
                let _ = writeln!(
                    out,
                    "- {}: {}/{} {} | {}/{} {} | {}/{} {}\n",
                    tr::dossier::lbl_signal_coverage(locale),
                    sum.sources_with_transcript,
                    dossier.video_count,
                    tr::dossier::unit_transcripts(locale),
                    sum.sources_with_comments,
                    dossier.video_count,
                    tr::dossier::unit_comment_sets(locale),
                    sum.sources_with_retention_peaks,
                    dossier.video_count,
                    tr::dossier::unit_most_replayed_curves(locale)
                );

                let _ = writeln!(
                    out,
                    "| # | {} | {} | {} | {} | {} | {} | {} | {} |",
                    tr::dossier::col_title(locale),
                    tr::dossier::col_channel_subs(locale),
                    tr::dossier::col_views_short(locale),
                    tr::dossier::col_vph_short(locale),
                    tr::dossier::col_daily_short(locale),
                    tr::dossier::col_mult_short(locale),
                    tr::dossier::col_len_short(locale),
                    tr::dossier::col_published_short(locale)
                );
                let _ = writeln!(
                    out,
                    "| ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |"
                );
                for src in &dossier.sources {
                    let m = &src.metrics;
                    let safe_title = src
                        .title
                        .replace(['|', '\r', '\n'], "/")
                        .replace('[', "(")
                        .replace(']', ")");
                    let safe_url = src.url.replace('|', "%7C");
                    let _ = writeln!(
                        out,
                        "| {} | [{}]({}) | {} ({}) | {} | {}/h | {}/d | {:.2}x | {} | {} |",
                        src.index,
                        safe_title,
                        safe_url,
                        src.channel_title.replace(['|', '\r', '\n'], "/"),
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
                let _ = writeln!(out, "\n## {}", tr::dossier::multi_sec_merged_links(locale));
                if syn.all_unique_references.is_empty() {
                    let _ = writeln!(out, "{}", tr::dossier::multi_empty_links(locale));
                } else {
                    if !syn.shared_references.is_empty() {
                        let _ =
                            writeln!(out, "\n### {}", tr::dossier::multi_sub_shared_links(locale));
                        for r in &syn.shared_references {
                            let _ = writeln!(
                                out,
                                "- [{} | {} {}] **{}** -- {} (`{}`)",
                                r.kind.label(locale),
                                r.source_video_ids.len(),
                                tr::dossier::multi_unit_cited_sources(locale),
                                r.label,
                                r.url,
                                r.source_video_ids.join(", ")
                            );
                        }
                    }
                    let _ = writeln!(out, "\n### {}", tr::dossier::multi_sub_all_links(locale));
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} |",
                        tr::dossier::col_category(locale),
                        tr::dossier::col_label_short(locale),
                        tr::dossier::col_cleaned_url(locale),
                        tr::dossier::col_sources_videos(locale)
                    );
                    let _ = writeln!(out, "| :--- | :--- | :--- | :--- |");
                    for r in &syn.all_unique_references {
                        let _ = writeln!(
                            out,
                            "| {} | {} | {} | {} |",
                            r.kind.label(locale),
                            r.label.replace(['|', '\r', '\n'], "/"),
                            r.url.replace('|', "%7C"),
                            r.source_video_ids.join(", ")
                        );
                    }
                }

                // Shared Pain Points & Questions
                let _ = writeln!(out, "\n## {}", tr::dossier::multi_sec_shared_pains(locale));
                if !syn.shared_pain_point_keywords.is_empty() {
                    let _ = writeln!(
                        out,
                        "- {}: {}\n",
                        tr::dossier::multi_lbl_recurring_terms(locale),
                        syn.shared_pain_point_keywords.join(", ")
                    );
                }
                if syn.shared_pain_points.is_empty() {
                    let _ = writeln!(out, "{}", tr::dossier::multi_empty_pains(locale));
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
                    let _ = writeln!(out, "\n## {}", tr::dossier::multi_sec_cross_peaks(locale));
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
                    tr::dossier::multi_heading_source(locale),
                    src.index,
                    src.title,
                    src.video_id
                );
                let _ = writeln!(out, "- {}: {}\n", tr::dossier::lbl_url(locale), src.url);
                render_single_fact_sheet_sections(&mut out, src, "###", locale);
            }
        }
    }

    out
}
