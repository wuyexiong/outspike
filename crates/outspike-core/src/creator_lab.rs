//! Creator Lab deep channel DNA analytics (Stage 2 / Step 2.1):
//! - Strict long-form upload sample cleaning (`<180s` Shorts, `<7d` cold-start, `<0.15%` paid-ad)
//! - `Top 20%` vs `Bottom 20%` controlled contrast matrix (`>= 10` matured uploads)
//! - Repeatable series / title formula clustering (EN & CJK)
//! - Contemporary breakout inflection detection for emerging channels (`<= 50K` subs, `<= 12mo`)
//! - `My Channel` side-by-side creator benchmarking

use crate::{
    models::{ChannelRecentUpload, VideoOutlier},
    scoring::{compute_median_u64, round2},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const MIN_LONGFORM_DURATION_SEC: u32 = 180;
pub const MIN_MATURED_AGE_DAYS: f64 = 7.0;
pub const MIN_CONTRAST_SAMPLE_COUNT: usize = 10;
pub const EMERGING_MAX_SUBS: u64 = 50_000;
pub const EMERGING_MAX_AGE_DAYS: i64 = 365;
pub const INFLECTION_MIN_SPIKE_MULT: f64 = 5.0;
pub const INFLECTION_MIN_BASELINE_LIFT: f64 = 1.25;

/// Transparent record of how many fetched uploads were retained or dropped during DNA cleaning.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelCleaningReport {
    pub total_fetched: usize,
    pub dropped_shorts: usize,
    pub dropped_cold_start: usize,
    pub dropped_paid_ad: usize,
    pub organic_longform_count: usize,
    pub matured_sample_count: usize,
}

/// Objective structural title signal rates for a cohort (`0.0..=100.0` percentages).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TitleStyleRates {
    pub avg_title_chars: f64,
    pub has_number_pct: f64,
    pub has_question_pct: f64,
    pub has_negative_warning_pct: f64,
    pub has_brackets_pct: f64,
}

/// Aggregated performance and packaging signals for either the `Top 20%` or `Bottom 20%` cohort.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CohortMetrics {
    pub video_count: usize,
    pub median_views: u64,
    pub avg_views: u64,
    pub avg_duration_sec: u32,
    pub avg_upload_gap_days: f64,
    pub title_style: TitleStyleRates,
}

/// Controlled comparison between a creator's `Top 20%` winners and `Bottom 20%` underperformers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelCohortContrast {
    pub sample_size: usize,
    pub breakout_rate_2x_pct: f64,
    pub median_cadence_days: f64,
    pub avg_duration_sec: u32,
    pub overall_title_style: TitleStyleRates,
    pub top_20: Option<CohortMetrics>,
    pub bottom_20: Option<CohortMetrics>,
    pub cleaning: ChannelCleaningReport,
}

/// Detected repeatable series or recurring title formula used by a creator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeriesCluster {
    pub pattern_label: String,
    pub video_count: usize,
    pub median_views: u64,
    pub avg_multiplier: f64,
    pub sample_video_ids: Vec<String>,
    pub sample_titles: Vec<String>,
}

/// Contemporary breakout inflection upload on an emerging channel (`<= 50K` subs, `<= 12` months).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BreakoutInflection {
    pub video_id: String,
    pub title: String,
    pub published_at: String,
    pub views: u64,
    pub prior_median_views: u64,
    pub post_median_views: u64,
    pub spike_vs_prior: f64,
    pub baseline_lift_ratio: f64,
}

/// Persisted Creator Lab channel DNA profile (`channel_dna_profiles`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelDnaProfile {
    pub channel_id: String,
    pub channel_handle: String,
    pub channel_title: String,
    #[serde(default)]
    pub channel_url: String,
    #[serde(default)]
    pub channel_published_at: Option<String>,
    pub is_self_channel: bool,
    pub subs: u64,
    #[serde(default)]
    pub video_count: u64,
    pub sample_count: usize,
    pub median_views: u64,
    pub contrast: ChannelCohortContrast,
    #[serde(default)]
    pub series_clusters: Vec<SeriesCluster>,
    #[serde(default)]
    pub inflection_video_id: Option<String>,
    #[serde(default)]
    pub inflection: Option<BreakoutInflection>,
    /// Up to 50 organic long-form uploads (including fresh `<7d` uploads for Packaging Wall & Watchlist).
    #[serde(default)]
    pub recent_uploads: Vec<VideoOutlier>,
    pub last_synced_unix: i64,
    pub updated_at_unix: i64,
}

/// Side-by-side delta comparing a benchmark peer channel against the creator's own `My Channel`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelSelfComparison {
    pub self_channel_id: String,
    pub self_channel_title: String,
    pub self_channel_handle: String,
    pub self_subs: u64,
    pub self_median_views: u64,
    pub self_avg_duration_sec: u32,
    pub self_cadence_days: f64,
    pub self_breakout_rate_2x_pct: f64,
    pub subs_ratio: f64,
    pub median_views_ratio: f64,
    pub duration_delta_sec: i64,
    pub cadence_delta_days: f64,
    pub breakout_rate_delta_pct: f64,
}

/// Raw channel metadata + fetched uploads passed into [`analyze_channel_dna`].
#[derive(Clone, Debug)]
pub struct ChannelDnaInput {
    pub channel_id: String,
    pub channel_handle: String,
    pub channel_title: String,
    pub channel_url: String,
    pub channel_published_at: Option<String>,
    pub subs: u64,
    pub video_count: u64,
    pub is_self_channel: bool,
    pub raw_uploads: Vec<VideoOutlier>,
}

const NEGATIVE_WARNING_EN: &[&str] = &[
    "stop",
    "never",
    "don't",
    "dont",
    "avoid",
    "mistake",
    "mistakes",
    "wrong",
    "worst",
    "killed",
    "trap",
    "scam",
    "failed",
    "failing",
    "dead",
    "ruined",
    "lying",
    "warning",
    "regret",
    "quit",
    "broke",
    "broken",
    "dangerous",
];

const NEGATIVE_WARNING_ZH: &[&str] = &[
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
    "崩了",
    "踩坑",
    "致命",
    "别买",
    "别做",
];

fn is_paid_ad_fake_spike(views: u64, likes: u64) -> bool {
    likes > 0 && views >= 15_000 && (likes as f64 / views as f64) < 0.0015
}

fn title_has_number(title: &str) -> bool {
    title.chars().any(|ch| ch.is_ascii_digit())
}

fn title_has_question(title: &str) -> bool {
    title.contains('?') || title.contains('？')
}

fn title_has_brackets(title: &str) -> bool {
    (title.contains('(') && title.contains(')'))
        || (title.contains('[') && title.contains(']'))
        || (title.contains('（') && title.contains('）'))
        || (title.contains('【') && title.contains('】'))
}

fn title_has_negative_warning(title: &str) -> bool {
    if NEGATIVE_WARNING_ZH.iter().any(|kw| title.contains(kw)) {
        return true;
    }
    let lower = title.to_ascii_lowercase();
    let mut cur = String::new();
    let mut words = Vec::new();
    for ch in lower.chars() {
        if ch.is_ascii_alphanumeric() || (ch == '\'' && !cur.is_empty()) {
            cur.push(ch);
        } else if !cur.is_empty() {
            words.push(cur.trim_end_matches('\'').to_owned());
            cur.clear();
        }
    }
    if !cur.is_empty() {
        words.push(cur.trim_end_matches('\'').to_owned());
    }
    words
        .iter()
        .any(|w| NEGATIVE_WARNING_EN.contains(&w.as_str()))
}

fn compute_title_style_rates(videos: &[&VideoOutlier]) -> TitleStyleRates {
    if videos.is_empty() {
        return TitleStyleRates::default();
    }
    let n = videos.len() as f64;
    let total_chars: usize = videos.iter().map(|v| v.title.chars().count()).sum();
    let num_cnt = videos.iter().filter(|v| title_has_number(&v.title)).count();
    let q_cnt = videos
        .iter()
        .filter(|v| title_has_question(&v.title))
        .count();
    let neg_cnt = videos
        .iter()
        .filter(|v| title_has_negative_warning(&v.title))
        .count();
    let br_cnt = videos
        .iter()
        .filter(|v| title_has_brackets(&v.title))
        .count();

    TitleStyleRates {
        avg_title_chars: round1(total_chars as f64 / n),
        has_number_pct: round1(num_cnt as f64 * 100.0 / n),
        has_question_pct: round1(q_cnt as f64 * 100.0 / n),
        has_negative_warning_pct: round1(neg_cnt as f64 * 100.0 / n),
        has_brackets_pct: round1(br_cnt as f64 * 100.0 / n),
    }
}

#[inline]
fn round1(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

fn parse_ymd_date(raw: &str) -> Option<NaiveDate> {
    let prefix = raw.trim().get(..10)?;
    NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()
}

/// Computes upload-gap-in-days for each video (time elapsed since the immediately preceding upload)
/// and returns `(gap_map_by_video_id, median_cadence_days)`.
fn compute_upload_gaps(videos: &[&VideoOutlier]) -> (HashMap<String, f64>, f64) {
    let mut dated: Vec<(NaiveDate, &str)> = videos
        .iter()
        .filter_map(|v| parse_ymd_date(&v.published_at).map(|d| (d, v.video_id.as_str())))
        .collect();
    if dated.len() < 2 {
        return (HashMap::new(), 0.0);
    }
    // Sort chronologically oldest -> newest
    dated.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

    let mut gap_by_id = HashMap::with_capacity(dated.len());
    let mut all_gaps: Vec<f64> = Vec::with_capacity(dated.len().saturating_sub(1));
    for pair in dated.windows(2) {
        let diff_days = (pair[1].0 - pair[0].0).num_days().max(0) as f64;
        gap_by_id.insert(pair[1].1.to_owned(), diff_days);
        if diff_days <= 365.0 {
            all_gaps.push(diff_days);
        }
    }

    let median_cadence = if all_gaps.is_empty() {
        0.0
    } else {
        all_gaps.sort_by(f64::total_cmp);
        let mid = all_gaps.len() / 2;
        if all_gaps.len() % 2 == 1 {
            round1(all_gaps[mid])
        } else {
            round1(f64::midpoint(all_gaps[mid - 1], all_gaps[mid]))
        }
    };

    (gap_by_id, median_cadence)
}

fn build_cohort_metrics(
    slice: &[&VideoOutlier],
    gap_by_id: &HashMap<String, f64>,
) -> CohortMetrics {
    if slice.is_empty() {
        return CohortMetrics::default();
    }
    let views: Vec<u64> = slice.iter().map(|v| v.views).collect();
    let median_views = compute_median_u64(&views).unwrap_or(0);
    let total_views: u128 = views.iter().map(|&v| u128::from(v)).sum();
    let avg_views = u64::try_from(total_views / (slice.len() as u128)).unwrap_or(u64::MAX);
    let total_dur: u64 = slice.iter().map(|v| u64::from(v.duration_sec)).sum();
    let avg_duration_sec = u32::try_from(total_dur / (slice.len() as u64)).unwrap_or(0);

    let gaps: Vec<f64> = slice
        .iter()
        .filter_map(|v| gap_by_id.get(&v.video_id).copied())
        .filter(|g| *g <= 365.0)
        .collect();
    let avg_upload_gap_days = if gaps.is_empty() {
        0.0
    } else {
        round1(gaps.iter().sum::<f64>() / gaps.len() as f64)
    };

    CohortMetrics {
        video_count: slice.len(),
        median_views,
        avg_views,
        avg_duration_sec,
        avg_upload_gap_days,
        title_style: compute_title_style_rates(slice),
    }
}

// ── Repeatable Series / Title Formula Clustering ──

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

fn extract_title_template_candidates(title: &str) -> Vec<(String, String, u32)> {
    // Returns Vec<(canonical_key, display_label, specificity_weight)>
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

    // 5. CJK leading 4-char column hook (e.g. `深度拆解...`, `独立开发...`)
    let cjk_lead: String = normalized
        .chars()
        .filter(|c| is_cjk(*c) || matches!(c, '[' | 'N' | ']'))
        .take(4)
        .collect();
    if cjk_lead.chars().filter(|c| is_cjk(*c)).count() >= 4 {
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

    // Map pattern_key -> (display_label, weight, Vec<video_index>)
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

// ── Contemporary Breakout Inflection Detection ──

/// Locates the first contemporary breakout inflection video for an emerging channel
/// (`subs <= 50K`, channel created or first long-form upload within `12` months):
/// first upload jumping `>= 5x` over prior median AND lifting the subsequent median by `>= 25%`.
pub fn detect_breakout_inflection(
    subs: u64,
    total_video_count: u64,
    channel_published_at: Option<&str>,
    matured_videos: &[&VideoOutlier],
    now_utc: DateTime<Utc>,
) -> Option<BreakoutInflection> {
    if subs == 0 || subs > EMERGING_MAX_SUBS || matured_videos.len() < 4 {
        return None;
    }

    let today = now_utc.date_naive();
    let created_within_12m = channel_published_at
        .and_then(parse_ymd_date)
        .is_some_and(|d| (today - d).num_days() <= EMERGING_MAX_AGE_DAYS);

    let mut chronological: Vec<&VideoOutlier> = matured_videos.to_vec();
    chronological.sort_by(|a, b| {
        a.published_at
            .cmp(&b.published_at)
            .then_with(|| a.video_id.cmp(&b.video_id))
    });

    let earliest_upload_within_12m = chronological
        .first()
        .and_then(|v| parse_ymd_date(&v.published_at))
        .is_some_and(|d| (today - d).num_days() <= EMERGING_MAX_AGE_DAYS);

    let is_emerging = created_within_12m || (earliest_upload_within_12m && total_video_count <= 60);
    if !is_emerging {
        return None;
    }

    // Need at least 2 prior uploads and 1 subsequent upload to verify a durable baseline lift.
    for idx in 2..chronological.len().saturating_sub(1) {
        let prior_views: Vec<u64> = chronological[..idx].iter().map(|v| v.views).collect();
        let post_views: Vec<u64> = chronological[idx + 1..].iter().map(|v| v.views).collect();
        let prior_median = compute_median_u64(&prior_views).unwrap_or(0).max(100);
        let post_median = compute_median_u64(&post_views).unwrap_or(0);

        let candidate = chronological[idx];
        let spike_vs_prior = candidate.views as f64 / prior_median as f64;
        let baseline_lift_ratio = post_median as f64 / prior_median as f64;

        if spike_vs_prior >= INFLECTION_MIN_SPIKE_MULT
            && baseline_lift_ratio >= INFLECTION_MIN_BASELINE_LIFT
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

/// Runs the complete Creator Lab DNA analysis pipeline over a channel's up-to-50 recent uploads.
pub fn analyze_channel_dna(input: ChannelDnaInput, now_utc: DateTime<Utc>) -> ChannelDnaProfile {
    let mut cleaning = ChannelCleaningReport {
        total_fetched: input.raw_uploads.len(),
        ..ChannelCleaningReport::default()
    };

    let mut organic_longform: Vec<VideoOutlier> = Vec::with_capacity(input.raw_uploads.len());
    let mut matured_indices: Vec<usize> = Vec::new();

    for upload in input.raw_uploads {
        let title_lower = upload.title.to_ascii_lowercase();
        if upload.duration_sec < MIN_LONGFORM_DURATION_SEC || title_lower.contains("#shorts") {
            cleaning.dropped_shorts += 1;
            continue;
        }
        if upload.views == 0 {
            continue;
        }
        if is_paid_ad_fake_spike(upload.views, upload.likes) {
            cleaning.dropped_paid_ad += 1;
            continue;
        }

        let idx = organic_longform.len();
        if upload.age_days < MIN_MATURED_AGE_DAYS {
            cleaning.dropped_cold_start += 1;
        } else {
            matured_indices.push(idx);
        }
        organic_longform.push(upload);
    }

    cleaning.organic_longform_count = organic_longform.len();
    cleaning.matured_sample_count = matured_indices.len();

    let matured_views: Vec<u64> = matured_indices
        .iter()
        .map(|&i| organic_longform[i].views)
        .collect();
    let organic_views: Vec<u64> = organic_longform.iter().map(|v| v.views).collect();

    let median_views = compute_median_u64(&matured_views)
        .or_else(|| compute_median_u64(&organic_views))
        .unwrap_or(0);

    // Build 15-upload sibling summary array for right-pane Inspector math chart
    let sibling_summaries: Vec<ChannelRecentUpload> = organic_longform
        .iter()
        .take(15)
        .map(|v| ChannelRecentUpload {
            video_id: v.video_id.clone(),
            title: v.title.clone(),
            views: v.views,
            duration_sec: v.duration_sec,
            published_at: v.published_at.clone(),
        })
        .collect();

    // Rescore every organic long-form upload against this channel's true matured median
    let safe_median = median_views.max(100) as f64;
    let safe_subs = input.subs.max(1) as f64;
    let is_streak = (median_views as f64 / safe_subs) >= 2.0 && organic_longform.len() >= 3;
    for item in &mut organic_longform {
        item.subs = input.subs;
        item.channel_video_count = input.video_count;
        item.channel_title.clone_from(&input.channel_title);
        item.channel_handle.clone_from(&input.channel_handle);
        item.channel_url.clone_from(&input.channel_url);
        item.median_views = median_views;
        item.recent_longform_count = sibling_summaries.len();
        item.outlier_multiplier = round2(item.views as f64 / safe_median);
        let item_vph = if item.views == 0 {
            0.0
        } else {
            item.views as f64
                / item
                    .effective_age_hours()
                    .max(crate::scoring::MIN_VELOCITY_AGE_HOURS)
        };
        item.velocity_multiplier = crate::scoring::compute_velocity_multiplier(
            &item.video_id,
            item_vph,
            &sibling_summaries,
            MIN_LONGFORM_DURATION_SEC,
            now_utc,
            item.outlier_multiplier,
        );
        item.views_to_subs = round2(item.views as f64 / safe_subs);
        item.is_consistent_winner = is_streak;
        item.effective_outlier_score =
            round2(item.outlier_multiplier.max(item.views_to_subs * 1.15));
        item.teardown_priority_score =
            if item.content_style == crate::models::ContentStyle::Teardown {
                round2(item.effective_outlier_score * 1.15)
            } else {
                item.effective_outlier_score
            };
        item.recent_uploads.clone_from(&sibling_summaries);
    }

    let matured_refs: Vec<&VideoOutlier> = matured_indices
        .iter()
        .map(|&i| &organic_longform[i])
        .collect();

    let (gap_by_id, median_cadence_days) = compute_upload_gaps(&matured_refs);
    let sample_size = matured_refs.len();
    let breakout_rate_2x_pct = if sample_size == 0 || median_views == 0 {
        0.0
    } else {
        let threshold = median_views.saturating_mul(2);
        let hits = matured_refs.iter().filter(|v| v.views >= threshold).count();
        round1(hits as f64 * 100.0 / sample_size as f64)
    };
    let avg_duration_sec = if sample_size == 0 {
        0
    } else {
        let sum: u64 = matured_refs.iter().map(|v| u64::from(v.duration_sec)).sum();
        u32::try_from(sum / sample_size as u64).unwrap_or(0)
    };
    let overall_title_style = compute_title_style_rates(&matured_refs);

    let (top_20, bottom_20) = if sample_size >= MIN_CONTRAST_SAMPLE_COUNT {
        let mut by_views = matured_refs.clone();
        by_views.sort_by(|a, b| {
            b.views
                .cmp(&a.views)
                .then_with(|| a.video_id.cmp(&b.video_id))
        });
        let k = (sample_size / 5).max(2);
        let top = build_cohort_metrics(&by_views[..k], &gap_by_id);
        let bottom = build_cohort_metrics(&by_views[sample_size - k..], &gap_by_id);
        (Some(top), Some(bottom))
    } else {
        (None, None)
    };

    let series_clusters = detect_series_clusters(&matured_refs, median_views);
    let inflection = detect_breakout_inflection(
        input.subs,
        input.video_count,
        input.channel_published_at.as_deref(),
        &matured_refs,
        now_utc,
    );
    let inflection_video_id = inflection.as_ref().map(|inf| inf.video_id.clone());

    let now_unix = now_utc.timestamp();
    ChannelDnaProfile {
        channel_id: input.channel_id,
        channel_handle: input.channel_handle,
        channel_title: input.channel_title,
        channel_url: input.channel_url,
        channel_published_at: input.channel_published_at,
        is_self_channel: input.is_self_channel,
        subs: input.subs,
        video_count: input.video_count,
        sample_count: sample_size,
        median_views,
        contrast: ChannelCohortContrast {
            sample_size,
            breakout_rate_2x_pct,
            median_cadence_days,
            avg_duration_sec,
            overall_title_style,
            top_20,
            bottom_20,
            cleaning,
        },
        series_clusters,
        inflection_video_id,
        inflection,
        recent_uploads: organic_longform,
        last_synced_unix: now_unix,
        updated_at_unix: now_unix,
    }
}

/// Computes side-by-side creator deltas comparing `target` against the user's bound `self_profile`.
pub fn compare_against_self_channel(
    target: &ChannelDnaProfile,
    self_profile: &ChannelDnaProfile,
) -> ChannelSelfComparison {
    let subs_ratio = if self_profile.subs == 0 {
        0.0
    } else {
        round2(target.subs as f64 / self_profile.subs as f64)
    };
    let median_views_ratio = if self_profile.median_views == 0 {
        0.0
    } else {
        round2(target.median_views as f64 / self_profile.median_views as f64)
    };
    let duration_delta_sec = i64::from(target.contrast.avg_duration_sec)
        - i64::from(self_profile.contrast.avg_duration_sec);
    let cadence_delta_days =
        round1(target.contrast.median_cadence_days - self_profile.contrast.median_cadence_days);
    let breakout_rate_delta_pct =
        round1(target.contrast.breakout_rate_2x_pct - self_profile.contrast.breakout_rate_2x_pct);

    ChannelSelfComparison {
        self_channel_id: self_profile.channel_id.clone(),
        self_channel_title: self_profile.channel_title.clone(),
        self_channel_handle: self_profile.channel_handle.clone(),
        self_subs: self_profile.subs,
        self_median_views: self_profile.median_views,
        self_avg_duration_sec: self_profile.contrast.avg_duration_sec,
        self_cadence_days: self_profile.contrast.median_cadence_days,
        self_breakout_rate_2x_pct: self_profile.contrast.breakout_rate_2x_pct,
        subs_ratio,
        median_views_ratio,
        duration_delta_sec,
        cadence_delta_days,
        breakout_rate_delta_pct,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ContentStyle, SourceMode};
    use chrono::TimeZone as _;

    fn make_upload(
        video_id: &str,
        title: &str,
        views: u64,
        likes: u64,
        duration_sec: u32,
        published_at: &str,
        age_days: f64,
    ) -> VideoOutlier {
        VideoOutlier {
            video_id: video_id.to_owned(),
            url: format!("https://www.youtube.com/watch?v={video_id}"),
            title: title.to_owned(),
            description: String::new(),
            channel_id: "UC_TEST_CREATOR_0000001".to_owned(),
            channel_title: "Signal Forge".to_owned(),
            channel_handle: "@signalforge".to_owned(),
            channel_url: "https://www.youtube.com/@signalforge".to_owned(),
            published_at: published_at.to_owned(),
            age_days,
            age_hours: age_days * 24.0,
            duration_sec,
            duration_fmt: crate::scoring::format_duration(duration_sec),
            views,
            likes,
            comments: 120,
            views_per_day: (views as f64 / age_days.max(1.0)).round() as u64,
            views_per_hour: (views as f64 / (age_days.max(1.0) * 24.0)).round() as u64,
            thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
            local_thumb_path: None,
            pack_id: "channel:UC_TEST_CREATOR_0000001".to_owned(),
            lane_label: "Creator Lab".to_owned(),
            matched_query: "channel:@signalforge".to_owned(),
            source_mode: SourceMode::Mined,
            content_style: ContentStyle::Teardown,
            subs: 14_000,
            channel_video_count: 18,
            median_views: 0,
            recent_longform_count: 0,
            outlier_multiplier: 1.0,
            velocity_multiplier: 1.0,
            views_to_subs: 1.0,
            is_consistent_winner: false,
            effective_outlier_score: 1.0,
            teardown_priority_score: 1.0,
            recent_uploads: Vec::new(),
            is_bookmarked: false,
        }
    }

    #[test]
    fn channel_dna_cleans_shorts_cold_start_paid_ads_and_computes_contrast_series_and_inflection() {
        let now = Utc
            .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
            .single()
            .unwrap_or_else(Utc::now);

        let raw_uploads = vec![
            // Dropped: Short (<180s)
            make_upload(
                "short_1",
                "Quick tip #shorts",
                250_000,
                12_000,
                48,
                "2026-12-18",
                2.0,
            ),
            // Retained in wall, excluded from matured DNA: Cold-start (<7d)
            make_upload(
                "fresh_1",
                "How This $40K App Works (Fresh)",
                32_000,
                1_800,
                780,
                "2026-12-17",
                3.0,
            ),
            // Dropped: Paid-ad fake spike (<0.15% like/view)
            make_upload(
                "paid_1",
                "Sponsored Boosted Launch",
                300_000,
                100,
                600,
                "2026-11-28",
                22.0,
            ),
            // 10 matured organic long-form uploads (newest -> oldest) showing an inflection lift
            make_upload(
                "v10",
                "How This Simple App Makes $90K/Mo? (Breakdown)",
                54_000,
                2_800,
                1_020,
                "2026-12-08",
                12.0,
            ),
            make_upload(
                "v09",
                "How This Tiny SaaS Makes $45K/Mo (No Ads)",
                46_000,
                2_300,
                980,
                "2026-11-28",
                22.0,
            ),
            make_upload(
                "v08",
                "Stop Building AI Wrappers: 3 Mistakes (2026)",
                180_000,
                9_500,
                1_080,
                "2026-11-18",
                32.0,
            ),
            make_upload(
                "v07",
                "Why 90% of Indie Apps Never Hit $10K?",
                52_000,
                2_100,
                940,
                "2026-11-08",
                42.0,
            ),
            make_upload(
                "v06",
                "How This Solo Dev Rebuilt Notion ($120K)",
                48_000,
                2_200,
                960,
                "2026-10-29",
                52.0,
            ),
            make_upload(
                "v05",
                "Stop Wasting Time on Landing Pages (Real Math)",
                140_000,
                7_200,
                1_120,
                "2026-10-19",
                62.0,
            ),
            make_upload(
                "v04",
                "Case Study: B2B Tool Growth",
                14_000,
                620,
                540,
                "2026-10-09",
                72.0,
            ),
            make_upload(
                "v03",
                "Case Study: Local SaaS Pricing",
                12_000,
                540,
                520,
                "2026-09-29",
                82.0,
            ),
            make_upload(
                "v02",
                "My Desk Setup Tour",
                6_500,
                290,
                420,
                "2026-09-19",
                92.0,
            ),
            make_upload(
                "v01",
                "First Channel Intro Update",
                5_500,
                240,
                410,
                "2026-09-09",
                102.0,
            ),
        ];

        let profile = analyze_channel_dna(
            ChannelDnaInput {
                channel_id: "UC_TEST_CREATOR_0000001".to_owned(),
                channel_handle: "@signalforge".to_owned(),
                channel_title: "Signal Forge".to_owned(),
                channel_url: "https://www.youtube.com/@signalforge".to_owned(),
                channel_published_at: Some("2026-05-01".to_owned()),
                subs: 14_000,
                video_count: 18,
                is_self_channel: false,
                raw_uploads,
            },
            now,
        );

        // Cleaning report verified
        assert_eq!(profile.contrast.cleaning.total_fetched, 13);
        assert_eq!(profile.contrast.cleaning.dropped_shorts, 1);
        assert_eq!(profile.contrast.cleaning.dropped_cold_start, 1);
        assert_eq!(profile.contrast.cleaning.dropped_paid_ad, 1);
        assert_eq!(profile.contrast.cleaning.organic_longform_count, 11);
        assert_eq!(profile.contrast.cleaning.matured_sample_count, 10);
        assert_eq!(profile.sample_count, 10);
        // Fresh <7d upload stays available in recent_uploads for Packaging Wall & Watchlist
        assert_eq!(profile.recent_uploads.len(), 11);
        assert!(
            profile
                .recent_uploads
                .iter()
                .any(|v| v.video_id == "fresh_1")
        );
        assert!(
            !profile
                .recent_uploads
                .iter()
                .any(|v| v.video_id == "paid_1")
        );
        assert!(
            !profile
                .recent_uploads
                .iter()
                .any(|v| v.video_id == "short_1")
        );

        // Top 20% (v08=180K, v05=140K) vs Bottom 20% (v02=6.5K, v01=5.5K)
        let top = profile
            .contrast
            .top_20
            .as_ref()
            .unwrap_or_else(|| panic!("expected top_20 contrast with 10 samples"));
        let bot = profile
            .contrast
            .bottom_20
            .as_ref()
            .unwrap_or_else(|| panic!("expected bottom_20 contrast with 10 samples"));
        assert_eq!(top.video_count, 2);
        assert_eq!(bot.video_count, 2);
        assert!(top.avg_duration_sec > bot.avg_duration_sec);
        assert!(top.title_style.has_negative_warning_pct >= 99.0);
        assert!(bot.title_style.has_negative_warning_pct < 1.0);
        assert!(top.title_style.has_brackets_pct >= 99.0);
        assert!((profile.contrast.median_cadence_days - 10.0).abs() < 0.2);

        // Repeatable series clusters found ("How This ..." and "Case Study: ...")
        assert!(profile.series_clusters.len() >= 2);
        assert!(profile.series_clusters.iter().any(|c| {
            c.pattern_label.to_ascii_lowercase().contains("how this") && c.video_count == 3
        }));
        assert!(profile.series_clusters.iter().any(|c| {
            c.pattern_label.to_ascii_lowercase().contains("case study") && c.video_count == 2
        }));

        // Contemporary breakout inflection detected at v05 (140K vs prior median ~9K -> >15x, post median ~52K)
        let inf = profile
            .inflection
            .as_ref()
            .unwrap_or_else(|| panic!("expected contemporary breakout inflection"));
        assert_eq!(inf.video_id, "v05");
        assert_eq!(profile.inflection_video_id.as_deref(), Some("v05"));
        assert!(inf.spike_vs_prior >= 5.0);
        assert!(inf.baseline_lift_ratio >= 1.25);

        // Self-channel comparison sanity
        let mut self_prof = profile.clone();
        self_prof.is_self_channel = true;
        self_prof.subs = 7_000;
        self_prof.median_views = 10_000;
        self_prof.contrast.avg_duration_sec = 600;
        let cmp = compare_against_self_channel(&profile, &self_prof);
        assert!((cmp.subs_ratio - 2.0).abs() < 0.01);
        assert!(cmp.duration_delta_sec > 0);
    }

    #[test]
    fn small_sample_omits_top_bottom_contrast_honestly() {
        let now = Utc
            .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
            .single()
            .unwrap_or_else(Utc::now);
        let uploads = vec![
            make_upload("a", "Video A", 10_000, 500, 500, "2026-11-20", 30.0),
            make_upload("b", "Video B", 8_000, 400, 520, "2026-11-10", 40.0),
            make_upload("c", "Video C", 9_000, 450, 510, "2026-11-01", 49.0),
        ];
        let profile = analyze_channel_dna(
            ChannelDnaInput {
                channel_id: "UC_SMALL".to_owned(),
                channel_handle: "@small".to_owned(),
                channel_title: "Small".to_owned(),
                channel_url: "https://www.youtube.com/@small".to_owned(),
                channel_published_at: Some("2026-06-01".to_owned()),
                subs: 2_000,
                video_count: 3,
                is_self_channel: false,
                raw_uploads: uploads,
            },
            now,
        );
        assert_eq!(profile.sample_count, 3);
        assert!(profile.contrast.top_20.is_none());
        assert!(profile.contrast.bottom_20.is_none());
        assert!(profile.inflection.is_none());
    }
}
