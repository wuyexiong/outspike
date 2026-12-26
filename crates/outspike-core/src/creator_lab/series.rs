//! Repeatable series / title formula clustering (EN & CJK) and contemporary breakout inflection detection.

use super::{
    BreakoutInflection, EMERGING_MAX_AGE_DAYS, EMERGING_MAX_SUBS, INFLECTION_MIN_BASELINE_LIFT,
    INFLECTION_MIN_SPIKE_MULT, SeriesCluster, parse_ymd_date,
};
use crate::{
    models::VideoOutlier,
    scoring::{compute_median_u64, round2},
};
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};

const STOPWORDS_EN: &[&str] = &[
    "the", "a", "an", "to", "of", "in", "on", "for", "and", "or", "is", "are", "was", "were", "be",
    "with", "at", "by", "from", "as", "it", "its", "that", "this", "these", "those", "my", "your",
    "our", "their", "his", "her", "you", "we", "i",
];

fn normalize_numbers_for_template(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '$' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            out.push_str("$[N]");
            i += 1;
            while i < chars.len()
                && (chars[i].is_ascii_digit()
                    || matches!(chars[i], ',' | '.' | 'k' | 'K' | 'm' | 'M' | 'b' | 'B'))
            {
                i += 1;
            }
            continue;
        }
        if ch.is_ascii_digit() {
            out.push_str("[N]");
            while i < chars.len()
                && (chars[i].is_ascii_digit() || matches!(chars[i], ',' | '.' | '%'))
            {
                i += 1;
            }
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn is_cjk(ch: char) -> bool {
    matches!(ch, '\u{4E00}'..='\u{9FFF}' | '\u{3040}'..='\u{30FF}' | '\u{AC00}'..='\u{D7AF}')
}

/// Extracts the first contiguous leading CJK run (after optional leading bracketed tag or whitespace/number)
/// so mixed titles like `"Cursor 教程 | 实战"` never glue distant non-adjacent CJK characters together.
fn extract_leading_contiguous_cjk_hook(title: &str) -> Option<String> {
    let mut rest = title.trim();
    if rest.starts_with('【')
        && let Some(close) = rest.find('】')
    {
        rest = rest[close + '】'.len_utf8()..].trim_start();
    } else if rest.starts_with('[')
        && let Some(close) = rest.find(']')
    {
        rest = rest[close + 1..].trim_start();
    }
    rest =
        rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '#' | '-' | '·' | ':'));
    let cjk_run: String = rest.chars().take_while(|c| is_cjk(*c)).take(4).collect();
    (cjk_run.chars().count() >= 4).then_some(cjk_run)
}

fn extract_title_template_candidates(title: &str) -> Vec<(String, String, u32)> {
    let mut candidates = Vec::new();
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return candidates;
    }
    let normalized = normalize_numbers_for_template(trimmed);

    // 1. Explicit CJK bracketed column tag: `【...】`
    if let Some(open) = normalized.find('【')
        && let Some(rel_close) = normalized[open + '【'.len_utf8()..].find('】')
    {
        let inner = normalized[open + '【'.len_utf8()..open + '【'.len_utf8() + rel_close].trim();
        let len = inner.chars().count();
        if (2..=18).contains(&len) {
            let key = format!("cjk_bracket:{}", inner.to_ascii_lowercase());
            let label = format!("【{inner}】...");
            candidates.push((key, label, 5));
        }
    }

    // 2. Explicit delimiter series prefix (`Prefix: ...` / `Prefix | ...` / `Prefix：...`)
    for sep in [": ", "：", " | "] {
        if let Some((prefix, rest)) = normalized.split_once(sep) {
            let p = prefix.trim();
            let p_len = p.chars().count();
            if (4..=36).contains(&p_len) && !rest.trim().is_empty() {
                let key = format!("prefix:{}", p.to_ascii_lowercase());
                let label = format!("{p}{sep}[Topic]");
                candidates.push((key, label, 5));
                break;
            }
        }
    }

    // 3. Explicit trailing series suffix (`... | Series Name`)
    if let Some((head, suffix)) = normalized.rsplit_once(" | ") {
        let s = suffix.trim();
        let s_len = s.chars().count();
        if (3..=30).contains(&s_len) && !head.trim().is_empty() {
            let key = format!("suffix:{}", s.to_ascii_lowercase());
            let label = format!("[Topic] | {s}");
            candidates.push((key, label, 5));
        }
    }

    // 4. English/Latin opening 3-word and 2-word hook skeletons
    let tokens: Vec<String> = normalized
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '[' | ']' | '$'))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();

    if tokens.len() >= 3 {
        let lead3 = &tokens[..3];
        let content_words = lead3
            .iter()
            .filter(|w| !STOPWORDS_EN.contains(&w.as_str()))
            .count();
        if content_words >= 1 {
            let key = format!("lead3:{}", lead3.join(" "));
            let label = format!("{} ...", lead3.join(" "));
            candidates.push((key, label, 4));
        }
    }
    if tokens.len() >= 2 {
        let lead2 = &tokens[..2];
        let content_words = lead2
            .iter()
            .filter(|w| !STOPWORDS_EN.contains(&w.as_str()))
            .count();
        if content_words >= 1 {
            let key = format!("lead2:{}", lead2.join(" "));
            let label = format!("{} ...", lead2.join(" "));
            candidates.push((key, label, 2));
        }
    }

    // 5. Contiguous CJK leading 4-char column hook (e.g. `深度拆解...`, `独立开发...`)
    if let Some(cjk_lead) = extract_leading_contiguous_cjk_hook(trimmed) {
        let key = format!("cjk4:{cjk_lead}");
        let label = format!("{cjk_lead}...");
        candidates.push((key, label, 3));
    }

    candidates
}

/// Detects repeatable title/format series clusters across a channel's matured uploads (`>= 2` videos per cluster).
pub fn detect_series_clusters(videos: &[&VideoOutlier], median_views: u64) -> Vec<SeriesCluster> {
    if videos.len() < 2 {
        return Vec::new();
    }
    let safe_median = median_views.max(100) as f64;

    let mut groups: HashMap<String, (String, u32, Vec<usize>)> = HashMap::new();
    for (idx, video) in videos.iter().enumerate() {
        let mut seen_for_video = HashSet::new();
        for (key, label, weight) in extract_title_template_candidates(&video.title) {
            if seen_for_video.insert(key.clone()) {
                groups
                    .entry(key)
                    .or_insert_with(|| (label, weight, Vec::new()))
                    .2
                    .push(idx);
            }
        }
    }

    let mut ranked: Vec<(String, String, u32, Vec<usize>)> = groups
        .into_iter()
        .filter(|(_, (_, _, idxs))| idxs.len() >= 2)
        .map(|(k, (label, weight, idxs))| (k, label, weight, idxs))
        .collect();

    ranked.sort_by(|a, b| {
        let score_a = (a.2 as usize) * a.3.len();
        let score_b = (b.2 as usize) * b.3.len();
        score_b
            .cmp(&score_a)
            .then_with(|| b.3.len().cmp(&a.3.len()))
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut assigned = HashSet::new();
    let mut clusters = Vec::new();

    for (_key, label, _weight, idxs) in ranked {
        let available: Vec<usize> = idxs
            .into_iter()
            .filter(|idx| !assigned.contains(idx))
            .collect();
        if available.len() < 2 {
            continue;
        }
        for &idx in &available {
            assigned.insert(idx);
        }

        let mut members: Vec<&VideoOutlier> = available.iter().map(|&idx| videos[idx]).collect();
        members.sort_by(|a, b| {
            b.views
                .cmp(&a.views)
                .then_with(|| a.video_id.cmp(&b.video_id))
        });

        let views: Vec<u64> = members.iter().map(|v| v.views).collect();
        let cluster_median = compute_median_u64(&views).unwrap_or(0);
        let avg_mult = members
            .iter()
            .map(|v| v.views as f64 / safe_median)
            .sum::<f64>()
            / members.len() as f64;

        clusters.push(SeriesCluster {
            pattern_label: label,
            video_count: members.len(),
            median_views: cluster_median,
            avg_multiplier: round2(avg_mult),
            sample_video_ids: members.iter().take(4).map(|v| v.video_id.clone()).collect(),
            sample_titles: members.iter().take(3).map(|v| v.title.clone()).collect(),
        });

        if clusters.len() >= 6 {
            break;
        }
    }

    clusters.sort_by(|a, b| {
        b.avg_multiplier
            .total_cmp(&a.avg_multiplier)
            .then_with(|| b.video_count.cmp(&a.video_count))
            .then_with(|| a.pattern_label.cmp(&b.pattern_label))
    });
    clusters
}

/// Locates the first contemporary breakout inflection video for an emerging channel
/// (`subs <= 50K`, channel created or observed first upload within `12` months):
/// first upload jumping `>= 5x` over prior median AND lifting both the immediate post-window
/// and subsequent overall median by `>= 25%`.
pub fn detect_breakout_inflection(
    subs: u64,
    total_video_count: u64,
    channel_published_at: Option<&str>,
    matured_videos: &[&VideoOutlier],
    now_utc: DateTime<Utc>,
) -> Option<BreakoutInflection> {
    detect_breakout_inflection_with_window(
        subs,
        total_video_count,
        matured_videos.len(),
        channel_published_at,
        matured_videos,
        now_utc,
    )
}

pub(super) fn detect_breakout_inflection_with_window(
    subs: u64,
    total_video_count: u64,
    observed_raw_count: usize,
    channel_published_at: Option<&str>,
    matured_videos: &[&VideoOutlier],
    now_utc: DateTime<Utc>,
) -> Option<BreakoutInflection> {
    if subs == 0 || subs > EMERGING_MAX_SUBS || matured_videos.len() < 4 {
        return None;
    }

    let today = now_utc.date_naive();
    let parsed_channel_created = channel_published_at.and_then(parse_ymd_date);
    let created_within_12m =
        parsed_channel_created.is_some_and(|d| (today - d).num_days() <= EMERGING_MAX_AGE_DAYS);

    // Input `matured_videos` follows reverse-playlist order (newest -> oldest). Preserve reverse
    // index as tie-breaker so same-day `"YYYY-MM-DD"` uploads keep true chronological order.
    let mut indexed: Vec<(usize, &VideoOutlier)> =
        matured_videos.iter().copied().enumerate().collect();
    indexed.sort_by(|(idx_a, a), (idx_b, b)| {
        a.published_at
            .cmp(&b.published_at)
            .then_with(|| idx_b.cmp(idx_a))
            .then_with(|| a.video_id.cmp(&b.video_id))
    });
    let chronological: Vec<&VideoOutlier> = indexed.into_iter().map(|(_, v)| v).collect();

    let earliest_upload_within_12m = chronological
        .first()
        .and_then(|v| parse_ymd_date(&v.published_at))
        .is_some_and(|d| (today - d).num_days() <= EMERGING_MAX_AGE_DAYS);

    // Only allow `earliest_upload_within_12m` to override an older `channel_published_at` when
    // the fetched window actually covers the channel's entire upload history (`total_video_count <= observed_raw_count`).
    let observed_all_uploads = total_video_count == 0
        || (total_video_count as usize) <= observed_raw_count.max(matured_videos.len());
    let is_emerging = created_within_12m
        || (earliest_upload_within_12m
            && (parsed_channel_created.is_none() || observed_all_uploads)
            && total_video_count <= 60);
    if !is_emerging {
        return None;
    }

    for idx in 2..chronological.len().saturating_sub(1) {
        let prior_views: Vec<u64> = chronological[..idx].iter().map(|v| v.views).collect();
        let post_slice = &chronological[idx + 1..];
        let post_views: Vec<u64> = post_slice.iter().map(|v| v.views).collect();
        let immediate_len = post_slice.len().min(3);
        let immediate_post_views: Vec<u64> = post_slice[..immediate_len]
            .iter()
            .map(|v| v.views)
            .collect();

        let prior_median = compute_median_u64(&prior_views).unwrap_or(0).max(100);
        let post_median = compute_median_u64(&post_views).unwrap_or(0);
        let immediate_post_median = compute_median_u64(&immediate_post_views).unwrap_or(0);

        let candidate = chronological[idx];
        let spike_vs_prior = candidate.views as f64 / prior_median as f64;
        let baseline_lift_ratio = post_median as f64 / prior_median as f64;
        let immediate_lift_ratio = immediate_post_median as f64 / prior_median as f64;

        if spike_vs_prior >= INFLECTION_MIN_SPIKE_MULT
            && baseline_lift_ratio >= INFLECTION_MIN_BASELINE_LIFT
            && immediate_lift_ratio >= INFLECTION_MIN_BASELINE_LIFT
        {
            return Some(BreakoutInflection {
                video_id: candidate.video_id.clone(),
                title: candidate.title.clone(),
                published_at: candidate.published_at.clone(),
                views: candidate.views,
                prior_median_views: prior_median,
                post_median_views: post_median,
                spike_vs_prior: round2(spike_vs_prior),
                baseline_lift_ratio: round2(baseline_lift_ratio),
            });
        }
    }

    None
}
