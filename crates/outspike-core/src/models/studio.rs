use crate::i18n::Locale;
use serde::{Deserialize, Serialize};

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
        use crate::i18n::tr::common;
        match self {
            Self::LongformOnly => common::watchlist_dur_longform(locale),
            Self::IncludeShortClips => common::watchlist_dur_clips(locale),
            Self::All => common::watchlist_dur_all(locale),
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
        use crate::i18n::tr::common;
        match self {
            Self::FullForensicTeardown => common::prompt_full_forensic(locale),
            Self::CtrPackagingDiagnosis => common::prompt_ctr_diagnosis(locale),
            Self::GoldenHookReverse => common::prompt_hook_reverse(locale),
            Self::CrossNicheAdaptation => common::prompt_cross_niche(locale),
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
        use crate::i18n::tr::common;
        match self {
            Self::ToStudy => common::workflow_to_study(locale),
            Self::Adaptable => common::workflow_adaptable(locale),
            Self::Produced => common::workflow_produced(locale),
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
        use crate::i18n::tr::common;
        match self {
            Self::Video => common::lookup_kind_video(locale),
            Self::Channel => common::lookup_kind_channel(locale),
            Self::Keyword => common::lookup_kind_keyword(locale),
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
        use crate::i18n::tr::common;
        match self {
            Self::Hook => common::swipe_kind_hook(locale),
            Self::TitleFormula => common::swipe_kind_title_formula(locale),
            Self::ThumbnailFrame => common::swipe_kind_thumbnail_frame(locale),
            Self::PeakClip => common::swipe_kind_peak_clip(locale),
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
