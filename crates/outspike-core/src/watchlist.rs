//! Built-in curated Watchlist vertical channel seed catalog (5 groups / 80 verified channels)
//! and pure-function 0-quota Watchlist channel SNR health diagnostics (Stage 5 / Step 5.2).
//!
//! Strictly zero GPUI, zero Tokio, zero external file-path dependency at runtime (`include_str!`),
//! zero Unicode emoji, and zero black-box `0..100` heuristic scores.

use crate::{
    CoreError, CoreResult,
    creator_lab::{ChannelDnaProfile, MIN_LONGFORM_DURATION_SEC},
    i18n::Locale,
    models::{VideoOutlier, WatchedChannel},
    niche_presets::contains_forbidden_emoji,
    scoring::round2,
    youtube_api::clean_channel_handle,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Compile-time embedded JSON manifest of 80 verified high-SNR vertical YouTube channels across 5 groups.
pub const BUILTIN_CURATED_WATCHLIST_JSON: &str =
    include_str!("../../../docs/curated_watchlist_channels.json");

/// Expected number of thematic groups in [`BUILTIN_CURATED_WATCHLIST_JSON`].
pub const EXPECTED_CURATED_SEED_GROUP_COUNT: usize = 5;

/// Expected total number of verified channels in [`BUILTIN_CURATED_WATCHLIST_JSON`].
pub const EXPECTED_CURATED_SEED_CHANNEL_COUNT: usize = 80;

/// Days without a cached upload after which a tracked Watchlist channel emits [`ChannelHealthSignal::Dormant`].
pub const DORMANT_UPLOAD_THRESHOLD_DAYS: u32 = 90;

/// Minimum sampled uploads required before evaluating [`ChannelHealthSignal::ShortsHeavy`].
pub const SHORTS_HEAVY_MIN_SAMPLE: usize = 3;

/// Minimum `< 180s` / `#shorts` upload ratio (`>= 60%`) triggering [`ChannelHealthSignal::ShortsHeavy`].
pub const SHORTS_HEAVY_RATIO_THRESHOLD: f64 = 0.60;

/// Minimum view floor required before evaluating public like-to-view engagement on a cached upload.
pub const LOW_ORGANIC_MIN_VIEWS: u64 = 10_000;

/// View floor for the strict `< 0.15%` paid-ad fake spike check (`1:1` with `scoring::check_on_topic_and_organic`).
pub const LOW_ORGANIC_HARD_PAID_AD_MIN_VIEWS: u64 = 15_000;

/// Strict paid-ad fake spike like-to-view ratio (`< 0.15%`).
pub const LOW_ORGANIC_HARD_PAID_AD_LIKE_RATIO: f64 = 0.0015;

/// Thin organic like-to-view warning threshold (`< 0.50%` across `>= 2` measured uploads with public likes).
pub const LOW_ORGANIC_WARN_LIKE_RATIO: f64 = 0.0050;

/// Minimum measured uploads required before borderline (`0.15%..0.50%`) thin-engagement warnings fire.
pub const LOW_ORGANIC_MIN_MEASURED_FOR_WARN: usize = 2;

/// Single verified high-SNR channel in Outspike's built-in curated Watchlist seed catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuratedSeedChannel {
    pub handle: String,
    pub title: String,
    pub url: String,
    pub group_name: String,
}

/// One thematic vertical group in Outspike's built-in curated Watchlist seed catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuratedSeedGroup {
    pub id: &'static str,
    pub group_name: String,
    pub subtitle_en: &'static str,
    pub subtitle_zh: &'static str,
    /// Bundled Lucide icon identifier (`try_parse_pack_icon` / `OutspikeIcons`).
    pub icon: &'static str,
    pub channels: Vec<CuratedSeedChannel>,
}

impl CuratedSeedGroup {
    pub const fn subtitle(&self, locale: Locale) -> &'static str {
        match locale {
            Locale::En => self.subtitle_en,
            Locale::ZhCn => self.subtitle_zh,
        }
    }
}

struct SeedGroupDescriptor {
    id: &'static str,
    group_name: &'static str,
    icon: &'static str,
    subtitle_en: &'static str,
    subtitle_zh: &'static str,
}

const CANONICAL_SEED_GROUP_DESCRIPTORS: [SeedGroupDescriptor; EXPECTED_CURATED_SEED_GROUP_COUNT] = [
    SeedGroupDescriptor {
        id: "ai_agents",
        group_name: "AI & Agents",
        icon: "Cpu",
        subtitle_en: "Frontier AI, coding agents & MCP workflows",
        subtitle_zh: "AI 前沿、智能体与编程工作流",
    },
    SeedGroupDescriptor {
        id: "cs_systems",
        group_name: "CS & Systems",
        icon: "Terminal",
        subtitle_en: "Systems engineering, architecture & low-level CS",
        subtitle_zh: "计算机底层系统与软件架构",
    },
    SeedGroupDescriptor {
        id: "indie_app_saas",
        group_name: "Indie App & SaaS",
        icon: "Rocket",
        subtitle_en: "Solo apps, Micro-SaaS & real MRR breakdowns",
        subtitle_zh: "独立 App、出海工具与 Micro-SaaS",
    },
    SeedGroupDescriptor {
        id: "startups_founders",
        group_name: "Startups & Founders",
        icon: "ChartColumn",
        subtitle_en: "Startup playbooks, solo founders & growth",
        subtitle_zh: "创业实战、一人公司与产品增长",
    },
    SeedGroupDescriptor {
        id: "business_tech_forensics",
        group_name: "Business & Tech Forensics",
        icon: "Briefcase",
        subtitle_en: "Business model teardowns & tech documentaries",
        subtitle_zh: "商业模式法医拆解与科技纪录片",
    },
];

#[derive(Deserialize)]
struct RawCuratedManifest {
    groups: HashMap<String, Vec<RawCuratedChannel>>,
}

#[derive(Deserialize)]
struct RawCuratedChannel {
    handle: String,
    title: String,
    url: String,
}

/// Parses and validates a curated Watchlist seed JSON payload against Zero-Emoji and `@handle` invariants.
pub fn parse_curated_seed_catalog_json(raw_json: &str) -> CoreResult<Vec<CuratedSeedGroup>> {
    let parsed: RawCuratedManifest = serde_json::from_str(raw_json)?;
    let mut groups = Vec::with_capacity(parsed.groups.len());

    for desc in &CANONICAL_SEED_GROUP_DESCRIPTORS {
        let Some(raw_channels) = parsed.groups.get(desc.group_name) else {
            return Err(CoreError::InvalidInput(format!(
                "missing canonical curated seed group `{}`",
                desc.group_name
            )));
        };
        if contains_forbidden_emoji(desc.group_name)
            || contains_forbidden_emoji(desc.subtitle_en)
            || contains_forbidden_emoji(desc.subtitle_zh)
        {
            return Err(CoreError::InvalidInput(format!(
                "curated seed group `{}` violates Zero-Emoji policy",
                desc.group_name
            )));
        }

        let mut seen_handles = HashSet::with_capacity(raw_channels.len());
        let mut channels = Vec::with_capacity(raw_channels.len());
        for item in raw_channels {
            let Some(clean_handle) = clean_channel_handle(&item.handle) else {
                return Err(CoreError::InvalidInput(format!(
                    "invalid YouTube @handle `{}` in curated group `{}`",
                    item.handle, desc.group_name
                )));
            };
            let title = item.title.trim();
            let url = item.url.trim();
            if title.is_empty() || url.is_empty() {
                return Err(CoreError::InvalidInput(format!(
                    "empty title or url for `{clean_handle}` in `{}`",
                    desc.group_name
                )));
            }
            if contains_forbidden_emoji(&clean_handle)
                || contains_forbidden_emoji(title)
                || contains_forbidden_emoji(url)
            {
                return Err(CoreError::InvalidInput(format!(
                    "curated seed channel `{clean_handle}` violates Zero-Emoji policy"
                )));
            }
            if seen_handles.insert(clean_handle.to_ascii_lowercase()) {
                channels.push(CuratedSeedChannel {
                    handle: clean_handle,
                    title: title.to_owned(),
                    url: url.to_owned(),
                    group_name: desc.group_name.to_owned(),
                });
            }
        }

        groups.push(CuratedSeedGroup {
            id: desc.id,
            group_name: desc.group_name.to_owned(),
            subtitle_en: desc.subtitle_en,
            subtitle_zh: desc.subtitle_zh,
            icon: desc.icon,
            channels,
        });
    }

    Ok(groups)
}

static BUILTIN_SEED_CATALOG: OnceLock<Vec<CuratedSeedGroup>> = OnceLock::new();

/// Returns the read-only compile-time embedded catalog of 5 vertical seed groups (80 channels total).
pub fn builtin_curated_seed_groups() -> &'static [CuratedSeedGroup] {
    BUILTIN_SEED_CATALOG
        .get_or_init(|| {
            parse_curated_seed_catalog_json(BUILTIN_CURATED_WATCHLIST_JSON)
                .unwrap_or_else(|_| Vec::new())
        })
        .as_slice()
}

/// Returns the total channel count across all built-in curated seed groups (`80`).
pub fn total_curated_seed_channel_count() -> usize {
    builtin_curated_seed_groups()
        .iter()
        .map(|g| g.channels.len())
        .sum()
}

/// Returns the canonical list of 5 curated Watchlist group names in display order.
pub fn curated_seed_group_names() -> Vec<&'static str> {
    CANONICAL_SEED_GROUP_DESCRIPTORS
        .iter()
        .map(|d| d.group_name)
        .collect()
}

/// Looks up a single built-in curated seed group by `id` (e.g. `"ai_agents"`) or case-insensitive
/// `group_name` (e.g. `"AI & Agents"`).
pub fn find_curated_seed_group(id_or_name: &str) -> Option<&'static CuratedSeedGroup> {
    let needle = id_or_name.trim();
    if needle.is_empty() {
        return None;
    }
    builtin_curated_seed_groups()
        .iter()
        .find(|g| g.id.eq_ignore_ascii_case(needle) || g.group_name.eq_ignore_ascii_case(needle))
}

/// Filters and merges channels across the requested curated seed groups (`id` or `group_name`),
/// preserving canonical group order and deduplicating case-insensitively by `@handle`.
pub fn select_curated_seed_channels<S: AsRef<str>>(
    selected_groups: &[S],
) -> Vec<CuratedSeedChannel> {
    if selected_groups.is_empty() {
        return Vec::new();
    }
    let wanted: Vec<&str> = selected_groups
        .iter()
        .map(|s| s.as_ref().trim())
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut seen_handles = HashSet::new();
    for group in builtin_curated_seed_groups() {
        let is_selected = wanted
            .iter()
            .any(|w| group.id.eq_ignore_ascii_case(w) || group.group_name.eq_ignore_ascii_case(w));
        if !is_selected {
            continue;
        }
        for ch in &group.channels {
            if seen_handles.insert(ch.handle.to_ascii_lowercase()) {
                out.push(ch.clone());
            }
        }
    }
    out
}

// ── Pure-Function 0-Quota Watchlist Channel SNR Health Diagnostics ──

/// Objective, evidence-backed SNR health warning tag for a tracked Watchlist channel (0 API quota).
///
/// Follows Outspike's Evidence-Over-Heuristics rule: emits transparent counts and thresholds only,
/// never a black-box `0..100` composite score.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChannelHealthSignal {
    /// Latest known upload is older than [`DORMANT_UPLOAD_THRESHOLD_DAYS`] (`> 90` days).
    Dormant { days_since_last_upload: u32 },
    /// High share (`>= 60%`, min 3 sampled uploads) of `< 180s` / `#shorts` uploads.
    ShortsHeavy {
        shorts_count: usize,
        total_sampled: usize,
    },
    /// Suspected paid-ad or ultra-thin organic engagement (`< 0.15%` paid-ad spike or `< 0.50%`
    /// like/view across `>= 2` measured uploads with public like counts).
    LowOrganicEngagement {
        flagged_count: usize,
        measured_count: usize,
        median_like_rate_pct: f64,
    },
}

impl ChannelHealthSignal {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Dormant { .. } => "dormant",
            Self::ShortsHeavy { .. } => "shorts_heavy",
            Self::LowOrganicEngagement { .. } => "low_organic",
        }
    }

    /// Compact pill label rendered on Watchlist creator chips (strictly Zero-Emoji).
    pub fn badge_label(&self, locale: Locale) -> String {
        match self {
            Self::Dormant {
                days_since_last_upload,
            } => match locale {
                Locale::En => format!("Dormant {days_since_last_upload}d"),
                Locale::ZhCn => format!("停更 {days_since_last_upload}天"),
            },
            Self::ShortsHeavy {
                shorts_count,
                total_sampled,
            } => {
                let denom = (*total_sampled).max(1) as f64;
                let pct = ((*shorts_count as f64 * 100.0) / denom).round() as u32;
                format!("Shorts {pct}%")
            }
            Self::LowOrganicEngagement { .. } => {
                locale.pick("Low Organic", "低有机互动").to_owned()
            }
        }
    }

    /// Full factual explanation rendered inside hover tooltips.
    pub fn tooltip_detail(&self, locale: Locale) -> String {
        match self {
            Self::Dormant {
                days_since_last_upload,
            } => match locale {
                Locale::En => format!(
                    "Inactive ~{days_since_last_upload}d (>90d since latest locally cached upload)"
                ),
                Locale::ZhCn => format!(
                    "长期停更：距本地缓存最新一期视频约 {days_since_last_upload} 天（>90 天未更）"
                ),
            },
            Self::ShortsHeavy {
                shorts_count,
                total_sampled,
            } => match locale {
                Locale::En => format!(
                    "High Shorts ratio: {shorts_count}/{total_sampled} sampled uploads are <3m Shorts (dilutes long-form baseline)"
                ),
                Locale::ZhCn => format!(
                    "高占比 Shorts：本地抽样 {shorts_count}/{total_sampled} 条为 <3分钟短视频（易稀释长片基线）"
                ),
            },
            Self::LowOrganicEngagement {
                flagged_count,
                measured_count,
                median_like_rate_pct,
            } => match locale {
                Locale::En => format!(
                    "Low organic engagement / ad-spike risk: {flagged_count}/{measured_count} measured uploads show thin like/view ratio (median {median_like_rate_pct:.2}%)"
                ),
                Locale::ZhCn => format!(
                    "疑似低有机互动或投流高发：{flagged_count}/{measured_count} 条公开点赞样本赞播比偏低（中位 {median_like_rate_pct:.2}%）"
                ),
            },
        }
    }
}

/// Pure 0-quota health diagnostic report for a single tracked Watchlist channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelHealthReport {
    pub sampled_upload_count: usize,
    pub days_since_last_upload: Option<u32>,
    pub signals: Vec<ChannelHealthSignal>,
}

impl ChannelHealthReport {
    pub fn has_warnings(&self) -> bool {
        !self.signals.is_empty()
    }

    pub fn is_verified_clean(&self) -> bool {
        self.sampled_upload_count > 0 && self.signals.is_empty()
    }

    pub fn combined_tooltip(&self, locale: Locale) -> Option<String> {
        if self.signals.is_empty() {
            return None;
        }
        let parts: Vec<String> = self
            .signals
            .iter()
            .map(|sig| sig.tooltip_detail(locale))
            .collect();
        Some(parts.join(" · "))
    }
}

#[derive(Clone, Debug)]
struct SampledUploadSummary {
    duration_sec: u32,
    is_short_tagged: bool,
    age_days: Option<f64>,
    views: u64,
    likes: Option<u64>,
}

fn parse_age_days_at(published_at: &str, now_utc: DateTime<Utc>) -> Option<f64> {
    let trimmed = published_at.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        let secs = (now_utc - dt.with_timezone(&Utc)).num_seconds().max(0);
        return Some(secs as f64 / 86_400.0);
    }
    let ymd = trimmed.get(..10)?;
    let date = NaiveDate::parse_from_str(ymd, "%Y-%m-%d").ok()?;
    let dt = date.and_hms_opt(0, 0, 0)?.and_utc();
    let secs = (now_utc - dt).num_seconds().max(0);
    Some(secs as f64 / 86_400.0)
}

fn fold_video_outlier_into_sample(
    samples: &mut HashMap<String, SampledUploadSummary>,
    video: &VideoOutlier,
    now_utc: DateTime<Utc>,
) {
    let vid = video.video_id.trim();
    if vid.is_empty() {
        return;
    }
    let age_days = parse_age_days_at(&video.published_at, now_utc).or_else(|| {
        let h = video.effective_age_hours();
        (h.is_finite() && h > 0.0).then_some(h / 24.0)
    });
    let is_short_tagged = video.title.to_ascii_lowercase().contains("#shorts");
    samples.insert(
        vid.to_owned(),
        SampledUploadSummary {
            duration_sec: video.duration_sec,
            is_short_tagged,
            age_days,
            views: video.views,
            likes: Some(video.likes),
        },
    );

    for summary in &video.recent_uploads {
        let svid = summary.video_id.trim();
        if svid.is_empty() || samples.contains_key(svid) {
            continue;
        }
        samples.insert(
            svid.to_owned(),
            SampledUploadSummary {
                duration_sec: summary.duration_sec,
                is_short_tagged: summary.title.to_ascii_lowercase().contains("#shorts"),
                age_days: parse_age_days_at(&summary.published_at, now_utc),
                views: summary.views,
                likes: None,
            },
        );
    }
}

fn compute_median_f64(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        Some(values[mid])
    } else {
        Some(f64::midpoint(values[mid - 1], values[mid]))
    }
}

/// Evaluates lightweight, 0-quota SNR health signals (`Dormant >90d`, `ShortsHeavy >=60%`,
/// `LowOrganicEngagement`) for a tracked Watchlist channel using only locally cached uploads
/// and optional Creator Lab DNA profiles.
///
/// Channels with zero locally cached uploads emit zero warning signals (never false-flagged as dormant).
pub fn diagnose_watchlist_channel_health(
    channel: &WatchedChannel,
    cached_videos: &[&VideoOutlier],
    dna_profile: Option<&ChannelDnaProfile>,
    now_utc: DateTime<Utc>,
) -> ChannelHealthReport {
    let mut samples: HashMap<String, SampledUploadSummary> = HashMap::new();

    for &video in cached_videos {
        if channel.matches_id_or_handle(&video.channel_id, &video.channel_handle) {
            fold_video_outlier_into_sample(&mut samples, video, now_utc);
        }
    }

    let matched_dna = dna_profile
        .filter(|prof| channel.matches_id_or_handle(&prof.channel_id, &prof.channel_handle));
    if let Some(prof) = matched_dna {
        for upload in &prof.recent_uploads {
            fold_video_outlier_into_sample(&mut samples, upload, now_utc);
        }
    }

    let dna_total_fetched = matched_dna.map_or(0, |p| p.contrast.cleaning.total_fetched);
    let sampled_upload_count = samples.len().max(dna_total_fetched);
    if sampled_upload_count == 0 {
        return ChannelHealthReport::default();
    }

    let min_age_days = samples
        .values()
        .filter_map(|s| s.age_days)
        .filter(|d| d.is_finite() && *d >= 0.0)
        .min_by(f64::total_cmp);
    let days_since_last_upload = min_age_days.map(|d| d.floor() as u32);

    let mut signals = Vec::new();

    // 1. Dormant upload check (> 90 days since most recent cached upload)
    if let Some(min_days) = min_age_days
        && min_days > f64::from(DORMANT_UPLOAD_THRESHOLD_DAYS)
    {
        signals.push(ChannelHealthSignal::Dormant {
            days_since_last_upload: min_days.floor() as u32,
        });
    }

    // 2. High Shorts ratio check (>= 60% across >= 3 sampled uploads)
    let map_duration_known = samples
        .values()
        .filter(|s| s.duration_sec > 0 || s.is_short_tagged)
        .count();
    let map_shorts_count = samples
        .values()
        .filter(|s| {
            s.is_short_tagged || (s.duration_sec > 0 && s.duration_sec < MIN_LONGFORM_DURATION_SEC)
        })
        .count();

    let (shorts_count, shorts_total) = if let Some(prof) = matched_dna
        && prof.contrast.cleaning.total_fetched > map_duration_known
    {
        (
            prof.contrast.cleaning.dropped_shorts,
            prof.contrast.cleaning.total_fetched,
        )
    } else {
        (map_shorts_count, map_duration_known)
    };

    if shorts_total >= SHORTS_HEAVY_MIN_SAMPLE
        && (shorts_count as f64 / shorts_total as f64) >= SHORTS_HEAVY_RATIO_THRESHOLD
    {
        signals.push(ChannelHealthSignal::ShortsHeavy {
            shorts_count,
            total_sampled: shorts_total,
        });
    }

    // 3. Suspected low organic engagement / paid-ad spike risk (strictly exempts hidden likes `likes == 0`)
    let mut like_ratios: Vec<f64> = Vec::new();
    let mut hard_paid_ad_cnt = 0usize;
    let mut thin_organic_cnt = 0usize;

    for sample in samples.values() {
        let Some(likes) = sample.likes else {
            continue;
        };
        if likes == 0 || sample.views < LOW_ORGANIC_MIN_VIEWS {
            continue;
        }
        let ratio = likes as f64 / sample.views as f64;
        like_ratios.push(ratio);
        if sample.views >= LOW_ORGANIC_HARD_PAID_AD_MIN_VIEWS
            && ratio < LOW_ORGANIC_HARD_PAID_AD_LIKE_RATIO
        {
            hard_paid_ad_cnt += 1;
        }
        if ratio < LOW_ORGANIC_WARN_LIKE_RATIO {
            thin_organic_cnt += 1;
        }
    }

    let dna_dropped_paid_ad = matched_dna.map_or(0, |p| p.contrast.cleaning.dropped_paid_ad);
    like_ratios.extend(std::iter::repeat_n(0.0010, dna_dropped_paid_ad));
    let total_hard_paid_ad = hard_paid_ad_cnt + dna_dropped_paid_ad;
    let measured_count = like_ratios.len();
    let flagged_count = thin_organic_cnt + dna_dropped_paid_ad;

    let trigger_low_organic = if measured_count == 0 {
        false
    } else if total_hard_paid_ad >= 2 || (total_hard_paid_ad >= 1 && measured_count == 1) {
        true
    } else {
        measured_count >= LOW_ORGANIC_MIN_MEASURED_FOR_WARN && flagged_count * 2 >= measured_count
    };

    if trigger_low_organic {
        let median_pct = round2(compute_median_f64(&mut like_ratios).unwrap_or(0.0) * 100.0);
        signals.push(ChannelHealthSignal::LowOrganicEngagement {
            flagged_count,
            measured_count,
            median_like_rate_pct: median_pct,
        });
    }

    ChannelHealthReport {
        sampled_upload_count,
        days_since_last_upload,
        signals,
    }
}
