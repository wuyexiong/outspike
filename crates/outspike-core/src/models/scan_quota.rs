use super::{
    FilterSpec, HIGH_SUBS_GUARDRAIL_THRESHOLD, NichePack, RadarMode, STAGE4_MAX_BASELINE_CHANNELS,
    SearchOrder, UNLIMITED_MAX_SUBS,
};
use crate::i18n::Locale;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Parameters controlling a 4-stage YouTube Data API v3 outlier hunt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScanParams {
    pub days: u32,
    pub mine_days: u32,
    pub max_subs: u64,
    pub min_views: u64,
    pub min_multiplier: f64,
    pub min_views_to_subs: f64,
    pub min_duration_sec: u32,
    pub per_query: u32,
    pub include_long: bool,
    pub lang: String,
    pub allow_non_en: bool,
    pub enforce_domain_anchor: bool,
    #[serde(default)]
    pub search_order: SearchOrder,
}

impl Default for ScanParams {
    fn default() -> Self {
        Self {
            days: 90,
            mine_days: 180,
            max_subs: 50_000,
            min_views: 15_000,
            min_multiplier: 3.5,
            min_views_to_subs: 3.0,
            min_duration_sec: 180,
            per_query: 50,
            include_long: false,
            lang: "en".to_owned(),
            allow_non_en: false,
            enforce_domain_anchor: true,
            search_order: SearchOrder::Relevance,
        }
    }
}

impl ScanParams {
    pub fn for_pack(pack: &NichePack) -> Self {
        let lang = pack.default_lang.trim().to_ascii_lowercase();
        let allow_non_en = lang != "en";
        Self {
            max_subs: pack.default_max_subs,
            lang: if lang.is_empty() {
                "en".to_owned()
            } else {
                lang
            },
            allow_non_en,
            enforce_domain_anchor: pack.is_builtin,
            ..Self::default()
        }
    }

    pub fn for_custom_query(lang: &str) -> Self {
        let normalized = lang.trim().to_ascii_lowercase();
        let allow_non_en = normalized != "en";
        Self {
            lang: if normalized.is_empty() {
                "en".to_owned()
            } else {
                normalized
            },
            allow_non_en,
            enforce_domain_anchor: false,
            ..Self::default()
        }
    }

    /// Builds YouTube Data API v3 scan parameters from the active Niche Pack, [`RadarMode`],
    /// and user's current [`FilterSpec`]:
    /// - Short windows (`24h / 5d / 7d / 14d / 30d`) propagate directly to `days` (`publishedAfter`).
    /// - `RadarMode::Outlier` preserves canonical `90d` search / `180d` mine defaults for wide windows
    ///   while honoring unlocked `max_subs` (`<= 100K` or `UNLIMITED_MAX_SUBS`) and relaxed multipliers.
    /// - `RadarMode::FreshBreakout` passes the selected short window, open subscriber cap, and
    ///   lower view/multiplier floors straight into the 4-stage funnel.
    pub fn for_pack_with_mode(
        pack: &NichePack,
        mode: RadarMode,
        filters: &FilterSpec,
        lang_override: &str,
    ) -> Self {
        let clean_lang = lang_override.trim().to_ascii_lowercase();
        let mut params = if pack.id.starts_with("custom:") {
            Self::for_custom_query(if clean_lang.is_empty() {
                &pack.default_lang
            } else {
                &clean_lang
            })
        } else {
            let mut p = Self::for_pack(pack);
            if !clean_lang.is_empty() {
                p.lang = clean_lang;
                p.allow_non_en = !p.lang.eq_ignore_ascii_case("en");
            }
            p
        };

        let requested_days = filters.max_age_days.max(1);
        params.include_long = filters.include_long;
        match mode {
            RadarMode::Outlier => {
                if requested_days <= 90 {
                    params.days = requested_days;
                    params.mine_days = if requested_days <= 30 {
                        requested_days
                    } else {
                        180
                    };
                } else {
                    params.days = 90;
                    params.mine_days = requested_days.min(365);
                }
                params.max_subs = if filters.max_subs == UNLIMITED_MAX_SUBS {
                    UNLIMITED_MAX_SUBS
                } else {
                    filters.max_subs.max(pack.default_max_subs)
                };
                params.min_views = filters.min_views;
                params.min_multiplier = filters.min_multiplier.min(3.5);
                params.min_views_to_subs = filters.min_views_to_subs.min(3.0);
                params.search_order = SearchOrder::Relevance;
            }
            RadarMode::FreshBreakout => {
                params.days = requested_days;
                params.mine_days = requested_days.min(30);
                params.max_subs = filters.max_subs;
                params.min_views = filters.min_views;
                params.min_multiplier = filters.min_multiplier;
                params.min_views_to_subs = filters.min_views_to_subs;
                params.search_order = if requested_days <= 14 {
                    SearchOrder::ViewCount
                } else {
                    SearchOrder::Relevance
                };
            }
        }
        params
    }

    /// Computes the canonical SQLite `pack_outliers:*` cache key shared identically by the desktop
    /// workbench and `outspike-cli scan` so both share 24h/1h cached scan snapshots cleanly without
    /// cross-contaminating `relevance` vs `viewCount`, `medium`-only vs `include_long`, or modified
    /// active seed sets (`disabled_queries` are strictly excluded from the active-seed fingerprint).
    pub fn pack_scan_cache_key(
        &self,
        pack: &NichePack,
        mode: RadarMode,
        effective_lang: &str,
    ) -> String {
        let base_cache_key = if effective_lang.eq_ignore_ascii_case("en") {
            pack.id.clone()
        } else {
            format!("{}:{}", pack.id, effective_lang)
        };
        let raw_mode_queries = crate::niche_presets::raw_queries_for_pack_mode(pack, mode);
        let enabled_mode_queries = crate::niche_presets::resolve_queries_for_pack_mode(pack, mode);
        let include_query_fingerprint = (!pack.is_builtin && !pack.id.starts_with("custom:"))
            || enabled_mode_queries.len() != raw_mode_queries.len();

        let is_legacy_default_scan = mode == RadarMode::Outlier
            && self.days == 90
            && self.max_subs == pack.default_max_subs
            && self.max_subs != UNLIMITED_MAX_SUBS
            && (self.min_multiplier - 3.5).abs() < 0.05
            && self.search_order == SearchOrder::Relevance
            && !self.include_long
            && !include_query_fingerprint;
        if is_legacy_default_scan {
            base_cache_key
        } else {
            let mult_tenths = (self.min_multiplier.max(0.0) * 10.0).round() as u32;
            let mut key = format!(
                "{base_cache_key}:{}:{}d:s{}:m{mult_tenths}:o_{}",
                mode.as_code(),
                self.days,
                self.max_subs,
                self.search_order.as_api_param(),
            );
            if include_query_fingerprint {
                let fp = fingerprint_enabled_queries(&enabled_mode_queries);
                let _ = write!(key, ":q_{fp:016x}");
            }
            if self.include_long {
                key.push_str(":long");
            }
            key
        }
    }

    /// Returns the canonical cache TTL in seconds (`1h` for 24h surge scans, `24h` otherwise).
    pub const fn pack_scan_cache_ttl_secs(&self) -> i64 {
        if self.days <= 1 { 3_600 } else { 86_400 }
    }
}

fn fingerprint_enabled_queries(enabled_queries: &[String]) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for q in enabled_queries {
        let norm = q.trim().to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        for byte in norm.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        hash ^= u64::from(b'\n');
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn format_u32_commas(value: u32) -> String {
    let raw = value.to_string();
    let len = raw.len();
    let mut out = String::with_capacity(len + len / 3);
    for (ix, ch) in raw.chars().enumerate() {
        if ix > 0 && (len - ix).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Deterministic pre-scan YouTube Data API v3 quota estimate (Step 5.3).
///
/// Accounts for active (non-paused) seed queries, `include_long` (`>20min` extra `search.list` bucket),
/// `RadarMode` (`Outlier` low-subscriber Stage 3 narrowing vs `FreshBreakout` / open-subs Stage 4
/// Top-45 high-VPH channel baseline guardrail), local SQLite cache hits (`0` live units), and
/// today's remaining Pacific Time daily quota.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanQuotaEstimate {
    pub total_seed_count: usize,
    pub enabled_seed_count: usize,
    pub duration_buckets: usize,
    pub search_calls: usize,
    pub cache_hit: bool,
    pub top45_guardrail_active: bool,
    pub estimated_baseline_channels: usize,
    pub search_units: u32,
    pub hydration_and_baseline_units: u32,
    pub estimated_units: u32,
    pub remaining_before: u32,
    pub projected_remaining_after: u32,
    pub exceeds_remaining_quota: bool,
}

impl ScanQuotaEstimate {
    /// Formats a concise cost badge such as `"~660 units"` / `"~660 点"` or `"0 units (cache hit)"` / `"0 点缓存命中"`.
    pub fn format_compact_cost(&self, locale: Locale) -> String {
        if self.enabled_seed_count == 0 {
            return locale
                .pick("0 units (seeds paused)", "0 点（种子词已暂停）")
                .to_owned();
        }
        if self.cache_hit {
            return locale
                .pick("0 units (cache hit)", "0 点缓存命中")
                .to_owned();
        }
        let cost = format_u32_commas(self.estimated_units);
        match locale {
            Locale::En => format!("~{cost} units"),
            Locale::ZhCn => format!("~{cost} 点"),
        }
    }

    /// Formats the pre-scan cost paired with today's remaining quota (e.g. `"~660 点 · 剩余 9,340 点"`).
    pub fn format_with_remaining(&self, locale: Locale) -> String {
        let rem = format_u32_commas(self.remaining_before);
        if self.enabled_seed_count == 0 {
            return match locale {
                Locale::En => format!("0 units (all seeds paused) · {rem} left"),
                Locale::ZhCn => format!("0 点（种子词已全部暂停） · 剩余 {rem} 点"),
            };
        }
        if self.cache_hit {
            return match locale {
                Locale::En => format!("0 units (cache hit) · {rem} left"),
                Locale::ZhCn => format!("0 点缓存命中 · 剩余 {rem} 点"),
            };
        }
        let cost = format_u32_commas(self.estimated_units);
        match locale {
            Locale::En => format!("~{cost} units · {rem} left"),
            Locale::ZhCn => format!("~{cost} 点 · 剩余 {rem} 点"),
        }
    }

    /// Formats a transparent stage-by-stage breakdown suitable for hover tooltips and dialog previews.
    pub fn format_tooltip_breakdown(&self, locale: Locale) -> String {
        let rem = format_u32_commas(self.remaining_before);
        if self.enabled_seed_count == 0 {
            return locale
                .pick(
                    "All seed phrases in this Niche Pack are paused (0 API units). Enable at least 1 seed phrase to scan.",
                    "当前赛道包所有种子词均处于暂停状态（消耗 0 点配额）。请启用至少 1 条种子词后再发起实扫。",
                )
                .to_owned();
        }
        if self.cache_hit {
            return match locale {
                Locale::En => format!(
                    "Exact local SQLite cache hit (0 API units spent · {rem} remaining today). Hold or click Rescan to force a live refresh."
                ),
                Locale::ZhCn => format!(
                    "命中本地 SQLite 有效快照（本次消耗 0 点配额 · 今日剩余 {rem} 点）。如需绕过缓存获取实时播放量可点击强制重扫。"
                ),
            };
        }
        let cost = format_u32_commas(self.estimated_units);
        let after = format_u32_commas(self.projected_remaining_after);
        let guardrail_note = if self.top45_guardrail_active {
            locale.pick("Top-45 VPH guardrail ON", "Top-45 高流速频道护栏开启")
        } else {
            locale.pick("Low-sub Stage 3 filter", "低粉频道前置收敛")
        };
        match locale {
            Locale::En => format!(
                "Est. ~{cost} units ({}/{self_total} seeds x {} duration = {} pts search + ~{} pts Stage 2-4 [{guardrail_note}, ~{} ch]) · Today: {rem} left -> ~{after} after",
                self.enabled_seed_count,
                self.duration_buckets,
                format_u32_commas(self.search_units),
                self.hydration_and_baseline_units,
                self.estimated_baseline_channels,
                self_total = self.total_seed_count,
            ),
            Locale::ZhCn => format!(
                "预估消耗 ~{cost} 点（启用 {}/{self_total} 词 x {} 档时长 = {} 点检索 + ~{} 点基线核验 [{guardrail_note}, ~{} 频道]）· 今日剩余 {rem} 点 -> 扫后约剩 {after} 点",
                self.enabled_seed_count,
                self.duration_buckets,
                format_u32_commas(self.search_units),
                self.hydration_and_baseline_units,
                self.estimated_baseline_channels,
                self_total = self.total_seed_count,
            ),
        }
    }
}

/// Pure function estimating YouTube Data API v3 quota expenditure for scanning `pack` under `mode` and `params`.
pub fn estimate_pack_scan_quota(
    pack: &NichePack,
    mode: RadarMode,
    params: &ScanParams,
    cache_hit: bool,
    quota: &QuotaStatus,
) -> ScanQuotaEstimate {
    let raw_seeds = crate::niche_presets::raw_queries_for_pack_mode(pack, mode);
    let enabled_seeds = crate::niche_presets::resolve_queries_for_pack_mode(pack, mode);
    let total_seed_count = raw_seeds.len();
    let enabled_seed_count = enabled_seeds.len();
    let duration_buckets = if params.include_long { 2 } else { 1 };
    let search_calls = enabled_seed_count.saturating_mul(duration_buckets);
    let top45_guardrail_active =
        params.max_subs == UNLIMITED_MAX_SUBS || params.max_subs > HIGH_SUBS_GUARDRAIL_THRESHOLD;
    let remaining_before = quota.remaining_units();

    if enabled_seed_count == 0 {
        return ScanQuotaEstimate {
            total_seed_count,
            enabled_seed_count: 0,
            duration_buckets,
            search_calls: 0,
            cache_hit: false,
            top45_guardrail_active,
            estimated_baseline_channels: 0,
            search_units: 0,
            hydration_and_baseline_units: 0,
            estimated_units: 0,
            remaining_before,
            projected_remaining_after: remaining_before,
            exceeds_remaining_quota: false,
        };
    }

    if cache_hit {
        return ScanQuotaEstimate {
            total_seed_count,
            enabled_seed_count,
            duration_buckets,
            search_calls,
            cache_hit: true,
            top45_guardrail_active,
            estimated_baseline_channels: 0,
            search_units: 0,
            hydration_and_baseline_units: 0,
            estimated_units: 0,
            remaining_before,
            projected_remaining_after: remaining_before,
            exceeds_remaining_quota: false,
        };
    }

    let estimated_baseline_channels = if top45_guardrail_active {
        // Open or >50K subscriber cap retains broad candidate channels, capped strictly at 45 by Step 5.1 guardrail.
        search_calls
            .saturating_mul(15)
            .min(STAGE4_MAX_BASELINE_CHANNELS)
    } else if params.max_subs <= 5_000 {
        search_calls.saturating_mul(2).min(25)
    } else if params.max_subs <= 15_000 {
        search_calls.saturating_mul(3).min(30)
    } else {
        // Default <= 30K..50K low-sub mode narrows Stage 3 channels before Stage 4 playlistItems.list(15).
        let per_call = match mode {
            RadarMode::Outlier => 4,
            RadarMode::FreshBreakout => 6,
        };
        search_calls.saturating_mul(per_call).min(36)
    };

    let search_units = u32::try_from(search_calls).unwrap_or(0).saturating_mul(100);
    let stage2_video_batches = u32::try_from(search_calls).unwrap_or(0);
    let stage3_channel_batches = u32::try_from(search_calls.div_ceil(2)).unwrap_or(0);
    let stage4_playlist_units = u32::try_from(estimated_baseline_channels).unwrap_or(0);
    let stage4_baseline_video_batches =
        u32::try_from((estimated_baseline_channels.saturating_mul(6)).div_ceil(50)).unwrap_or(0);

    let hydration_and_baseline_units = stage2_video_batches
        .saturating_add(stage3_channel_batches)
        .saturating_add(stage4_playlist_units)
        .saturating_add(stage4_baseline_video_batches);
    let estimated_units = search_units.saturating_add(hydration_and_baseline_units);
    let projected_remaining_after = remaining_before.saturating_sub(estimated_units);
    let exceeds_remaining_quota = estimated_units > remaining_before;

    ScanQuotaEstimate {
        total_seed_count,
        enabled_seed_count,
        duration_buckets,
        search_calls,
        cache_hit: false,
        top45_guardrail_active,
        estimated_baseline_channels,
        search_units,
        hydration_and_baseline_units,
        estimated_units,
        remaining_before,
        projected_remaining_after,
        exceeds_remaining_quota,
    }
}

/// Convenience pure estimator deriving [`ScanParams`] directly from `(pack, mode, filters, lang_override)`.
pub fn estimate_pack_scan_quota_for_filters(
    pack: &NichePack,
    mode: RadarMode,
    filters: &FilterSpec,
    lang_override: &str,
    cache_hit: bool,
    quota: &QuotaStatus,
) -> ScanQuotaEstimate {
    let params = ScanParams::for_pack_with_mode(pack, mode, filters, lang_override);
    estimate_pack_scan_quota(pack, mode, &params, cache_hit, quota)
}

/// Single API quota expenditure record written to `quota_ledger`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaSpendEntry {
    pub endpoint: String,
    pub units: u32,
    pub created_at_unix: i64,
}

/// Daily Pacific Time (`America/Los_Angeles`) YouTube API quota status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaStatus {
    pub pt_date: String,
    pub used_units: u32,
    pub daily_limit: u32,
    pub seconds_until_reset: u64,
}

impl Default for QuotaStatus {
    fn default() -> Self {
        Self {
            pt_date: String::new(),
            used_units: 0,
            daily_limit: 10_000,
            seconds_until_reset: 0,
        }
    }
}

impl QuotaStatus {
    pub const DAILY_FREE_LIMIT: u32 = 10_000;

    pub const fn remaining_units(&self) -> u32 {
        self.daily_limit.saturating_sub(self.used_units)
    }

    pub fn usage_ratio(&self) -> f64 {
        if self.daily_limit == 0 {
            return 0.0;
        }
        f64::from(self.used_units) / f64::from(self.daily_limit)
    }
}

/// Proxy connectivity diagnostic report returned by `ping_youtube_api`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyPingReport {
    pub reachable: bool,
    pub latency_ms: u64,
    pub http_status: u16,
    pub resolved_via: String,
}
