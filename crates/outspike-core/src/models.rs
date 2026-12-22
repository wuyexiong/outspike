use crate::i18n::Locale;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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

/// Scored low-subscriber YouTube outlier video record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    pub duration_sec: u32,
    pub duration_fmt: String,
    pub views: u64,
    pub likes: u64,
    pub comments: u64,
    pub views_per_day: u64,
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
    pub views_to_subs: f64,
    pub is_consistent_winner: bool,
    pub effective_outlier_score: f64,
    pub teardown_priority_score: f64,
    #[serde(default)]
    pub recent_uploads: Vec<ChannelRecentUpload>,
    #[serde(default)]
    pub is_bookmarked: bool,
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
    ViewsToSubs,
    TotalViews,
    ViewsPerDay,
    Newest,
    LowestSubs,
}

impl SortBy {
    pub const ALL: [Self; 7] = [
        Self::TeardownPriority,
        Self::OutlierMultiplier,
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

/// Tracked dark-horse channel stored in the user's Watchlist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchedChannel {
    pub channel_id: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub subs: u64,
    pub median_views: u64,
    pub added_at_unix: i64,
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
