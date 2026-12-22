use crate::i18n::Locale;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
            Self::Relevance => locale.pick("Relevance", "相关性 (保低粉)"),
            Self::ViewCount => locale.pick("View Count", "播放量直排"),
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
        let s = locale.strings();
        match self {
            Self::Outlier => s.mode_outlier,
            Self::FreshBreakout => s.mode_fresh_breakout,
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
        let s = locale.strings();
        match self {
            Self::Teardown => s.style_teardown,
            Self::Vlog => s.style_vlog,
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
                    let ref_now = crate::scoring::derive_snapshot_reference_utc(
                        &wire.published_at,
                        resolved_age_hours,
                    )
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
            let ref_now = crate::scoring::derive_snapshot_reference_utc(&self.published_at, age_h)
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NichePack {
    pub id: String,
    pub name_en: String,
    pub name_zh: String,
    pub icon: String,
    pub queries: Vec<String>,
    pub default_lang: String,
    pub default_max_subs: u64,
    pub is_builtin: bool,
    pub sort_order: i32,
}

impl NichePack {
    pub fn display_name(&self, locale: Locale) -> &str {
        match locale {
            Locale::En => &self.name_en,
            Locale::ZhCn => &self.name_zh,
        }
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
        let s = locale.strings();
        match self {
            Self::TeardownPriority => s.sort_teardown_priority,
            Self::OutlierMultiplier => s.sort_outlier_multiplier,
            Self::VelocityMultiplier => s.sort_velocity_multiplier,
            Self::ViewsPerHour => s.sort_views_per_hour,
            Self::ViewsToSubs => s.sort_views_to_subs,
            Self::TotalViews => s.sort_total_views,
            Self::ViewsPerDay => s.sort_views_per_day,
            Self::Newest => s.sort_newest,
            Self::LowestSubs => s.sort_lowest_subs,
        }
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
    /// cross-contaminating `relevance` vs `viewCount` or `medium`-only vs `include_long` scans.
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
        let is_legacy_default_scan = mode == RadarMode::Outlier
            && self.days == 90
            && self.max_subs == pack.default_max_subs
            && self.max_subs != UNLIMITED_MAX_SUBS
            && (self.min_multiplier - 3.5).abs() < 0.05
            && self.search_order == SearchOrder::Relevance
            && !self.include_long;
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

/// Duration filtering policy for Channel Watchlist active refresh, RSS fast scan, and local display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchlistDurationMode {
    /// Traditional long-form uploads only (`>= 180s`, excludes `#shorts`).
    #[default]
    LongformOnly,
    /// Keeps 1--3 minute breaking news, demos, and product launches (`>= 60s`, excludes `#shorts`).
    IncludeShortClips,
    /// Keeps every video length including YouTube Shorts (`>= 0s`).
    All,
}

impl WatchlistDurationMode {
    pub const ALL: [Self; 3] = [Self::LongformOnly, Self::IncludeShortClips, Self::All];

    pub const fn as_code(self) -> &'static str {
        match self {
            Self::LongformOnly => "longform_only",
            Self::IncludeShortClips => "include_short_clips",
            Self::All => "all",
        }
    }

    pub fn from_code(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "include_short_clips" | "clips" | "60s" => Self::IncludeShortClips,
            "all" | "shorts" => Self::All,
            _ => Self::LongformOnly,
        }
    }

    pub const fn min_duration_sec(self) -> u32 {
        match self {
            Self::LongformOnly => 180,
            Self::IncludeShortClips => 60,
            Self::All => 0,
        }
    }

    pub const fn allow_shorts_tag(self) -> bool {
        matches!(self, Self::All)
    }

    pub fn matches_video(self, duration_sec: u32, title: &str) -> bool {
        match self {
            Self::All => true,
            Self::LongformOnly | Self::IncludeShortClips => {
                duration_sec >= self.min_duration_sec()
                    && !title.to_ascii_lowercase().contains("#shorts")
            }
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::LongformOnly => locale.pick("Longform >=3m", "仅长片 >=3分"),
            Self::IncludeShortClips => locale.pick("Clips >=1m", "含短片 >=1分"),
            Self::All => locale.pick("All incl. Shorts", "全部含 Shorts"),
        }
    }
}

/// Tracked dark-horse channel stored in the user's Watchlist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchedChannel {
    pub channel_id: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub subs: u64,
    pub median_views: u64,
    #[serde(default)]
    pub group_name: String,
    pub added_at_unix: i64,
}

impl WatchedChannel {
    /// Returns the trimmed Watchlist group name (`""` indicates Ungrouped).
    pub fn normalized_group(&self) -> &str {
        self.group_name.trim()
    }

    /// Returns `true` when `channel_id` is a pending `@handle` stub awaiting online `UC...` resolution.
    pub fn is_handle_stub(&self) -> bool {
        self.channel_id.trim().starts_with('@')
    }

    /// Matches a video or profile against this tracked channel by either concrete `UC...` `channel_id`
    /// or case-insensitive `@handle`.
    pub fn matches_id_or_handle(&self, other_id: &str, other_handle: &str) -> bool {
        let self_id = self.channel_id.trim();
        let cand_id = other_id.trim();
        if !self_id.is_empty() && !cand_id.is_empty() {
            if self.is_handle_stub() || cand_id.starts_with('@') {
                if self_id.eq_ignore_ascii_case(cand_id) {
                    return true;
                }
            } else if self_id == cand_id {
                return true;
            }
        }
        let self_h = self.channel_handle.trim();
        let cand_h = other_handle.trim();
        if self_h.starts_with('@') && cand_h.starts_with('@') && self_h.eq_ignore_ascii_case(cand_h)
        {
            return true;
        }
        if self.is_handle_stub() && cand_h.starts_with('@') && self_id.eq_ignore_ascii_case(cand_h)
        {
            return true;
        }
        if cand_id.starts_with('@')
            && self_h.starts_with('@')
            && cand_id.eq_ignore_ascii_case(self_h)
        {
            return true;
        }
        false
    }
}

/// Top audience comment fetched on demand via `commentThreads.list` (1 quota unit).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotComment {
    pub comment_id: String,
    pub author: String,
    pub text: String,
    pub like_count: u64,
    pub reply_count: u32,
    pub published_at: String,
}

/// Single timeline caption segment with `00:00 - 00:45` Golden Hook marker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_sec: f64,
    pub duration_sec: f64,
    pub text: String,
    pub is_golden_hook: bool,
}

impl TranscriptSegment {
    pub const GOLDEN_HOOK_WINDOW_SEC: f64 = 45.0;

    pub fn new(start_sec: f64, duration_sec: f64, text: impl Into<String>) -> Self {
        let clean_start = start_sec.max(0.0);
        let clean_dur = duration_sec.max(0.0);
        Self {
            start_sec: clean_start,
            duration_sec: clean_dur,
            text: text.into(),
            is_golden_hook: clean_start < Self::GOLDEN_HOOK_WINDOW_SEC,
        }
    }

    pub fn timestamp_label(&self) -> String {
        let total = self.start_sec.max(0.0).floor() as u32;
        if total >= 3600 {
            format!(
                "{}:{:02}:{:02}",
                total / 3600,
                (total % 3600) / 60,
                total % 60
            )
        } else {
            format!("{:02}:{:02}", total / 60, total % 60)
        }
    }
}

/// Cached right-pane teardown materials (Top 20 hot comments + timeline transcript).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TeardownMaterials {
    pub video_id: String,
    pub comments: Vec<HotComment>,
    pub transcript: Vec<TranscriptSegment>,
    pub fetched_at_unix: i64,
}

/// Built-in forensic AI prompt templates for the right-pane Prompt Studio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptTemplateKind {
    #[default]
    FullForensicTeardown,
    CtrPackagingDiagnosis,
    GoldenHookReverse,
    CrossNicheAdaptation,
}

impl PromptTemplateKind {
    pub const ALL: [Self; 4] = [
        Self::FullForensicTeardown,
        Self::CtrPackagingDiagnosis,
        Self::GoldenHookReverse,
        Self::CrossNicheAdaptation,
    ];

    pub const fn title(self, locale: Locale) -> &'static str {
        let s = locale.strings();
        match self {
            Self::FullForensicTeardown => s.prompt_full_forensic,
            Self::CtrPackagingDiagnosis => s.prompt_ctr_diagnosis,
            Self::GoldenHookReverse => s.prompt_hook_reverse,
            Self::CrossNicheAdaptation => s.prompt_cross_niche,
        }
    }
}

/// Creator production workflow status attached to a studied/bookmarked outlier video (Step 1.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyWorkflowStatus {
    #[default]
    ToStudy,
    Adaptable,
    Produced,
}

impl StudyWorkflowStatus {
    pub const ALL: [Self; 3] = [Self::ToStudy, Self::Adaptable, Self::Produced];

    pub const fn as_code(self) -> &'static str {
        match self {
            Self::ToStudy => "to_study",
            Self::Adaptable => "adaptable",
            Self::Produced => "produced",
        }
    }

    pub fn from_code(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "adaptable" => Self::Adaptable,
            "produced" => Self::Produced,
            _ => Self::ToStudy,
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::ToStudy => locale.pick("To Study", "待拆解"),
            Self::Adaptable => locale.pick("Adaptable", "可改编"),
            Self::Produced => locale.pick("Produced", "已制作"),
        }
    }
}

/// Personal one-line takeaway note and topic workflow status persisted in `video_study_notes`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoStudyNote {
    pub video_id: String,
    pub workflow_status: StudyWorkflowStatus,
    pub takeaway_note: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub updated_at_unix: i64,
}

/// Kind of recent `Cmd+K` lookup persisted in `recent_lookups` (Step 2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecentLookupKind {
    Video,
    Channel,
    Keyword,
}

impl RecentLookupKind {
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Channel => "channel",
            Self::Keyword => "keyword",
        }
    }

    pub fn from_code(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "video" => Self::Video,
            "channel" => Self::Channel,
            _ => Self::Keyword,
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Video => locale.pick("Video", "单条视频"),
            Self::Channel => locale.pick("Channel", "对标频道"),
            Self::Keyword => locale.pick("Keyword", "关键词"),
        }
    }
}

/// Recent `Cmd+K` video, channel, or keyword lookup persisted in `recent_lookups` (up to 20 entries).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentLookup {
    pub lookup_key: String,
    pub lookup_kind: RecentLookupKind,
    pub target_value: String,
    pub display_label: String,
    #[serde(default)]
    pub meta_subtitle: String,
    pub last_used_unix: i64,
}

impl RecentLookup {
    pub fn for_video(
        video_id: impl Into<String>,
        title: impl Into<String>,
        meta_subtitle: impl Into<String>,
        last_used_unix: i64,
    ) -> Self {
        let vid = video_id.into();
        let label = title.into();
        let display_label = if label.trim().is_empty() {
            vid.clone()
        } else {
            label
        };
        Self {
            lookup_key: format!("video:{vid}"),
            lookup_kind: RecentLookupKind::Video,
            target_value: vid,
            display_label,
            meta_subtitle: meta_subtitle.into(),
            last_used_unix,
        }
    }

    pub fn for_channel(
        channel_id: impl Into<String>,
        channel_title: impl Into<String>,
        channel_handle: &str,
        meta_subtitle: impl Into<String>,
        last_used_unix: i64,
    ) -> Self {
        let cid = channel_id.into();
        let title = channel_title.into();
        let display_label = if title.trim().is_empty() {
            if channel_handle.trim().is_empty() {
                cid.clone()
            } else {
                channel_handle.trim().to_owned()
            }
        } else if !channel_handle.trim().is_empty()
            && channel_handle.starts_with('@')
            && !title.contains(channel_handle)
        {
            format!("{title} ({channel_handle})")
        } else {
            title
        };
        Self {
            lookup_key: format!("channel:{cid}"),
            lookup_kind: RecentLookupKind::Channel,
            target_value: cid,
            display_label,
            meta_subtitle: meta_subtitle.into(),
            last_used_unix,
        }
    }

    pub fn for_keyword(
        keyword: impl Into<String>,
        meta_subtitle: impl Into<String>,
        last_used_unix: i64,
    ) -> Self {
        let raw = keyword.into();
        let clean = raw.trim().to_owned();
        let norm = clean.to_ascii_lowercase();
        Self {
            lookup_key: format!("keyword:{norm}"),
            lookup_kind: RecentLookupKind::Keyword,
            target_value: clean.clone(),
            display_label: clean,
            meta_subtitle: meta_subtitle.into(),
            last_used_unix,
        }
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

/// Canonical platform identifier reserved across models (`StoryBlueprint`, `SwipeAtom`) for future adapters.
pub const PLATFORM_YOUTUBE: &str = "youtube";

fn default_platform_youtube() -> String {
    PLATFORM_YOUTUBE.to_owned()
}

/// Structured category for reusable creator building blocks stored in `swipe_atoms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwipeAtomKind {
    Hook,
    TitleFormula,
    ThumbnailFrame,
    PeakClip,
}

impl SwipeAtomKind {
    pub const ALL: [Self; 4] = [
        Self::Hook,
        Self::TitleFormula,
        Self::ThumbnailFrame,
        Self::PeakClip,
    ];

    pub const fn as_code(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::TitleFormula => "title_formula",
            Self::ThumbnailFrame => "thumbnail_frame",
            Self::PeakClip => "peak_clip",
        }
    }

    pub fn try_from_code(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hook" => Some(Self::Hook),
            "title_formula" | "title" => Some(Self::TitleFormula),
            "thumbnail_frame" | "thumbnail" | "cover" => Some(Self::ThumbnailFrame),
            "peak_clip" | "peak" | "clip" => Some(Self::PeakClip),
            _ => None,
        }
    }

    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Hook => locale.pick("Opening Hook", "黄金开场钩子"),
            Self::TitleFormula => locale.pick("Title Formula", "标题填空母版"),
            Self::ThumbnailFrame => locale.pick("Thumbnail Frame", "封面视觉骨架"),
            Self::PeakClip => locale.pick("Retention Peak Clip", "高留存波峰片段"),
        }
    }
}

/// Atomic reusable viral building block persisted in `swipe_atoms` (multi-platform ready via `platform`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwipeAtom {
    pub id: String,
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub atom_kind: SwipeAtomKind,
    #[serde(default)]
    pub source_video_id: Option<String>,
    #[serde(default)]
    pub source_channel: Option<String>,
    #[serde(default)]
    pub niche_pack_id: Option<String>,
    #[serde(default)]
    pub start_sec: Option<f64>,
    #[serde(default)]
    pub end_sec: Option<f64>,
    pub title_or_template: String,
    pub content_body: String,
    #[serde(default)]
    pub takeaway_note: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub outlier_multiplier: Option<f64>,
    pub created_at_unix: i64,
}
