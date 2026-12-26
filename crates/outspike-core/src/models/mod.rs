mod scan_quota;
mod studio;

use crate::i18n::Locale;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use scan_quota::{
    ProxyPingReport, QuotaSpendEntry, QuotaStatus, ScanParams, ScanQuotaEstimate,
    estimate_pack_scan_quota, estimate_pack_scan_quota_for_filters,
};
pub use studio::{
    HotComment, PLATFORM_YOUTUBE, PromptTemplateKind, RecentLookup, RecentLookupKind,
    StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, TeardownMaterials, TranscriptSegment,
    VideoStudyNote, WatchedChannel, WatchlistDurationMode,
};

/// Unlimited subscriber cap sentinel (`0` means no upper subscriber bound, matching `max_per_channel == 0`).
pub const UNLIMITED_MAX_SUBS: u64 = 0;

/// Subscriber cap threshold above which Stage 4 enforces the Top-45 high-VPH channel baseline guardrail.
pub const HIGH_SUBS_GUARDRAIL_THRESHOLD: u64 = 50_000;

/// Maximum unique channels fetched in Stage 4 (`playlistItems.list(15)`) when `max_subs` is unlimited
/// or above [`HIGH_SUBS_GUARDRAIL_THRESHOLD`], locking a single full scan to ~650--700 quota units.
pub const STAGE4_MAX_BASELINE_CHANNELS: usize = 45;

/// Supported short API scan windows in days (`24h`, `5d`, `7d`, `14d`).
pub const SHORT_SCAN_WINDOW_DAYS: [u32; 4] = [1, 5, 7, 14];

/// Full ordered list of discovery time windows in days (`24h` through `365d`).
pub const ALL_WINDOW_DAYS: [u32; 8] = [1, 5, 7, 14, 30, 90, 180, 365];

/// YouTube Data API v3 `search.list` `order` strategy (Step 5.1 Dual-Engine Precision & Recall).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchOrder {
    /// `order=relevance` (default for low-subscriber `Outlier` scans so small channels are not drowned out).
    #[default]
    Relevance,
    /// `order=viewCount` (default for `<= 14d` short-window `FreshBreakout` scans to pull true top-viewed hits).
    #[serde(alias = "viewCount")]
    ViewCount,
}

impl SearchOrder {
    pub const ALL: [Self; 2] = [Self::Relevance, Self::ViewCount];

    /// Exact `order` query parameter value expected by YouTube Data API v3 `search.list`.
    pub const fn as_api_param(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::ViewCount => "viewCount",
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Relevance => crate::i18n::tr::common::search_order_relevance(locale),
            Self::ViewCount => crate::i18n::tr::common::search_order_view_count(locale),
        }
    }
}

/// Dual-view layout mode for the center Radar workbench (Step 5.3 Grid vs Compact Table).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RadarViewMode {
    /// Default 16:9 proportional cover wall (`OutlierCard` multi-column virtual grid).
    #[default]
    Grid,
    /// High-density 120Hz virtualized leaderboard table (15--20 rows/screen with micro-thumbnails).
    CompactTable,
}

impl RadarViewMode {
    pub const ALL: [Self; 2] = [Self::Grid, Self::CompactTable];

    pub const fn as_code(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::CompactTable => "table",
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Grid => crate::i18n::tr::common::view_mode_grid(locale),
            Self::CompactTable => crate::i18n::tr::common::view_mode_table(locale),
        }
    }
}

/// Dual-mode discovery radar preset (`Outlier` low-sub anomalies vs `FreshBreakout` short-window surges).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RadarMode {
    /// Default low-subscriber outlier mode (`<= 50K` subs, `>= 3.5x` median, `180d` filter / `90d` scan).
    #[default]
    Outlier,
    /// Short-window fresh breakout mode (`7d` default window, unlimited subs, `0.0` unlimited cumulative median, `ViewsPerHour` sort).
    FreshBreakout,
}

impl RadarMode {
    pub const ALL: [Self; 2] = [Self::Outlier, Self::FreshBreakout];

    pub const fn as_code(self) -> &'static str {
        match self {
            Self::Outlier => "outlier",
            Self::FreshBreakout => "fresh",
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Outlier => crate::i18n::tr::common::radar_mode_outlier(locale),
            Self::FreshBreakout => crate::i18n::tr::common::radar_mode_fresh_breakout(locale),
        }
    }

    /// Returns the canonical independent default [`FilterSpec`] preset for this radar mode.
    pub fn default_filter_spec(self) -> FilterSpec {
        match self {
            Self::Outlier => FilterSpec::default(),
            Self::FreshBreakout => FilterSpec {
                max_subs: UNLIMITED_MAX_SUBS,
                min_views: 5_000,
                min_multiplier: 0.0,
                min_views_to_subs: 0.0,
                max_age_days: 7,
                max_per_channel: 2,
                style: None,
                pack_id: None,
                keyword: String::new(),
                only_streak_winners: false,
                include_long: false,
                sort_by: SortBy::ViewsPerHour,
            },
        }
    }
}

/// Content presentation archetype inferred from third-person vs first-person framing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentStyle {
    #[default]
    Teardown,
    Vlog,
}

impl ContentStyle {
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::Teardown => "teardown",
            Self::Vlog => "vlog",
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Teardown => crate::i18n::tr::common::style_teardown(locale),
            Self::Vlog => crate::i18n::tr::common::style_vlog(locale),
        }
    }
}

/// How an outlier candidate entered the funnel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceMode {
    /// Direct match from Step 1 `search.list`.
    #[default]
    Search,
    /// Zero-extra-quota sibling hit discovered via Step 4 `playlistItems.list` deep-mining.
    Mined,
}

impl SourceMode {
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Mined => "mined",
        }
    }
}

/// Summary of one recent upload on the same channel for median baseline & 15-bar chart comparison.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelRecentUpload {
    pub video_id: String,
    pub title: String,
    pub views: u64,
    pub duration_sec: u32,
    pub published_at: String,
}

/// Long-form historical baseline of a low-subscriber channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelBaseline {
    pub channel_id: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub channel_url: String,
    pub subs: u64,
    pub video_count: u64,
    pub uploads_playlist_id: String,
    pub median_views: u64,
    pub recent_longform_count: usize,
    pub is_consistent_winner: bool,
    #[serde(default)]
    pub recent_uploads: Vec<ChannelRecentUpload>,
}

/// Scored YouTube outlier / fresh breakout video record.
///
/// `age_hours` and `views_per_hour` are backward-compatible (`#[serde(default)]` on the wire)
/// and fall back automatically from `age_days` / `published_at` / `views_per_day` when
/// deserializing legacy SQLite `saved_outliers` or `api_cache` JSON snapshots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "VideoOutlierWire")]
pub struct VideoOutlier {
    pub video_id: String,
    pub url: String,
    pub title: String,
    pub description: String,
    pub channel_id: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub channel_url: String,
    pub published_at: String,
    pub age_days: f64,
    #[serde(default)]
    pub age_hours: f64,
    pub duration_sec: u32,
    pub duration_fmt: String,
    pub views: u64,
    pub likes: u64,
    pub comments: u64,
    pub views_per_day: u64,
    #[serde(default)]
    pub views_per_hour: u64,
    pub thumbnail_url: String,
    #[serde(default)]
    pub local_thumb_path: Option<PathBuf>,
    pub pack_id: String,
    pub lane_label: String,
    pub matched_query: String,
    pub source_mode: SourceMode,
    pub content_style: ContentStyle,
    pub subs: u64,
    pub channel_video_count: u64,
    pub median_views: u64,
    pub recent_longform_count: usize,
    pub outlier_multiplier: f64,
    #[serde(default)]
    pub velocity_multiplier: f64,
    pub views_to_subs: f64,
    pub is_consistent_winner: bool,
    pub effective_outlier_score: f64,
    pub teardown_priority_score: f64,
    #[serde(default)]
    pub recent_uploads: Vec<ChannelRecentUpload>,
    #[serde(default)]
    pub is_bookmarked: bool,
}

#[derive(Deserialize)]
struct VideoOutlierWire {
    video_id: String,
    url: String,
    title: String,
    description: String,
    channel_id: String,
    channel_title: String,
    channel_handle: String,
    channel_url: String,
    published_at: String,
    age_days: f64,
    #[serde(default)]
    age_hours: Option<f64>,
    duration_sec: u32,
    duration_fmt: String,
    views: u64,
    likes: u64,
    comments: u64,
    views_per_day: u64,
    #[serde(default)]
    views_per_hour: Option<u64>,
    thumbnail_url: String,
    #[serde(default)]
    local_thumb_path: Option<PathBuf>,
    pack_id: String,
    lane_label: String,
    matched_query: String,
    source_mode: SourceMode,
    content_style: ContentStyle,
    subs: u64,
    channel_video_count: u64,
    median_views: u64,
    recent_longform_count: usize,
    outlier_multiplier: f64,
    #[serde(default)]
    velocity_multiplier: Option<f64>,
    views_to_subs: f64,
    is_consistent_winner: bool,
    effective_outlier_score: f64,
    teardown_priority_score: f64,
    #[serde(default)]
    recent_uploads: Vec<ChannelRecentUpload>,
    #[serde(default)]
    is_bookmarked: bool,
}

fn round2_local(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

fn parse_fallback_age_hours_from_published_at(published_at: &str) -> Option<f64> {
    let trimmed = published_at.trim();
    if trimmed.is_empty() {
        return None;
    }
    let now = Utc::now();
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        let secs = (now - dt.with_timezone(&Utc)).num_seconds().max(900);
        return Some(round2_local(secs as f64 / 3_600.0));
    }
    let ymd = trimmed.get(..10)?;
    let date = NaiveDate::parse_from_str(ymd, "%Y-%m-%d").ok()?;
    let dt = date.and_hms_opt(0, 0, 0)?.and_utc();
    let secs = (now - dt).num_seconds().max(3_600);
    Some(round2_local(secs as f64 / 3_600.0))
}

fn derive_fallback_age_hours(
    age_days: f64,
    published_at: &str,
    views: u64,
    views_per_day: u64,
) -> f64 {
    if age_days.is_finite() && age_days > 0.0 {
        return round2_local(age_days * 24.0);
    }
    if let Some(hours) = parse_fallback_age_hours_from_published_at(published_at) {
        return hours;
    }
    if views > 0 && views_per_day > 0 {
        let est_days = (views as f64 / views_per_day as f64).max(0.25 / 24.0);
        return round2_local(est_days * 24.0);
    }
    if views > 0 { 24.0 } else { 0.0 }
}

fn derive_fallback_vph(
    explicit_age_hours: Option<f64>,
    resolved_age_hours: f64,
    views: u64,
    views_per_day: u64,
) -> u64 {
    if views == 0 {
        return 0;
    }
    if let Some(h) = explicit_age_hours
        && h.is_finite()
        && h > 0.0
    {
        return (views as f64 / h.max(0.25)).round().max(0.0) as u64;
    }
    if views_per_day > 0 {
        return (views_per_day as f64 / 24.0).round().max(0.0) as u64;
    }
    if resolved_age_hours.is_finite() && resolved_age_hours > 0.0 {
        return (views as f64 / resolved_age_hours.max(0.25))
            .round()
            .max(0.0) as u64;
    }
    0
}

impl From<VideoOutlierWire> for VideoOutlier {
    fn from(wire: VideoOutlierWire) -> Self {
        let explicit_age = wire.age_hours.filter(|h| h.is_finite() && *h > 0.0);
        let resolved_age_hours = explicit_age.unwrap_or_else(|| {
            derive_fallback_age_hours(
                wire.age_days,
                &wire.published_at,
                wire.views,
                wire.views_per_day,
            )
        });
        let resolved_vph = wire.views_per_hour.unwrap_or_else(|| {
            derive_fallback_vph(
                explicit_age,
                resolved_age_hours,
                wire.views,
                wire.views_per_day,
            )
        });
        let resolved_velocity_mult = wire
            .velocity_multiplier
            .filter(|vm| vm.is_finite() && *vm > 0.0)
            .map_or_else(
                || {
                    let ref_pub = wire
                        .recent_uploads
                        .iter()
                        .find(|u| u.video_id == wire.video_id && !u.published_at.trim().is_empty())
                        .map_or(wire.published_at.as_str(), |u| u.published_at.as_str());
                    let ref_now =
                        crate::scoring::derive_snapshot_reference_utc(ref_pub, resolved_age_hours)
                            .unwrap_or_else(Utc::now);
                    crate::scoring::compute_velocity_multiplier(
                        &wire.video_id,
                        resolved_vph as f64,
                        &wire.recent_uploads,
                        180,
                        ref_now,
                        wire.outlier_multiplier,
                    )
                },
                round2_local,
            );

        Self {
            video_id: wire.video_id,
            url: wire.url,
            title: wire.title,
            description: wire.description,
            channel_id: wire.channel_id,
            channel_title: wire.channel_title,
            channel_handle: wire.channel_handle,
            channel_url: wire.channel_url,
            published_at: wire.published_at,
            age_days: wire.age_days,
            age_hours: resolved_age_hours,
            duration_sec: wire.duration_sec,
            duration_fmt: wire.duration_fmt,
            views: wire.views,
            likes: wire.likes,
            comments: wire.comments,
            views_per_day: wire.views_per_day,
            views_per_hour: resolved_vph,
            thumbnail_url: wire.thumbnail_url,
            local_thumb_path: wire.local_thumb_path,
            pack_id: wire.pack_id,
            lane_label: wire.lane_label,
            matched_query: wire.matched_query,
            source_mode: wire.source_mode,
            content_style: wire.content_style,
            subs: wire.subs,
            channel_video_count: wire.channel_video_count,
            median_views: wire.median_views,
            recent_longform_count: wire.recent_longform_count,
            outlier_multiplier: wire.outlier_multiplier,
            velocity_multiplier: resolved_velocity_mult,
            views_to_subs: wire.views_to_subs,
            is_consistent_winner: wire.is_consistent_winner,
            effective_outlier_score: wire.effective_outlier_score,
            teardown_priority_score: wire.teardown_priority_score,
            recent_uploads: wire.recent_uploads,
            is_bookmarked: wire.is_bookmarked,
        }
    }
}

impl VideoOutlier {
    /// Returns accurate publish age in hours, falling back from `age_days` / `published_at` / `views_per_day`
    /// when `age_hours` was unset on legacy or synthetic records.
    pub fn effective_age_hours(&self) -> f64 {
        if self.age_hours.is_finite() && self.age_hours > 0.0 {
            self.age_hours
        } else {
            derive_fallback_age_hours(
                self.age_days,
                &self.published_at,
                self.views,
                self.views_per_day,
            )
        }
    }

    /// Returns accurate hourly velocity (`VPH`), falling back from `views_per_day / 24` or
    /// `views / effective_age_hours()` when `views_per_hour` was unset on legacy or synthetic records.
    pub fn effective_views_per_hour(&self) -> u64 {
        if self.views_per_hour > 0 {
            self.views_per_hour
        } else {
            let explicit =
                (self.age_hours.is_finite() && self.age_hours > 0.0).then_some(self.age_hours);
            let age_h = self.effective_age_hours();
            derive_fallback_vph(explicit, age_h, self.views, self.views_per_day)
        }
    }

    /// Returns accurate relative hourly velocity multiplier (`VPH` vs recent 15 cleaned long-form
    /// uploads' median hourly velocity), deriving a deterministic fallback when unset on legacy
    /// or synthetic records.
    pub fn effective_velocity_multiplier(&self) -> f64 {
        if self.velocity_multiplier.is_finite() && self.velocity_multiplier > 0.0 {
            self.velocity_multiplier
        } else {
            let vph = self.effective_views_per_hour();
            if vph == 0 {
                return 0.0;
            }
            let age_h = self.effective_age_hours();
            let ref_pub = self
                .recent_uploads
                .iter()
                .find(|u| u.video_id == self.video_id && !u.published_at.trim().is_empty())
                .map_or(self.published_at.as_str(), |u| u.published_at.as_str());
            let ref_now = crate::scoring::derive_snapshot_reference_utc(ref_pub, age_h)
                .unwrap_or_else(Utc::now);
            crate::scoring::compute_velocity_multiplier(
                &self.video_id,
                vph as f64,
                &self.recent_uploads,
                180,
                ref_now,
                self.outlier_multiplier,
            )
        }
    }

    /// Returns `true` when this video was uploaded within the last 48 hours and merits VPH surge highlighting.
    pub fn is_fresh_hot_video(&self) -> bool {
        let hours = self.effective_age_hours();
        hours > 0.0 && hours <= 48.0
    }
}

/// Built-in or user-created Niche Pack definition.
/// Note: `icon` stores a Lucide `IconName` identifier string (e.g. `"PawPrint"`), strictly zero Emoji.
///
/// - `queries` + `disabled_queries`: high-purity sentence hooks & sub-niche phrases for
///   `RadarMode::Outlier` (`order=relevance`).
/// - `fresh_queries` + `disabled_fresh_queries`: 1--3 word broad topic phrases for
///   `RadarMode::FreshBreakout` (`order=viewCount`). Falls back to `queries` when empty.
/// - `is_pinned`: pins this pack to the center pane's top Niche Scope Pill Bar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NichePack {
    pub id: String,
    pub name_en: String,
    pub name_zh: String,
    pub icon: String,
    pub queries: Vec<String>,
    #[serde(default)]
    pub disabled_queries: Vec<String>,
    #[serde(default)]
    pub fresh_queries: Vec<String>,
    #[serde(default)]
    pub disabled_fresh_queries: Vec<String>,
    pub default_lang: String,
    pub default_max_subs: u64,
    pub is_builtin: bool,
    #[serde(default)]
    pub is_pinned: bool,
    pub sort_order: i32,
}

fn is_phrase_in_disabled(disabled: &[String], query: &str) -> bool {
    let needle = query.trim();
    if needle.is_empty() {
        return false;
    }
    disabled
        .iter()
        .any(|d| d.trim().eq_ignore_ascii_case(needle))
}

fn set_phrase_enabled_in_track(
    queries: &[String],
    disabled: &mut Vec<String>,
    query: &str,
    enabled: bool,
) {
    let clean = query.trim();
    if clean.is_empty() {
        return;
    }
    disabled.retain(|existing| !existing.trim().eq_ignore_ascii_case(clean));
    if !enabled {
        let canonical = queries
            .iter()
            .map(|q| q.trim())
            .find(|q| q.eq_ignore_ascii_case(clean))
            .unwrap_or(clean)
            .to_owned();
        disabled.push(canonical);
    }
}

fn sanitize_track_disabled(queries: &[String], disabled: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw_dis in disabled {
        let dis = raw_dis.trim();
        if dis.is_empty() {
            continue;
        }
        if let Some(canonical) = queries
            .iter()
            .map(|q| q.trim())
            .find(|q| !q.is_empty() && q.eq_ignore_ascii_case(dis))
            && !out.iter().any(|seen| seen.eq_ignore_ascii_case(canonical))
        {
            out.push(canonical.to_owned());
        }
    }
    out
}

impl NichePack {
    pub fn display_name(&self, locale: Locale) -> &str {
        if self.is_builtin
            && let Some(builtin_title) = builtin_or_template_pack_title(&self.id, locale)
        {
            return builtin_title;
        }
        if self.id.starts_with("tpl_")
            && let Some(tpl_title) = builtin_or_template_pack_title(&self.id, locale)
        {
            return tpl_title;
        }
        let en = self.name_en.trim();
        let zh = self.name_zh.trim();
        if en.is_empty() {
            return &self.name_zh;
        }
        if zh.is_empty() || en == zh {
            return &self.name_en;
        }
        if locale.is_chinese() {
            &self.name_zh
        } else {
            &self.name_en
        }
    }

    /// Returns `true` when `query` (trimmed, case-insensitive) is marked paused in `disabled_queries`.
    pub fn is_query_disabled(&self, query: &str) -> bool {
        is_phrase_in_disabled(&self.disabled_queries, query)
    }

    /// Returns `true` when `query` (trimmed, case-insensitive) is marked paused in `disabled_fresh_queries`.
    pub fn is_fresh_query_disabled(&self, query: &str) -> bool {
        is_phrase_in_disabled(&self.disabled_fresh_queries, query)
    }

    /// Returns all non-empty trimmed seed phrases from `self.queries` that are NOT paused.
    pub fn enabled_queries(&self) -> Vec<String> {
        self.queries
            .iter()
            .map(|q| q.trim())
            .filter(|q| !q.is_empty() && !self.is_query_disabled(q))
            .map(ToOwned::to_owned)
            .collect()
    }

    /// Returns all non-empty trimmed seed phrases from `self.fresh_queries` that are NOT paused.
    pub fn enabled_fresh_queries(&self) -> Vec<String> {
        self.fresh_queries
            .iter()
            .map(|q| q.trim())
            .filter(|q| !q.is_empty() && !self.is_fresh_query_disabled(q))
            .map(ToOwned::to_owned)
            .collect()
    }

    /// Returns the number of active (non-paused) seed phrases in `self.queries`.
    pub fn enabled_query_count(&self) -> usize {
        self.queries
            .iter()
            .map(|q| q.trim())
            .filter(|q| !q.is_empty() && !self.is_query_disabled(q))
            .count()
    }

    /// Returns the number of active (non-paused) seed phrases in `self.fresh_queries`.
    pub fn enabled_fresh_query_count(&self) -> usize {
        self.fresh_queries
            .iter()
            .map(|q| q.trim())
            .filter(|q| !q.is_empty() && !self.is_fresh_query_disabled(q))
            .count()
    }

    /// Enables or pauses `query` in `self.disabled_queries` without removing `query` from `self.queries`.
    pub fn set_query_enabled(&mut self, query: &str, enabled: bool) {
        set_phrase_enabled_in_track(&self.queries, &mut self.disabled_queries, query, enabled);
    }

    /// Enables or pauses `query` in `self.disabled_fresh_queries` without removing `query` from `self.fresh_queries`.
    pub fn set_fresh_query_enabled(&mut self, query: &str, enabled: bool) {
        set_phrase_enabled_in_track(
            &self.fresh_queries,
            &mut self.disabled_fresh_queries,
            query,
            enabled,
        );
    }

    /// Toggles `query` between enabled and paused in `disabled_queries`, returning `true` if now enabled.
    pub fn toggle_query_enabled(&mut self, query: &str) -> bool {
        let now_enabled = self.is_query_disabled(query);
        self.set_query_enabled(query, now_enabled);
        now_enabled
    }

    /// Toggles `query` between enabled and paused in `disabled_fresh_queries`, returning `true` if now enabled.
    pub fn toggle_fresh_query_enabled(&mut self, query: &str) -> bool {
        let now_enabled = self.is_fresh_query_disabled(query);
        self.set_fresh_query_enabled(query, now_enabled);
        now_enabled
    }

    /// Returns deduplicated, trimmed `disabled_queries` restricted to phrases present in `self.queries`.
    pub fn sanitized_disabled_queries(&self) -> Vec<String> {
        sanitize_track_disabled(&self.queries, &self.disabled_queries)
    }

    /// Returns deduplicated, trimmed `disabled_fresh_queries` restricted to phrases present in `self.fresh_queries`.
    pub fn sanitized_disabled_fresh_queries(&self) -> Vec<String> {
        sanitize_track_disabled(&self.fresh_queries, &self.disabled_fresh_queries)
    }
}

/// Multi-dimensional local sorting strategies (0 API quota).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    TeardownPriority,
    OutlierMultiplier,
    VelocityMultiplier,
    ViewsPerHour,
    ViewsToSubs,
    TotalViews,
    ViewsPerDay,
    Newest,
    LowestSubs,
}

impl SortBy {
    pub const ALL: [Self; 9] = [
        Self::TeardownPriority,
        Self::OutlierMultiplier,
        Self::VelocityMultiplier,
        Self::ViewsPerHour,
        Self::ViewsToSubs,
        Self::TotalViews,
        Self::ViewsPerDay,
        Self::Newest,
        Self::LowestSubs,
    ];

    pub const fn label(self, locale: Locale) -> &'static str {
        use crate::i18n::tr::common;
        match self {
            Self::TeardownPriority => common::sort_teardown_priority(locale),
            Self::OutlierMultiplier => common::sort_outlier_multiplier(locale),
            Self::VelocityMultiplier => common::sort_velocity_multiplier(locale),
            Self::ViewsPerHour => common::sort_views_per_hour(locale),
            Self::ViewsToSubs => common::sort_views_to_subs(locale),
            Self::TotalViews => common::sort_total_views(locale),
            Self::ViewsPerDay => common::sort_views_per_day(locale),
            Self::Newest => common::sort_newest(locale),
            Self::LowestSubs => common::sort_lowest_subs(locale),
        }
    }
}

/// Resolves 5-locale compiled titles for Outspike's 9 built-in Niche Packs and 8 starter templates.
pub fn builtin_or_template_pack_title(pack_id: &str, locale: Locale) -> Option<&'static str> {
    use crate::i18n::tr::sidebar;
    match pack_id {
        "indie_saas" => Some(sidebar::pack_indie_saas(locale)),
        "tech_ai" => Some(sidebar::pack_tech_ai(locale)),
        "biz_finance" => Some(sidebar::pack_biz_finance(locale)),
        "english_lang" => Some(sidebar::pack_english_lang(locale)),
        "travel_vlog" => Some(sidebar::pack_travel_vlog(locale)),
        "cycling_gear" => Some(sidebar::pack_cycling_gear(locale)),
        "pets_animals" => Some(sidebar::pack_pets_animals(locale)),
        "gaming_dev" => Some(sidebar::pack_gaming_dev(locale)),
        "productivity" => Some(sidebar::pack_productivity(locale)),
        "tpl_ai_agents_radar" => Some(sidebar::tpl_ai_agents_radar(locale)),
        "tpl_cs_systems_eng" => Some(sidebar::tpl_cs_systems_eng(locale)),
        "tpl_mobile_indie_apps" => Some(sidebar::tpl_mobile_indie_apps(locale)),
        "tpl_startup_founders" => Some(sidebar::tpl_startup_founders(locale)),
        "tpl_business_strategy" => Some(sidebar::tpl_business_strategy(locale)),
        "tpl_camera_filmmaking" => Some(sidebar::tpl_camera_filmmaking(locale)),
        "tpl_science_video_essay" => Some(sidebar::tpl_science_video_essay(locale)),
        "tpl_fitness_longevity" => Some(sidebar::tpl_fitness_longevity(locale)),
        _ => None,
    }
}

/// In-memory filter & sort specification applied at 120Hz in the center Radar Grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FilterSpec {
    pub max_subs: u64,
    pub min_views: u64,
    pub min_multiplier: f64,
    pub min_views_to_subs: f64,
    pub max_age_days: u32,
    pub max_per_channel: usize,
    pub style: Option<ContentStyle>,
    pub pack_id: Option<String>,
    pub keyword: String,
    pub only_streak_winners: bool,
    #[serde(default)]
    pub include_long: bool,
    pub sort_by: SortBy,
}

impl Default for FilterSpec {
    fn default() -> Self {
        Self {
            max_subs: 50_000,
            min_views: 15_000,
            min_multiplier: 3.5,
            min_views_to_subs: 3.0,
            max_age_days: 180,
            max_per_channel: 2,
            style: None,
            pack_id: None,
            keyword: String::new(),
            only_streak_winners: false,
            include_long: false,
            sort_by: SortBy::TeardownPriority,
        }
    }
}
