//! Creator Lab deep channel DNA analytics (Stage 2 / Step 2.1):
//! - Strict long-form upload sample cleaning (`<180s` Shorts, `<7d` cold-start, `<0.15%` paid-ad)
//! - `Top 20%` vs `Bottom 20%` controlled contrast matrix (`>= 10` matured uploads)
//! - Repeatable series / title formula clustering (EN & CJK)
//! - Contemporary breakout inflection detection for emerging channels (`<= 50K` subs, `<= 12mo`)
//! - `My Channel` side-by-side creator benchmarking

mod series;
#[cfg(test)]
mod tests;

use self::series::detect_breakout_inflection_with_window;
pub use self::series::{detect_breakout_inflection, detect_series_clusters};

use crate::{
    briefing::TitlePackagingSignals,
    models::{ChannelRecentUpload, VideoOutlier},
    scoring::{compute_median_u64, round2, tokenize_words},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

/// Single source-of-truth structural packaging signal analyzer shared by Creator Lab,
/// Topic Comparison Brief, and `StoryBlueprint` (normalizing Unicode curly apostrophes `U+2019`).
pub fn analyze_title_packaging_signals(title: &str) -> TitlePackagingSignals {
    let has_number = title.chars().any(|ch| ch.is_ascii_digit());
    let has_question = title.contains('?') || title.contains('？');
    let has_brackets = (title.contains('(') && title.contains(')'))
        || (title.contains('[') && title.contains(']'))
        || (title.contains('（') && title.contains('）'))
        || (title.contains('【') && title.contains('】'));

    let has_neg_zh = NEGATIVE_WARNING_ZH.iter().any(|kw| title.contains(kw));
    let has_neg_en = !has_neg_zh && {
        let words = tokenize_words(title);
        words
            .iter()
            .any(|w| NEGATIVE_WARNING_EN.contains(&w.as_str()))
    };

    TitlePackagingSignals {
        char_count: title.chars().count(),
        has_number,
        has_question,
        has_negative_warning: has_neg_zh || has_neg_en,
        has_brackets,
    }
}

fn compute_title_style_rates(videos: &[&VideoOutlier]) -> TitleStyleRates {
    if videos.is_empty() {
        return TitleStyleRates::default();
    }
    let n = videos.len() as f64;
    let mut total_chars = 0usize;
    let mut num_cnt = 0usize;
    let mut q_cnt = 0usize;
    let mut neg_cnt = 0usize;
    let mut br_cnt = 0usize;

    for v in videos {
        let sig = analyze_title_packaging_signals(&v.title);
        total_chars += sig.char_count;
        if sig.has_number {
            num_cnt += 1;
        }
        if sig.has_question {
            q_cnt += 1;
        }
        if sig.has_negative_warning {
            neg_cnt += 1;
        }
        if sig.has_brackets {
            br_cnt += 1;
        }
    }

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

pub(super) fn parse_ymd_date(raw: &str) -> Option<NaiveDate> {
    let prefix = raw.trim().get(..10)?;
    NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()
}

fn compute_upload_gaps(videos: &[&VideoOutlier]) -> (HashMap<String, f64>, f64) {
    let mut dated: Vec<(NaiveDate, usize, &str)> = videos
        .iter()
        .enumerate()
        .filter_map(|(idx, v)| {
            parse_ymd_date(&v.published_at).map(|d| (d, idx, v.video_id.as_str()))
        })
        .collect();
    if dated.len() < 2 {
        return (HashMap::new(), 0.0);
    }
    dated.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(b.2))
    });

    let mut gap_by_id = HashMap::with_capacity(dated.len());
    let mut all_gaps: Vec<f64> = Vec::with_capacity(dated.len().saturating_sub(1));
    for pair in dated.windows(2) {
        let diff_days = (pair[1].0 - pair[0].0).num_days().max(0) as f64;
        gap_by_id.insert(pair[1].2.to_owned(), diff_days);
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

/// Runs the complete Creator Lab DNA analysis pipeline over a channel's up-to-50 recent uploads.
pub fn analyze_channel_dna(input: ChannelDnaInput, now_utc: DateTime<Utc>) -> ChannelDnaProfile {
    let observed_raw_count = input.raw_uploads.len();
    let mut cleaning = ChannelCleaningReport {
        total_fetched: observed_raw_count,
        ..ChannelCleaningReport::default()
    };

    let mut organic_longform: Vec<VideoOutlier> = Vec::with_capacity(observed_raw_count);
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

    // Synthesize RFC 3339 timestamps from `now_utc - age_hours` when `published_at` was truncated
    // to `"YYYY-MM-DD"`, preserving sub-day hour accuracy in sibling velocity baselines.
    let sibling_summaries: Vec<ChannelRecentUpload> = organic_longform
        .iter()
        .take(15)
        .map(|v| {
            let precise_pub = if v.published_at.trim().len() <= 10 && v.effective_age_hours() > 0.0
            {
                let clamped_h = v
                    .effective_age_hours()
                    .clamp(0.0, crate::scoring::MAX_SAFE_AGE_HOURS);
                let secs = (clamped_h * 3_600.0).round() as i64;
                chrono::TimeDelta::try_seconds(secs.max(0))
                    .and_then(|d| now_utc.checked_sub_signed(d))
                    .map_or_else(|| v.published_at.clone(), |dt| dt.to_rfc3339())
            } else {
                v.published_at.clone()
            };
            ChannelRecentUpload {
                video_id: v.video_id.clone(),
                title: v.title.clone(),
                views: v.views,
                duration_sec: v.duration_sec,
                published_at: precise_pub,
            }
        })
        .collect();

    let safe_median = median_views.max(100) as f64;
    let safe_subs = input.subs.max(1) as f64;
    let is_streak = (median_views as f64 / safe_subs) >= 2.0 && organic_longform.len() >= 3;
    let sibling_vphs = crate::scoring::precompute_sibling_vphs(
        &sibling_summaries,
        MIN_LONGFORM_DURATION_SEC,
        now_utc,
    );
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
        item.velocity_multiplier = crate::scoring::compute_velocity_multiplier_from_vphs(
            &item.video_id,
            item_vph,
            &sibling_vphs,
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
    let inflection = detect_breakout_inflection_with_window(
        input.subs,
        input.video_count,
        observed_raw_count,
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
