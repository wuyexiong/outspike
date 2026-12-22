use crate::theme::{apply_from_settings, theme_mode_from_pref};
use chrono::{Local, Utc};
use gpui_kit::component::{ThemeMode, notification::NotificationType};
use gpui_kit::{
    App, AppContext, ClipboardItem, Context, Entity, EventEmitter, Global, SharedString, Window,
};
use imbl::Vector;
use outspike_core::{
    CoreError,
    briefing::{
        AtomSearchFilters, AtomSearchReport, CompareVideoInput, MAX_COMPARE_VIDEOS,
        MIN_COMPARE_VIDEOS, TopicComparisonBrief, build_comparison_ai_prompt,
        build_topic_comparison_brief, generate_swipe_atom_id, render_atom_search_markdown,
        render_comparison_brief_markdown, serialize_comparison_brief_json,
    },
    creator_lab::ChannelDnaProfile,
    dossier::{
        MAX_DOSSIER_VIDEOS, MIN_DOSSIER_VIDEOS, SourceDossier, SourceDossierInput,
        build_source_dossier, render_source_dossier_markdown, serialize_source_dossier_json,
    },
    export::{ExportFormat, build_export_filename, build_scoped_export_filename},
    forensics::{extract_comment_insights, parse_description_chapters},
    i18n::{Locale, PRIMARY_MOD},
    models::{
        FilterSpec, HotComment, NichePack, PLATFORM_YOUTUBE, QuotaStatus, RadarMode, RadarViewMode,
        RecentLookup, RecentLookupKind, ScanParams, ScanQuotaEstimate, SearchOrder, SortBy,
        StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, TeardownMaterials, TranscriptSegment,
        UNLIMITED_MAX_SUBS, VideoOutlier, VideoStudyNote, WatchedChannel, WatchlistDurationMode,
        estimate_pack_scan_quota,
    },
    niche_presets::{
        CURATED_PACK_ICONS, PACK_INDIE_SAAS, builtin_niche_packs, contains_forbidden_emoji,
        effective_pack_for_mode, generate_custom_pack_id,
    },
    retention::{
        VideoForensicsExt, bind_retention_peaks, build_video_forensics_ext,
        compute_pacing_telemetry, extract_production_hints, extract_watch_page_signals_from_html,
        fetch_sponsor_segments, fetch_video_forensics_ext,
    },
    scoring::{apply_local_filters, format_compact_views, sort_outliers},
    transcript::fetch_video_transcript_with_watch_html,
    watchlist::{ChannelHealthReport, diagnose_watchlist_channel_health},
    youtube_api::{
        BatchResolveChannelsResult, ChannelLookupRef, ChannelScoutResult, NoopApiCache,
        QuickSearchTarget, ScanStage, WatchlistRefreshResult, YouTubeApiClient,
        build_proxied_agent, clean_channel_handle, fast_scan_watchlist_rss,
        fetch_channel_dna_profile, inspect_single_video, parse_quick_search_target,
        refresh_watchlist_channels, resolve_channels_for_watchlist,
        run_four_stage_funnel_with_progress, scout_channel_uploads,
    },
};
use outspike_storage::{
    StorageError,
    db::{
        CachedTeardownRecord, DEFAULT_CACHE_TTL_SECS, DEFAULT_RECENT_LOOKUPS_LIMIT, SqliteApiCache,
        apply_watchlist_batch_with_stub_cleanup, clear_recent_lookups, clear_transient_scan_cache,
        commit_scan_results, delete_custom_niche_pack, delete_recent_lookup, delete_swipe_atom,
        get_cached_outlier_by_id, get_channel_dna_profile, get_video_forensics_ext,
        list_all_cached_outliers, list_all_video_study_notes, list_bookmarked_outliers,
        list_channel_dna_profiles, list_niche_packs, list_pack_scan_cache_timestamps,
        list_recent_lookups, list_watched_channels, load_cached_pack_outliers,
        load_cached_pack_outliers_at, load_cached_teardown_record, open_db,
        purge_expired_api_cache, read_today_pt_quota, record_quota_spend_at,
        remove_watched_channel, rename_watchlist_group, reset_builtin_niche_packs,
        save_hot_comments, save_transcript, search_swipe_atoms, set_outlier_bookmarked,
        set_self_channel_dna_flag, sync_watched_channels_resolving_stubs,
        update_watched_channel_group, upsert_channel_dna_profile, upsert_custom_niche_pack,
        upsert_recent_lookup, upsert_swipe_atom, upsert_video_forensics_ext,
        upsert_video_study_note, upsert_watched_channel, upsert_watched_channels_batch,
    },
    exporter::{
        write_outlier_export_file, write_outlier_export_to_path, write_text_export_file,
        write_text_export_to_path,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    settings::{AppSettings, ThemePreference, save_settings_to},
    thumb_cache::{
        clear_thumbnail_cache_dir, fetch_or_cache_thumbnail, hydrate_existing_local_thumbnails,
        populate_outlier_thumbnails,
    },
    watchlist_io::{
        WatchlistImportEntry, assign_channels_to_group_deduped, curated_seed_entries_for_groups,
        merge_resolved_watchlist_channels, parse_watchlist_import_text,
        plan_watchlist_import_merge, serialize_watchlist_json, serialize_watchlist_txt,
    },
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MAX_SESSION_INSPECTION_CACHE: usize = 32;

#[derive(Clone, Debug)]
struct SessionInspectionSnapshot {
    materials: Option<Arc<TeardownMaterials>>,
    forensics: Option<Arc<VideoForensicsExt>>,
    comments_state: CommentsLoadState,
    transcript_state: TranscriptLoadState,
    forensics_state: ForensicsLoadState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavTarget {
    AllOutliers,
    SavedBookmarks,
    ChannelWatchlist,
    /// Dedicated Creator Lab channel DNA view (`""` when opening unbound `My Channel` setup).
    CreatorLab(SharedString),
    /// Recent `Cmd+K` lookups (last 20 non-bookmarked videos, channels, and keyword searches).
    RecentLookups,
    /// Atomic Swipe Library (`swipe_atoms`: hooks, title formulas, thumbnail frames, peak clips).
    SwipeLibrary,
    NichePack(SharedString),
}

/// Provenance metadata for the most recent live or cached scan loaded into a pack's display pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolScanProvenance {
    pub pack_id: String,
    pub mode: RadarMode,
    pub days: u32,
    pub search_order: SearchOrder,
    pub include_long: bool,
    pub cache_key: String,
    pub fetched_at_unix: i64,
    pub from_cache: bool,
}

/// Classification of how the currently displayed center-pane pool relates to the active `RadarMode` & window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoolSourceKind {
    /// No cached videos exist in this discovery scope yet.
    EmptyNotScanned,
    /// Display pool matches a scan executed under the exact current `(mode, days, search_order, include_long, seeds)`.
    ExactModeScan {
        mode: RadarMode,
        days: u32,
        search_order: SearchOrder,
        include_long: bool,
        from_cache: bool,
        fetched_at_unix: Option<i64>,
    },
    /// Display pool contains locally filtered items from an earlier/merged scan (e.g. `90d` low-sub merged pool)
    /// rather than a dedicated live scan of the currently selected mode/window.
    MergedOrMismatchedPool {
        origin_mode: Option<RadarMode>,
        origin_days: Option<u32>,
        is_all_packs_union: bool,
    },
}

/// Synchronous 0ms snapshot of mode provenance, cache freshness, and pre-scan quota estimate for the center workbench.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveryModeContext {
    pub target_pack: NichePack,
    pub radar_mode: RadarMode,
    pub scan_params: ScanParams,
    pub expected_cache_key: String,
    pub exact_cache_fetched_at: Option<i64>,
    pub cache_ttl_secs: i64,
    pub pool_total_count: usize,
    pub visible_count: usize,
    pub pool_source: PoolSourceKind,
    pub quota_estimate: ScanQuotaEstimate,
    pub force_rescan_estimate: ScanQuotaEstimate,
}

fn format_cache_age_short(elapsed_secs: i64, locale: Locale) -> String {
    let clamped = elapsed_secs.max(0);
    if clamped < 60 {
        return locale.pick("just now", "刚刚").to_owned();
    }
    if clamped < 3_600 {
        let mins = clamped / 60;
        return match locale {
            Locale::En => format!("{mins}m ago"),
            Locale::ZhCn => format!("{mins}分钟前"),
        };
    }
    let hours = clamped / 3_600;
    match locale {
        Locale::En => format!("{hours}h ago"),
        Locale::ZhCn => format!("{hours}小时前"),
    }
}

impl DiscoveryModeContext {
    pub const fn is_exact_mode_loaded(&self) -> bool {
        matches!(self.pool_source, PoolSourceKind::ExactModeScan { .. })
    }

    pub fn format_window_tag(days: u32) -> String {
        if days <= 1 {
            "24h".to_owned()
        } else {
            format!("{days}d")
        }
    }

    /// Concise provenance badge label (`"90d 低粉合并池"` vs `"最新 7d 实扫结果"`).
    pub fn source_badge_label(&self, locale: Locale) -> String {
        match self.pool_source {
            PoolSourceKind::EmptyNotScanned => locale
                .pick("Pool Empty (Not Scanned)", "当前池为空（尚未实扫）")
                .to_owned(),
            PoolSourceKind::ExactModeScan { mode, days, .. } => {
                let w = Self::format_window_tag(days);
                match (mode, locale) {
                    (RadarMode::FreshBreakout, Locale::En) => format!("Latest {w} Live Scan"),
                    (RadarMode::FreshBreakout, Locale::ZhCn) => format!("最新 {w} 实扫结果"),
                    (RadarMode::Outlier, Locale::En) => format!("{w} Low-Sub Live Scan"),
                    (RadarMode::Outlier, Locale::ZhCn) => format!("{w} 低粉实扫结果"),
                }
            }
            PoolSourceKind::MergedOrMismatchedPool {
                origin_mode,
                origin_days,
                is_all_packs_union,
            } => {
                let orig_m = origin_mode.unwrap_or(RadarMode::Outlier);
                let orig_w = Self::format_window_tag(origin_days.unwrap_or(90));
                if is_all_packs_union {
                    match locale {
                        Locale::En => format!("All-Pack {orig_w} Low-Sub Merged Pool"),
                        Locale::ZhCn => format!("全赛道 {orig_w} 低粉合并池"),
                    }
                } else if orig_m == RadarMode::Outlier {
                    match locale {
                        Locale::En => format!("{orig_w} Low-Sub Merged Pool"),
                        Locale::ZhCn => format!("{orig_w} 低粉合并池"),
                    }
                } else {
                    match locale {
                        Locale::En => format!("{orig_w} Fresh Merged Pool"),
                        Locale::ZhCn => format!("{orig_w} 爆款合并池"),
                    }
                }
            }
        }
    }

    /// Concise single-line cache freshness and active seed summary.
    pub fn freshness_summary(&self, now_unix: i64, locale: Locale) -> String {
        let seeds_note = match locale {
            Locale::En => format!(
                "{}/{} seeds",
                self.quota_estimate.enabled_seed_count, self.quota_estimate.total_seed_count
            ),
            Locale::ZhCn => format!(
                "{}/{} 词",
                self.quota_estimate.enabled_seed_count, self.quota_estimate.total_seed_count
            ),
        };

        match self.pool_source {
            PoolSourceKind::ExactModeScan {
                fetched_at_unix, ..
            } => {
                let age = fetched_at_unix.map_or_else(
                    || locale.pick("just now", "刚刚").to_owned(),
                    |ts| format_cache_age_short(now_unix.saturating_sub(ts), locale),
                );
                match locale {
                    Locale::En => format!("Cache fresh ({age}) · {seeds_note}"),
                    Locale::ZhCn => format!("缓存新鲜 ({age}) · {seeds_note}"),
                }
            }
            PoolSourceKind::MergedOrMismatchedPool { .. } => {
                if let Some(ts) = self.exact_cache_fetched_at {
                    let age = format_cache_age_short(now_unix.saturating_sub(ts), locale);
                    match locale {
                        Locale::En => format!("Cached {age} · click to load ({seeds_note})"),
                        Locale::ZhCn => format!("已有缓存 ({age}) · 点击加载 ({seeds_note})"),
                    }
                } else {
                    let win = Self::format_window_tag(self.scan_params.days);
                    match locale {
                        Locale::En => format!(
                            "Local filter only · not scanned for {} {win} ({seeds_note})",
                            self.radar_mode.label(locale)
                        ),
                        Locale::ZhCn => format!(
                            "仅本地过滤 · 未按 {} {win} 实扫 ({seeds_note})",
                            self.radar_mode.label(locale)
                        ),
                    }
                }
            }
            PoolSourceKind::EmptyNotScanned => {
                if let Some(ts) = self.exact_cache_fetched_at {
                    let age = format_cache_age_short(now_unix.saturating_sub(ts), locale);
                    match locale {
                        Locale::En => format!("Cache ready ({age}) · {seeds_note}"),
                        Locale::ZhCn => format!("本地缓存就绪 ({age}) · {seeds_note}"),
                    }
                } else {
                    match locale {
                        Locale::En => format!(
                            "{seeds_note} · {}",
                            self.scan_params.search_order.label(locale)
                        ),
                        Locale::ZhCn => format!(
                            "启用 {seeds_note} · {}",
                            self.scan_params.search_order.label(locale)
                        ),
                    }
                }
            }
        }
    }

    /// Action button label for `btn-context-scan-mode`.
    pub fn action_button_label(&self, compact: bool, locale: Locale) -> String {
        if compact {
            if self.is_exact_mode_loaded() {
                return locale.pick("Rescan", "强制重扫").to_owned();
            }
            if self.exact_cache_fetched_at.is_some() {
                return locale.pick("Load Cache", "加载缓存").to_owned();
            }
            return locale.pick("Live Scan", "立即实扫").to_owned();
        }

        let win = Self::format_window_tag(self.scan_params.days);
        if self.is_exact_mode_loaded() {
            return match locale {
                Locale::En => format!("Rescan {win} Live"),
                Locale::ZhCn => format!("强制重扫 {win}"),
            };
        }
        if self.exact_cache_fetched_at.is_some() {
            return match locale {
                Locale::En => format!("Load {win} Cache (0 pts)"),
                Locale::ZhCn => format!("加载 {win} 缓存 (0点)"),
            };
        }
        match locale {
            Locale::En => format!("Scan {} {win}", self.radar_mode.label(locale)),
            Locale::ZhCn => "按当前模式/窗口实扫".to_owned(),
        }
    }
}

/// Active banner metadata when the user pastes a direct YouTube video URL/ID or `@handle` into `Cmd+K`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectInspectBanner {
    Video {
        video_id: SharedString,
        title: SharedString,
    },
    Channel {
        channel_id: SharedString,
        channel_title: SharedString,
        channel_handle: SharedString,
        channel_url: SharedString,
        subs: u64,
        median_views: u64,
        upload_count: usize,
    },
}

#[derive(Clone, Debug)]
pub enum StoreEvent {
    NavChanged(NavTarget),
    ViewModeChanged(RadarViewMode),
    PacksUpdated,
    FiltersSynced,
    FiltersReset,
    ScanStateChanged {
        scanning: bool,
        progress_label: SharedString,
    },
    OutliersUpdated,
    VideoSelected(Option<Arc<VideoOutlier>>),
    OpenInspectorRequested,
    MaterialsLoaded {
        video_id: SharedString,
    },
    ForensicsLoaded {
        video_id: SharedString,
    },
    StudyNoteUpdated {
        video_id: SharedString,
    },
    CreatorLabUpdated,
    RecentLookupsUpdated,
    QuotaUpdated(QuotaStatus),
    LocaleChanged(Locale),
    ThemeChanged(ThemeMode),
    SettingsUpdated,
    CachesCleared,
    ExportCompleted {
        path: std::path::PathBuf,
        count: usize,
        format: ExportFormat,
    },
    CompareSelectionChanged,
    CompareBriefExported {
        path: std::path::PathBuf,
        video_count: usize,
        format_label: SharedString,
    },
    SourceDossierExported {
        path: std::path::PathBuf,
        video_count: usize,
        format_label: SharedString,
    },
    SwipeAtomsUpdated,
    SwipeAtomsExported {
        path: std::path::PathBuf,
        count: usize,
        format_label: SharedString,
    },
    Notify {
        kind: NotificationType,
        message: SharedString,
    },
}

struct ColdStartPayload {
    has_api_key: bool,
    packs: Vec<NichePack>,
    quota: QuotaStatus,
    all_outliers: Vec<Arc<VideoOutlier>>,
    bookmarked: Vec<Arc<VideoOutlier>>,
    watchlist: Vec<WatchedChannel>,
    study_notes: HashMap<String, VideoStudyNote>,
    creator_profiles: Vec<ChannelDnaProfile>,
    recent_lookups: Vec<RecentLookup>,
    swipe_atoms: Vec<SwipeAtom>,
    pack_scan_snapshots: HashMap<String, i64>,
}

enum CreatorLabJobOutcome {
    Loaded {
        profile: Box<ChannelDnaProfile>,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

enum WatchlistRefreshOutcome {
    Loaded {
        result: WatchlistRefreshResult,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

enum WatchlistImportResolveOutcome {
    Resolved {
        result: BatchResolveChannelsResult,
        quota: QuotaStatus,
    },
    MissingApiKey,
}

enum DirectVideoOutcome {
    Loaded {
        outlier: Arc<VideoOutlier>,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

enum DirectChannelOutcome {
    Loaded {
        result: ChannelScoutResult,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

enum ScanOutcome {
    Loaded {
        outliers: Vec<Arc<VideoOutlier>>,
        quota: QuotaStatus,
        from_cache: bool,
        cache_pack_key: String,
        fetched_at_unix: i64,
        params: ScanParams,
    },
    MissingApiKey,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CommentsLoadState {
    #[default]
    NotLoaded,
    Loading,
    Loaded {
        from_cache: bool,
    },
    DisabledByCreator,
    MissingApiKey,
    Failed(SharedString),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TranscriptLoadState {
    #[default]
    NotLoaded,
    Extracting,
    Loaded {
        from_cache: bool,
    },
    Unavailable {
        reason: SharedString,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ForensicsLoadState {
    #[default]
    NotLoaded,
    Loading,
    Loaded {
        from_cache: bool,
        has_heatmap: bool,
    },
    Degraded {
        reason: SharedString,
    },
}

enum HotCommentsJobOutcome {
    Loaded {
        comments: Vec<HotComment>,
        quota: QuotaStatus,
        from_cache: bool,
    },
    DisabledByCreator,
    MissingApiKey,
}

enum ForensicsJobOutcome {
    Loaded {
        forensics: Box<VideoForensicsExt>,
        from_cache: bool,
    },
    Degraded {
        offline_forensics: Box<VideoForensicsExt>,
        reason: String,
    },
}

enum TranscriptJobOutcome {
    Loaded {
        segments: Vec<TranscriptSegment>,
        from_cache: bool,
        forensics: Option<ForensicsJobOutcome>,
    },
    Unavailable {
        reason: String,
        forensics: Option<ForensicsJobOutcome>,
    },
}

pub struct AppStore {
    pub paths: AppPaths,
    pub settings: AppSettings,
    pub locale: Locale,
    pub theme_mode: ThemeMode,
    pub proxy_uri: SharedString,
    pub has_api_key: bool,
    pub search_lang: SharedString,
    pub active_nav: NavTarget,
    pub active_pack_id: SharedString,
    pub active_custom_query: Option<SharedString>,
    pub active_direct_banner: Option<DirectInspectBanner>,
    pub packs: Arc<[NichePack]>,
    pub radar_mode: RadarMode,
    pub radar_view_mode: RadarViewMode,
    pub filters: FilterSpec,
    outlier_mode_filters: FilterSpec,
    fresh_mode_filters: FilterSpec,
    pub pack_scan_snapshots: HashMap<String, i64>,
    pub pool_provenance_by_pack: HashMap<String, PoolScanProvenance>,
    all_cached_outliers: Vec<Arc<VideoOutlier>>,
    current_pack_outliers: Vec<Arc<VideoOutlier>>,
    pub bookmarked_outliers: Vec<Arc<VideoOutlier>>,
    pub watched_channels: Vec<WatchedChannel>,
    pub study_notes: HashMap<String, VideoStudyNote>,
    pub saved_status_filter: Option<StudyWorkflowStatus>,
    pub study_notes_revision: u64,
    pub channel_dna_profiles: HashMap<String, Arc<ChannelDnaProfile>>,
    pub self_channel_id: Option<String>,
    pub active_creator_channel_id: Option<SharedString>,
    pub creator_lab_loading: bool,
    pub creator_lab_status: SharedString,
    pub recent_lookups: Vec<RecentLookup>,
    pub watchlist_window_days: Option<u32>,
    pub watchlist_sort: SortBy,
    pub watchlist_group_filter: Option<String>,
    pub watchlist_duration_mode: WatchlistDurationMode,
    pub watchlist_refreshing: bool,
    pub watchlist_rss_refreshing: bool,
    pub watchlist_importing: bool,
    pub last_watchlist_export_path: Option<std::path::PathBuf>,
    pub pack_hit_counts: HashMap<String, usize>,
    /// Filtered & sorted O(1)-cloneable snapshot read directly by 120Hz `RadarGridView::render()`.
    pub visible_outliers: Vector<Arc<VideoOutlier>>,
    pub visible_channel_count: usize,
    pub last_source_was_cache: bool,
    pub selected_video: Option<Arc<VideoOutlier>>,
    pub active_materials: Option<Arc<TeardownMaterials>>,
    pub active_forensics: Option<Arc<VideoForensicsExt>>,
    pub comments_state: CommentsLoadState,
    pub transcript_state: TranscriptLoadState,
    pub forensics_state: ForensicsLoadState,
    pub materials_revision: u64,
    /// Bounded in-memory LRU cache of settled per-video teardown/forensics states so switching
    /// back and forth between inspected videos renders synchronously at 0ms with zero re-fetch.
    session_inspection_cache: HashMap<String, SessionInspectionSnapshot>,
    session_inspection_lru: VecDeque<String>,
    pub quota: QuotaStatus,
    pub last_export_path: Option<std::path::PathBuf>,
    pub compare_selected_ids: Vec<String>,
    pub last_compare_export_path: Option<std::path::PathBuf>,
    pub last_dossier_export_path: Option<std::path::PathBuf>,
    pub swipe_atoms: Vec<SwipeAtom>,
    pub last_swipe_export_path: Option<std::path::PathBuf>,
    swipe_id_seq: u64,
    pub scanning: bool,
    pub scan_progress_label: SharedString,
    /// Monotonic request token: discards stale background scan results when user switches packs quickly.
    scan_generation: u64,
    /// Monotonic request token: discards stale background comment/transcript fetches on rapid card clicks.
    materials_generation: u64,
    /// Monotonic request token: discards stale background Creator Lab fetches on rapid channel switches.
    creator_lab_generation: u64,
    /// Monotonic counter incremented on custom pack CRUD so cold-start hydration never clobbers newer edits.
    packs_mutation_epoch: u64,
    /// Enabled in desktop runtime; disabled in synthetic headless unit tests so fake video IDs never dial YouTube.
    auto_network_fetch: bool,
}

impl EventEmitter<StoreEvent> for AppStore {}

#[derive(Clone)]
pub struct GlobalStore {
    entity: Entity<AppStore>,
}

impl Global for GlobalStore {}

impl GlobalStore {
    pub fn new(entity: Entity<AppStore>) -> Self {
        Self { entity }
    }

    pub fn get(cx: &App) -> Self {
        cx.global::<Self>().clone()
    }

    pub fn entity(&self) -> Entity<AppStore> {
        self.entity.clone()
    }

    pub fn read<'a>(&self, cx: &'a App) -> &'a AppStore {
        self.entity.read(cx)
    }

    pub fn update<R, C: AppContext>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut AppStore, &mut Context<AppStore>) -> R,
    ) -> R {
        self.entity.update(cx, f)
    }
}

impl AppStore {
    pub fn new(settings: AppSettings, cx: &mut Context<Self>) -> Self {
        Self::new_with_paths(settings, AppPaths::resolve(), cx)
    }

    pub fn new_with_paths(settings: AppSettings, paths: AppPaths, cx: &mut Context<Self>) -> Self {
        let locale = settings.locale;
        let theme_mode = theme_mode_from_pref(settings.theme);
        let proxy_uri: SharedString = settings.proxy_url.clone().into();
        let builtin = builtin_niche_packs();

        let store = Self {
            paths: paths.clone(),
            settings,
            locale,
            theme_mode,
            proxy_uri,
            has_api_key: false,
            search_lang: SharedString::new_static("en"),
            active_nav: NavTarget::AllOutliers,
            active_pack_id: SharedString::new_static(PACK_INDIE_SAAS),
            active_custom_query: None,
            active_direct_banner: None,
            packs: Arc::from(builtin),
            radar_mode: RadarMode::Outlier,
            radar_view_mode: RadarViewMode::Grid,
            filters: FilterSpec::default(),
            outlier_mode_filters: FilterSpec::default(),
            fresh_mode_filters: RadarMode::FreshBreakout.default_filter_spec(),
            pack_scan_snapshots: HashMap::new(),
            pool_provenance_by_pack: HashMap::new(),
            all_cached_outliers: Vec::new(),
            current_pack_outliers: Vec::new(),
            bookmarked_outliers: Vec::new(),
            watched_channels: Vec::new(),
            study_notes: HashMap::new(),
            saved_status_filter: None,
            study_notes_revision: 0,
            channel_dna_profiles: HashMap::new(),
            self_channel_id: None,
            active_creator_channel_id: None,
            creator_lab_loading: false,
            creator_lab_status: SharedString::default(),
            recent_lookups: Vec::new(),
            watchlist_window_days: None,
            watchlist_sort: SortBy::ViewsPerDay,
            watchlist_group_filter: None,
            watchlist_duration_mode: WatchlistDurationMode::LongformOnly,
            watchlist_refreshing: false,
            watchlist_rss_refreshing: false,
            watchlist_importing: false,
            last_watchlist_export_path: None,
            pack_hit_counts: HashMap::new(),
            visible_outliers: Vector::new(),
            visible_channel_count: 0,
            last_source_was_cache: false,
            selected_video: None,
            active_materials: None,
            active_forensics: None,
            comments_state: CommentsLoadState::NotLoaded,
            transcript_state: TranscriptLoadState::NotLoaded,
            forensics_state: ForensicsLoadState::NotLoaded,
            materials_revision: 0,
            session_inspection_cache: HashMap::with_capacity(MAX_SESSION_INSPECTION_CACHE),
            session_inspection_lru: VecDeque::with_capacity(MAX_SESSION_INSPECTION_CACHE),
            quota: QuotaStatus::default(),
            last_export_path: None,
            compare_selected_ids: Vec::new(),
            last_compare_export_path: None,
            last_dossier_export_path: None,
            swipe_atoms: Vec::new(),
            last_swipe_export_path: None,
            swipe_id_seq: 0,
            scanning: false,
            scan_progress_label: SharedString::default(),
            scan_generation: 0,
            materials_generation: 0,
            creator_lab_generation: 0,
            packs_mutation_epoch: 0,
            auto_network_fetch: true,
        };

        Self::spawn_initial_hydration(paths, cx);
        store
    }

    pub fn set_auto_network_fetch(&mut self, enabled: bool) {
        self.auto_network_fetch = enabled;
    }

    pub fn total_cached_count(&self) -> usize {
        self.all_cached_outliers.len()
    }

    pub fn saved_bookmarks_count(&self) -> usize {
        self.bookmarked_outliers.len()
    }

    pub fn watchlist_count(&self) -> usize {
        self.watched_channels.len()
    }

    pub fn recent_lookups_count(&self) -> usize {
        self.recent_lookups.len()
    }

    pub fn swipe_atoms_count(&self) -> usize {
        self.swipe_atoms.len()
    }

    pub fn next_swipe_atom_id(
        &mut self,
        kind: SwipeAtomKind,
        source_video_id: Option<&str>,
    ) -> String {
        self.swipe_id_seq = self.swipe_id_seq.wrapping_add(1);
        generate_swipe_atom_id(
            kind,
            source_video_id,
            Utc::now().timestamp(),
            self.swipe_id_seq,
        )
    }

    pub fn seed_test_swipe_atoms(&mut self, atoms: Vec<SwipeAtom>, cx: &mut Context<Self>) {
        self.swipe_atoms = atoms;
        self.swipe_atoms.sort_by(|a, b| {
            b.created_at_unix
                .cmp(&a.created_at_unix)
                .then_with(|| a.id.cmp(&b.id))
        });
        cx.emit(StoreEvent::SwipeAtomsUpdated);
        cx.notify();
    }

    pub fn active_creator_profile(&self) -> Option<Arc<ChannelDnaProfile>> {
        let cid = self.active_creator_channel_id.as_deref()?;
        if cid.is_empty() {
            return None;
        }
        self.channel_dna_profiles.get(cid).cloned()
    }

    pub fn self_channel_profile(&self) -> Option<Arc<ChannelDnaProfile>> {
        let cid = self.self_channel_id.as_deref()?;
        self.channel_dna_profiles.get(cid).cloned()
    }

    pub fn my_channel_badge_label(&self) -> Option<SharedString> {
        if let Some(prof) = self.self_channel_profile() {
            if prof.channel_handle.starts_with('@') {
                return Some(prof.channel_handle.clone().into());
            }
            return Some(format_compact_views(prof.subs).into());
        }
        let handle = self.settings.my_channel_handle.trim();
        if !handle.is_empty() {
            return Some(handle.to_owned().into());
        }
        None
    }

    /// Seeds a synthetic Creator Lab `ChannelDnaProfile` for headless UI & unit tests (network disabled).
    pub fn seed_test_creator_profile(
        &mut self,
        profile: ChannelDnaProfile,
        open_in_lab: bool,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        let cid = profile.channel_id.clone();
        if profile.is_self_channel {
            for existing in self.channel_dna_profiles.values_mut() {
                if existing.is_self_channel && existing.channel_id != cid {
                    Arc::make_mut(existing).is_self_channel = false;
                }
            }
            self.self_channel_id = Some(cid.clone());
            self.settings
                .my_channel_handle
                .clone_from(&profile.channel_handle);
        }
        let upload_arcs: Vec<Arc<VideoOutlier>> = profile
            .recent_uploads
            .iter()
            .cloned()
            .map(Arc::new)
            .collect();
        self.merge_scanned_outliers(&upload_arcs);
        self.channel_dna_profiles
            .insert(cid.clone(), Arc::new(profile));
        if open_in_lab {
            let shared_cid: SharedString = cid.into();
            self.active_creator_channel_id = Some(shared_cid.clone());
            self.active_nav = NavTarget::CreatorLab(shared_cid);
            cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        }
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Seeds synthetic recent `Cmd+K` lookups for headless UI & unit tests.
    pub fn seed_test_recent_lookups(&mut self, entries: Vec<RecentLookup>, cx: &mut Context<Self>) {
        self.auto_network_fetch = false;
        self.recent_lookups = entries;
        cx.emit(StoreEvent::RecentLookupsUpdated);
        cx.notify();
    }

    pub fn study_note_for(&self, video_id: &str) -> Option<&VideoStudyNote> {
        self.study_notes.get(video_id)
    }

    pub fn workflow_status_for(&self, video_id: &str) -> StudyWorkflowStatus {
        self.study_notes
            .get(video_id)
            .map_or(StudyWorkflowStatus::ToStudy, |n| n.workflow_status)
    }

    /// Returns `(total, to_study, adaptable, produced)` counts across all bookmarked videos.
    pub fn saved_status_counts(&self) -> (usize, usize, usize, usize) {
        let mut to_study = 0usize;
        let mut adaptable = 0usize;
        let mut produced = 0usize;
        for v in &self.bookmarked_outliers {
            match self.workflow_status_for(&v.video_id) {
                StudyWorkflowStatus::ToStudy => to_study += 1,
                StudyWorkflowStatus::Adaptable => adaptable += 1,
                StudyWorkflowStatus::Produced => produced += 1,
            }
        }
        (
            self.bookmarked_outliers.len(),
            to_study,
            adaptable,
            produced,
        )
    }

    pub fn pack_hit_count(&self, pack_id: &str) -> usize {
        self.pack_hit_counts.get(pack_id).copied().unwrap_or(0)
    }

    pub fn is_channel_watched(&self, channel_id: &str) -> bool {
        self.is_channel_or_handle_watched(channel_id, "")
    }

    pub fn is_channel_or_handle_watched(&self, channel_id: &str, channel_handle: &str) -> bool {
        self.watched_channels
            .iter()
            .any(|ch| ch.matches_id_or_handle(channel_id, channel_handle))
    }

    pub fn active_pack(&self) -> Option<NichePack> {
        self.packs
            .iter()
            .find(|p| p.id == self.active_pack_id.as_ref())
            .cloned()
    }

    /// Seeds synthetic outlier fixtures into `AppStore` with background network dialing disabled
    /// (used by both unit tests and `tests/headless_ui_suite.rs` integration tests).
    pub fn seed_test_outliers(&mut self, outliers: &[Arc<VideoOutlier>], cx: &mut Context<Self>) {
        self.auto_network_fetch = false;
        self.merge_scanned_outliers(outliers);
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        let next = self.visible_outliers.front().cloned();
        self.apply_selected_video(next, cx);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Seeds synthetic teardown materials (comments + transcript) into `AppStore` for unit and headless UI tests.
    pub fn seed_test_materials(
        &mut self,
        video_id: &str,
        comments: Option<Vec<HotComment>>,
        transcript: Option<Vec<TranscriptSegment>>,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        self.comments_state = if comments.is_some() {
            CommentsLoadState::Loaded { from_cache: true }
        } else {
            CommentsLoadState::NotLoaded
        };
        self.transcript_state = match &transcript {
            Some(segs) if !segs.is_empty() => TranscriptLoadState::Loaded { from_cache: true },
            Some(_) => TranscriptLoadState::Unavailable {
                reason: "No public captions on video".into(),
            },
            None => TranscriptLoadState::NotLoaded,
        };
        self.active_materials = Some(Arc::new(TeardownMaterials {
            video_id: video_id.to_owned(),
            comments: comments.unwrap_or_default(),
            transcript: transcript.unwrap_or_default(),
            fetched_at_unix: Utc::now().timestamp(),
        }));
        self.materials_revision = self.materials_revision.wrapping_add(1);
        self.cache_active_inspection_snapshot();
        cx.emit(StoreEvent::MaterialsLoaded {
            video_id: video_id.to_owned().into(),
        });
        cx.notify();
    }

    /// Seeds synthetic Step 2.2 extended forensics (`Most Replayed`, Storyboard, SponsorBlock,
    /// `PacingTelemetry`, production hints) into `AppStore` for unit and headless UI tests.
    pub fn seed_test_forensics(
        &mut self,
        forensics: VideoForensicsExt,
        from_cache: bool,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        let vid = forensics.video_id.clone();
        self.forensics_state = ForensicsLoadState::Loaded {
            from_cache,
            has_heatmap: forensics.heatmap.is_some(),
        };
        self.active_forensics = Some(Arc::new(forensics));
        self.materials_revision = self.materials_revision.wrapping_add(1);
        self.cache_active_inspection_snapshot();
        cx.emit(StoreEvent::ForensicsLoaded {
            video_id: vid.into(),
        });
        cx.notify();
    }

    /// Seeds a gracefully degraded Step 2.2 forensics state (e.g. network 429 or watch HTML error)
    /// while preserving any offline local signals (`PacingTelemetry`, chapters, production hints).
    pub fn seed_test_forensics_degraded(
        &mut self,
        offline_forensics: Option<VideoForensicsExt>,
        reason: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        let vid = offline_forensics
            .as_ref()
            .map(|f| f.video_id.clone())
            .or_else(|| self.selected_video.as_ref().map(|v| v.video_id.clone()))
            .unwrap_or_default();
        self.forensics_state = ForensicsLoadState::Degraded {
            reason: reason.into(),
        };
        self.active_forensics = offline_forensics.map(Arc::new);
        self.materials_revision = self.materials_revision.wrapping_add(1);
        cx.emit(StoreEvent::ForensicsLoaded {
            video_id: vid.into(),
        });
        cx.notify();
    }

    pub const fn is_auto_network_fetch_enabled(&self) -> bool {
        self.auto_network_fetch
    }

    fn cache_active_inspection_snapshot(&mut self) {
        let Some(video_id) = self.selected_video.as_ref().map(|v| v.video_id.clone()) else {
            return;
        };
        let has_settled_comments = matches!(
            self.comments_state,
            CommentsLoadState::Loaded { .. } | CommentsLoadState::DisabledByCreator
        );
        let has_settled_transcript = matches!(
            self.transcript_state,
            TranscriptLoadState::Loaded { .. } | TranscriptLoadState::Unavailable { .. }
        );
        let has_settled_forensics =
            matches!(self.forensics_state, ForensicsLoadState::Loaded { .. });
        if !has_settled_comments && !has_settled_transcript && !has_settled_forensics {
            return;
        }

        // Only snapshot settled states (never freeze transient Loading/Extracting states).
        let comments_state = match &self.comments_state {
            CommentsLoadState::Loaded { .. } => CommentsLoadState::Loaded { from_cache: true },
            CommentsLoadState::DisabledByCreator => CommentsLoadState::DisabledByCreator,
            _ => CommentsLoadState::NotLoaded,
        };
        let transcript_state = match &self.transcript_state {
            TranscriptLoadState::Loaded { .. } => TranscriptLoadState::Loaded { from_cache: true },
            TranscriptLoadState::Unavailable { reason } => TranscriptLoadState::Unavailable {
                reason: reason.clone(),
            },
            _ => TranscriptLoadState::NotLoaded,
        };
        let forensics_state = match &self.forensics_state {
            ForensicsLoadState::Loaded { has_heatmap, .. } => ForensicsLoadState::Loaded {
                from_cache: true,
                has_heatmap: *has_heatmap,
            },
            _ => ForensicsLoadState::NotLoaded,
        };

        let materials = self
            .active_materials
            .as_ref()
            .filter(|m| m.video_id == video_id)
            .cloned();
        let forensics = self
            .active_forensics
            .as_ref()
            .filter(|f| f.video_id == video_id)
            .cloned();

        self.session_inspection_cache.insert(
            video_id.clone(),
            SessionInspectionSnapshot {
                materials,
                forensics,
                comments_state,
                transcript_state,
                forensics_state,
            },
        );
        self.session_inspection_lru.retain(|k| k != &video_id);
        self.session_inspection_lru.push_back(video_id);
        while self.session_inspection_lru.len() > MAX_SESSION_INSPECTION_CACHE {
            if let Some(evicted) = self.session_inspection_lru.pop_front() {
                self.session_inspection_cache.remove(&evicted);
            }
        }
    }

    fn spawn_initial_hydration(paths: AppPaths, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { load_cold_start_state(&paths) })
                .await;

            let _ = this.update(cx, |store, cx| match loaded {
                Ok(payload) => {
                    store.has_api_key = payload.has_api_key;
                    if store.packs_mutation_epoch == 0 && !payload.packs.is_empty() {
                        store.packs = Arc::from(payload.packs);
                        cx.emit(StoreEvent::PacksUpdated);
                    }
                    store.quota = payload.quota.clone();
                    if store.pack_scan_snapshots.is_empty()
                        && !payload.pack_scan_snapshots.is_empty()
                    {
                        store.pack_scan_snapshots = payload.pack_scan_snapshots;
                    }
                    if store.all_cached_outliers.is_empty() {
                        store.all_cached_outliers = payload.all_outliers;
                    }
                    if store.bookmarked_outliers.is_empty() {
                        store.bookmarked_outliers = payload.bookmarked;
                    }
                    if store.watched_channels.is_empty() {
                        store.watched_channels = payload.watchlist;
                    }
                    if store.recent_lookups.is_empty() && !payload.recent_lookups.is_empty() {
                        store.recent_lookups = payload.recent_lookups;
                        cx.emit(StoreEvent::RecentLookupsUpdated);
                    }
                    if store.swipe_atoms.is_empty() && !payload.swipe_atoms.is_empty() {
                        store.swipe_atoms = payload.swipe_atoms;
                        cx.emit(StoreEvent::SwipeAtomsUpdated);
                    }
                    let mut hydrated_profiles = false;
                    for prof in payload.creator_profiles {
                        if prof.is_self_channel && store.self_channel_id.is_none() {
                            store.self_channel_id = Some(prof.channel_id.clone());
                        }
                        store
                            .channel_dna_profiles
                            .entry(prof.channel_id.clone())
                            .or_insert_with(|| {
                                hydrated_profiles = true;
                                Arc::new(prof)
                            });
                    }
                    if hydrated_profiles {
                        cx.emit(StoreEvent::CreatorLabUpdated);
                    }
                    let mut hydrated_notes = false;
                    for (vid, note) in payload.study_notes {
                        store.study_notes.entry(vid).or_insert_with(|| {
                            hydrated_notes = true;
                            note
                        });
                    }
                    if hydrated_notes {
                        store.study_notes_revision = store.study_notes_revision.wrapping_add(1);
                        if let Some(ref sel) = store.selected_video {
                            cx.emit(StoreEvent::StudyNoteUpdated {
                                video_id: sel.video_id.clone().into(),
                            });
                        }
                    }
                    store.last_source_was_cache = !store.all_cached_outliers.is_empty();
                    store.recompute_pack_counts();
                    store.recompute_visible_snapshot();
                    cx.emit(StoreEvent::QuotaUpdated(payload.quota));
                    cx.emit(StoreEvent::OutliersUpdated);
                    if store.selected_video.is_none() {
                        let first = store.visible_outliers.front().cloned();
                        store.apply_selected_video(first, cx);
                    }
                    cx.notify();
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Cold-start storage hydration encountered error");
                }
            });
        })
        .detach();
    }

    /// Left sidebar DISCOVER navigation (`All Outliers` / `Saved Bookmarks` / `Channel Watchlist`).
    pub fn select_discover_nav(&mut self, nav: NavTarget, cx: &mut Context<Self>) {
        if matches!(nav, NavTarget::AllOutliers) {
            self.active_custom_query = None;
            self.active_direct_banner = None;
        }
        self.active_nav = nav.clone();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::NavChanged(nav));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Left sidebar Niche Pack click: switch active pack immediately from local pool without auto-triggering a live scan.
    /// Users explicitly trigger scanning via `Scout Active Pack`, right-click `Scout This Pack`, or `Cmd+R`.
    pub fn filters_for_mode(&self, mode: RadarMode) -> &FilterSpec {
        match mode {
            RadarMode::Outlier => &self.outlier_mode_filters,
            RadarMode::FreshBreakout => &self.fresh_mode_filters,
        }
    }

    pub fn set_radar_view_mode(&mut self, next_view: RadarViewMode, cx: &mut Context<Self>) {
        if self.radar_view_mode == next_view {
            return;
        }
        self.radar_view_mode = next_view;
        cx.emit(StoreEvent::ViewModeChanged(next_view));
        cx.notify();
    }

    /// Returns the Unix timestamp of a valid non-expired `pack_outliers:*` snapshot in SQLite
    /// for `(pack, mode, filters, lang_override)`, or `None` if uncached/expired.
    pub fn fresh_pack_scan_cache_timestamp(
        &self,
        pack: &NichePack,
        mode: RadarMode,
        filters: &FilterSpec,
        lang_override: &str,
    ) -> Option<i64> {
        let norm_lang = lang_override.trim().to_ascii_lowercase();
        let effective_lang = if norm_lang.is_empty() {
            pack.default_lang.as_str()
        } else {
            norm_lang.as_str()
        };
        let params = ScanParams::for_pack_with_mode(pack, mode, filters, effective_lang);
        let key = params.pack_scan_cache_key(pack, mode, effective_lang);
        let ttl = params.pack_scan_cache_ttl_secs();
        let now_unix = Utc::now().timestamp();
        self.pack_scan_snapshots
            .get(&key)
            .copied()
            .filter(|&fetched_at| now_unix.saturating_sub(fetched_at) <= ttl)
    }

    pub fn has_fresh_pack_scan_cache(
        &self,
        pack: &NichePack,
        mode: RadarMode,
        filters: &FilterSpec,
        lang_override: &str,
    ) -> bool {
        self.fresh_pack_scan_cache_timestamp(pack, mode, filters, lang_override)
            .is_some()
    }

    /// Computes a real-time [`ScanQuotaEstimate`] for `(pack, mode, filters, lang_override)`
    /// factoring in enabled vs paused seed phrases, `include_long`, local SQLite cache hit,
    /// Top-45 channel guardrail, and today's remaining Pacific Time daily quota.
    pub fn estimate_scan_quota_for_pack(
        &self,
        pack: &NichePack,
        mode: RadarMode,
        filters: &FilterSpec,
        lang_override: &str,
    ) -> ScanQuotaEstimate {
        let norm_lang = lang_override.trim().to_ascii_lowercase();
        let effective_lang = if norm_lang.is_empty() {
            pack.default_lang.as_str()
        } else {
            norm_lang.as_str()
        };
        let params = ScanParams::for_pack_with_mode(pack, mode, filters, effective_lang);
        let cache_hit = self
            .fresh_pack_scan_cache_timestamp(pack, mode, filters, effective_lang)
            .is_some();
        estimate_pack_scan_quota(pack, mode, &params, cache_hit, &self.quota)
    }

    /// Seeds a synthetic `pack_outliers:*` snapshot timestamp and optional pool provenance
    /// for deterministic headless UI testing (with network dialing disabled).
    pub fn seed_test_pack_scan_snapshot(
        &mut self,
        cache_key: impl Into<String>,
        fetched_at_unix: i64,
        provenance: Option<PoolScanProvenance>,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        self.pack_scan_snapshots
            .insert(cache_key.into(), fetched_at_unix);
        if let Some(prov) = provenance {
            self.pool_provenance_by_pack
                .insert(prov.pack_id.clone(), prov);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Computes the synchronous 0ms mode-provenance, cache-freshness, and pre-scan quota context
    /// for the center discovery workbench (`AllOutliers` / `NichePack`, excluding direct-URL,
    /// `SavedBookmarks`, and `ChannelWatchlist` views).
    pub fn active_discovery_context(&self) -> Option<DiscoveryModeContext> {
        let (target_pack, is_all_packs_union) = match &self.active_nav {
            NavTarget::NichePack(pid) => {
                let pack = self.packs.iter().find(|p| p.id == pid.as_ref())?.clone();
                (pack, false)
            }
            NavTarget::AllOutliers => {
                if self.active_direct_banner.is_some() {
                    return None;
                }
                if let Some(ref kw) = self.active_custom_query {
                    let adhoc = NichePack {
                        id: format!("custom:{}", kw.to_ascii_lowercase()),
                        name_en: format!("Search: {kw}"),
                        name_zh: format!("突击搜索: {kw}"),
                        icon: "Search".to_owned(),
                        queries: vec![kw.to_string()],
                        disabled_queries: Vec::new(),
                        default_lang: self.search_lang.to_string(),
                        default_max_subs: self.filters.max_subs,
                        is_builtin: false,
                        sort_order: 999,
                    };
                    (adhoc, false)
                } else {
                    (self.active_pack()?, true)
                }
            }
            NavTarget::SavedBookmarks
            | NavTarget::ChannelWatchlist
            | NavTarget::CreatorLab(_)
            | NavTarget::RecentLookups
            | NavTarget::SwipeLibrary => return None,
        };

        let norm_lang = self.search_lang.trim().to_ascii_lowercase();
        let effective_lang = if norm_lang.is_empty() {
            target_pack.default_lang.as_str()
        } else {
            norm_lang.as_str()
        };
        let scan_params = ScanParams::for_pack_with_mode(
            &target_pack,
            self.radar_mode,
            &self.filters,
            effective_lang,
        );
        let expected_cache_key =
            scan_params.pack_scan_cache_key(&target_pack, self.radar_mode, effective_lang);
        let cache_ttl_secs = scan_params.pack_scan_cache_ttl_secs();
        let now_unix = Utc::now().timestamp();
        let exact_cache_fetched_at = self
            .pack_scan_snapshots
            .get(&expected_cache_key)
            .copied()
            .filter(|&ts| now_unix.saturating_sub(ts) <= cache_ttl_secs);

        let pool_total_count = if is_all_packs_union {
            self.all_cached_outliers.len()
        } else if !self.current_pack_outliers.is_empty()
            && self
                .current_pack_outliers
                .first()
                .is_some_and(|v| v.pack_id == target_pack.id)
        {
            self.current_pack_outliers.len()
        } else {
            self.all_cached_outliers
                .iter()
                .filter(|v| v.pack_id == target_pack.id)
                .count()
        };

        let pool_source = if is_all_packs_union {
            if pool_total_count == 0 {
                PoolSourceKind::EmptyNotScanned
            } else {
                PoolSourceKind::MergedOrMismatchedPool {
                    origin_mode: Some(RadarMode::Outlier),
                    origin_days: Some(90),
                    is_all_packs_union: true,
                }
            }
        } else if let Some(prov) = self.pool_provenance_by_pack.get(&target_pack.id)
            && prov.cache_key == expected_cache_key
        {
            PoolSourceKind::ExactModeScan {
                mode: prov.mode,
                days: prov.days,
                search_order: prov.search_order,
                include_long: prov.include_long,
                from_cache: prov.from_cache,
                fetched_at_unix: exact_cache_fetched_at.or(Some(prov.fetched_at_unix)),
            }
        } else if pool_total_count == 0 {
            PoolSourceKind::EmptyNotScanned
        } else {
            let prov = self.pool_provenance_by_pack.get(&target_pack.id);
            PoolSourceKind::MergedOrMismatchedPool {
                origin_mode: prov.map_or(Some(RadarMode::Outlier), |p| Some(p.mode)),
                origin_days: prov.map_or(Some(90), |p| Some(p.days)),
                is_all_packs_union: false,
            }
        };

        let quota_estimate = estimate_pack_scan_quota(
            &target_pack,
            self.radar_mode,
            &scan_params,
            exact_cache_fetched_at.is_some(),
            &self.quota,
        );
        let force_rescan_estimate = estimate_pack_scan_quota(
            &target_pack,
            self.radar_mode,
            &scan_params,
            false,
            &self.quota,
        );

        Some(DiscoveryModeContext {
            target_pack,
            radar_mode: self.radar_mode,
            scan_params,
            expected_cache_key,
            exact_cache_fetched_at,
            cache_ttl_secs,
            pool_total_count,
            visible_count: self.visible_outliers.len(),
            pool_source,
            quota_estimate,
            force_rescan_estimate,
        })
    }

    /// Switches between `RadarMode::Outlier` (low-subscriber anomalies) and
    /// `RadarMode::FreshBreakout` (short-window VPH surging hits) while keeping each mode's
    /// filter parameters completely isolated.
    pub fn set_radar_mode(&mut self, next_mode: RadarMode, cx: &mut Context<Self>) {
        if self.radar_mode == next_mode {
            return;
        }
        let shared_keyword = self.filters.keyword.clone();
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters = self.filters.clone(),
            RadarMode::FreshBreakout => self.fresh_mode_filters = self.filters.clone(),
        }
        self.radar_mode = next_mode;
        let mut next_filters = match next_mode {
            RadarMode::Outlier => self.outlier_mode_filters.clone(),
            RadarMode::FreshBreakout => self.fresh_mode_filters.clone(),
        };
        next_filters.keyword = shared_keyword;
        self.filters = next_filters;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::FiltersSynced);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn select_niche_pack(&mut self, pack_id: &SharedString, cx: &mut Context<Self>) {
        self.active_pack_id = pack_id.clone();
        self.active_custom_query = None;
        self.active_direct_banner = None;
        self.active_nav = NavTarget::NichePack(pack_id.clone());
        if let Some(pack) = self.active_pack() {
            let next_lang: SharedString = pack.default_lang.clone().into();
            let mut filters_changed = false;
            if self.search_lang != next_lang {
                self.search_lang = next_lang;
                filters_changed = true;
            }
            if self.radar_mode == RadarMode::Outlier
                && self.filters.max_subs != pack.default_max_subs
            {
                self.filters.max_subs = pack.default_max_subs;
                self.outlier_mode_filters.max_subs = pack.default_max_subs;
                filters_changed = true;
            }
            if filters_changed {
                cx.emit(StoreEvent::FiltersSynced);
            }
        }
        self.current_pack_outliers = self
            .all_cached_outliers
            .iter()
            .filter(|v| v.pack_id == pack_id.as_ref())
            .cloned()
            .collect();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Creates or updates a user-defined custom Niche Pack (`is_builtin = false`), updates the left sidebar
    /// immediately (`0ms`), and persists to SQLite `niche_packs` on `background_executor`.
    pub fn save_custom_niche_pack(
        &mut self,
        mut draft: NichePack,
        editing_existing_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<NichePack, SharedString> {
        let locale = self.locale;
        let raw_en = draft.name_en.trim().to_owned();
        let raw_zh = draft.name_zh.trim().to_owned();
        if raw_en.is_empty() && raw_zh.is_empty() {
            return Err(locale
                .pick(
                    "Please enter an English or Chinese Niche Pack name.",
                    "请输入英文或中文赛道包名称。",
                )
                .into());
        }

        let clean_queries: Vec<String> = draft
            .queries
            .iter()
            .map(|q| q.trim().to_owned())
            .filter(|q| !q.is_empty())
            .collect();
        if clean_queries.is_empty() {
            return Err(locale
                .pick(
                    "Please enter at least one seed search phrase (one per line).",
                    "请至少输入一条种子搜索句式（每行一条）。",
                )
                .into());
        }

        if contains_forbidden_emoji(&raw_en)
            || contains_forbidden_emoji(&raw_zh)
            || contains_forbidden_emoji(&draft.icon)
            || clean_queries.iter().any(|q| contains_forbidden_emoji(q))
            || draft
                .disabled_queries
                .iter()
                .any(|q| contains_forbidden_emoji(q))
        {
            return Err(locale
                .pick(
                    "Unicode Emoji is prohibited by Outspike's Zero-Emoji policy. Use pure Lucide icons and plain text.",
                    "严格执行 Zero-Emoji 规范：名称与种子句式中禁止包含 Emoji 表情符号。",
                )
                .into());
        }

        let name_en = if raw_en.is_empty() {
            raw_zh.clone()
        } else {
            raw_en
        };
        let name_zh = if raw_zh.is_empty() {
            name_en.clone()
        } else {
            raw_zh
        };

        let icon_trimmed = draft.icon.trim();
        let valid_icon = if CURATED_PACK_ICONS.contains(&icon_trimmed) {
            icon_trimmed.to_owned()
        } else {
            "Layers".to_owned()
        };

        let pack_id = if let Some(existing_id) = editing_existing_id {
            let trimmed_id = existing_id.trim();
            if self
                .packs
                .iter()
                .any(|p| p.id == trimmed_id && p.is_builtin)
            {
                return Err(locale
                    .pick(
                        "Built-in Niche Packs cannot be overwritten directly.",
                        "内置精选赛道包不可直接覆盖，请另存为自定义包。",
                    )
                    .into());
            }
            trimmed_id.to_owned()
        } else if !draft.id.trim().is_empty() && !self.packs.iter().any(|p| p.id == draft.id.trim())
        {
            draft.id.trim().to_owned()
        } else {
            let existing_ids: Vec<&str> = self.packs.iter().map(|p| p.id.as_str()).collect();
            generate_custom_pack_id(&name_en, &name_zh, &existing_ids)
        };

        let sort_order = self.packs.iter().find(|p| p.id == pack_id).map_or_else(
            || {
                let max_existing = self.packs.iter().map(|p| p.sort_order).max().unwrap_or(90);
                max_existing.max(90) + 10
            },
            |existing| existing.sort_order,
        );

        let clean_lang = {
            let l = draft.default_lang.trim().to_ascii_lowercase();
            if l.is_empty() { "en".to_owned() } else { l }
        };
        let clean_max_subs = if draft.default_max_subs == UNLIMITED_MAX_SUBS {
            UNLIMITED_MAX_SUBS
        } else {
            draft.default_max_subs.max(1_000)
        };
        let mut clean_disabled: Vec<String> = Vec::new();
        for raw_dis in &draft.disabled_queries {
            let dis = raw_dis.trim();
            if dis.is_empty() {
                continue;
            }
            if let Some(canonical) = clean_queries.iter().find(|q| q.eq_ignore_ascii_case(dis))
                && !clean_disabled
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(canonical))
            {
                clean_disabled.push(canonical.clone());
            }
        }

        draft = NichePack {
            id: pack_id.clone(),
            name_en,
            name_zh,
            icon: valid_icon,
            queries: clean_queries,
            disabled_queries: clean_disabled,
            default_lang: clean_lang.clone(),
            default_max_subs: clean_max_subs,
            is_builtin: false,
            sort_order,
        };

        let mut next_packs: Vec<NichePack> = self
            .packs
            .iter()
            .filter(|p| p.id != pack_id)
            .cloned()
            .collect();
        next_packs.push(draft.clone());
        next_packs.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.id.cmp(&b.id))
        });

        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(next_packs);

        let pid_shared: SharedString = pack_id.into();
        self.active_pack_id = pid_shared.clone();
        self.active_custom_query = None;
        self.active_nav = NavTarget::NichePack(pid_shared);
        self.search_lang = clean_lang.into();
        self.outlier_mode_filters.max_subs = clean_max_subs;
        if self.radar_mode == RadarMode::Outlier {
            self.filters.max_subs = clean_max_subs;
        }
        self.current_pack_outliers = self
            .all_cached_outliers
            .iter()
            .filter(|v| v.pack_id == draft.id)
            .cloned()
            .collect();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::FiltersSynced);
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();

        let paths = self.paths.clone();
        let persisted = draft.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = paths.ensure_dirs();
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = upsert_custom_niche_pack(&conn, &persisted);
                }
            })
            .detach();

        Ok(draft)
    }

    /// Deletes a user-created custom Niche Pack (`is_builtin = false`) from memory and SQLite `niche_packs`.
    pub fn delete_custom_niche_pack(
        &mut self,
        pack_id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        let locale = self.locale;
        let Some(existing) = self.packs.iter().find(|p| p.id == pack_id).cloned() else {
            return Err(locale
                .pick("Custom Niche Pack not found.", "未找到该自定义赛道包。")
                .into());
        };
        if existing.is_builtin {
            return Err(locale
                .pick(
                    "Built-in Niche Packs cannot be deleted.",
                    "内置精选赛道包不可删除。",
                )
                .into());
        }

        let next_packs: Vec<NichePack> = self
            .packs
            .iter()
            .filter(|p| p.id != pack_id)
            .cloned()
            .collect();
        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(next_packs);

        if self.active_pack_id.as_ref() == pack_id {
            let fallback_id: SharedString = self
                .packs
                .first()
                .map_or_else(|| PACK_INDIE_SAAS.into(), |p| p.id.clone().into());
            self.active_pack_id = fallback_id;
        }
        if matches!(&self.active_nav, NavTarget::NichePack(active_id) if active_id.as_ref() == pack_id)
        {
            self.active_nav = NavTarget::AllOutliers;
            cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        }

        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        let msg: SharedString = match locale {
            Locale::En => format!("Deleted custom Niche Pack \"{}\".", existing.name_en).into(),
            Locale::ZhCn => format!("已删除自定义赛道包「{}」。", existing.name_zh).into(),
        };
        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg,
        });
        cx.notify();

        let paths = self.paths.clone();
        let pid_owned = pack_id.to_owned();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = delete_custom_niche_pack(&conn, &pid_owned);
                }
            })
            .detach();

        Ok(())
    }

    /// Resets all 9 built-in Niche Packs back to factory defaults while keeping user custom packs intact.
    pub fn reset_builtin_packs(&mut self, cx: &mut Context<Self>) {
        let mut merged = builtin_niche_packs();
        for custom in self.packs.iter().filter(|p| !p.is_builtin) {
            merged.push(custom.clone());
        }
        merged.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.id.cmp(&b.id))
        });

        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(merged);

        let msg = self.locale.pick(
            "Reset all 9 built-in Niche Packs to factory defaults (custom packs preserved).",
            "已重置 9 大内置精选赛道包为出厂设置（自定义赛道包完整保留）。",
        );
        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg.into(),
        });
        cx.notify();

        let paths = self.paths.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = paths.ensure_dirs();
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = reset_builtin_niche_packs(&conn);
                }
            })
            .detach();
    }

    /// Exports the currently filtered & sorted `visible_outliers` list to `~/Downloads` (or isolated downloads folder)
    /// as clean UTF-8 `JSON` or `CSV` on `background_executor` and pops a Toast containing the destination path.
    pub fn export_visible_outliers(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.visible_outliers.is_empty() {
            let msg = self.locale.pick(
                "No visible outliers to export under current filters.",
                "当前筛选列表为空，暂无可导出的爆款数据。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return;
        }

        let snapshot: Vec<Arc<VideoOutlier>> = self.visible_outliers.iter().cloned().collect();
        let count = snapshot.len();
        let scope = match &self.active_nav {
            NavTarget::AllOutliers => self
                .active_custom_query
                .as_deref()
                .unwrap_or("all_outliers")
                .to_owned(),
            NavTarget::SavedBookmarks => "saved_bookmarks".to_owned(),
            NavTarget::ChannelWatchlist => "watchlist".to_owned(),
            NavTarget::CreatorLab(cid) => {
                if cid.is_empty() {
                    "creator_lab".to_owned()
                } else {
                    format!("creator_{cid}")
                }
            }
            NavTarget::RecentLookups => "recent_lookups".to_owned(),
            NavTarget::SwipeLibrary => "swipe_library".to_owned(),
            NavTarget::NichePack(pid) => pid.to_string(),
        };
        let paths = self.paths.clone();
        let scope_for_fallback = scope.clone();
        let snapshot_for_fallback = snapshot.clone();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { write_outlier_export_file(&paths, &scope, format, &snapshot) })
                .await;

            match outcome {
                Ok(dest_path) => {
                    let _ = this.update(cx, |store, cx| {
                        store.record_export_completed(dest_path, count, format, cx);
                    });
                }
                Err(err) => {
                    // Fallback to native OS Save Panel (e.g. macOS Powerbox NSSavePanel) when direct
                    // ~/Downloads access is restricted by OS folder permissions.
                    let maybe_receiver = this
                        .update(cx, |store, cx| {
                            if cx.is_test() {
                                return None;
                            }
                            let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
                            let suggested = build_export_filename(&scope_for_fallback, format, &ts);
                            let dir = store.paths.downloads_dir();
                            Some(cx.prompt_for_new_path(&dir, Some(&suggested)))
                        })
                        .ok()
                        .flatten();

                    if let Some(receiver) = maybe_receiver {
                        match receiver.await {
                            Ok(Ok(Some(chosen_path))) => {
                                let chosen_clone = chosen_path.clone();
                                let save_res = cx
                                    .background_executor()
                                    .spawn(async move {
                                        write_outlier_export_to_path(
                                            &chosen_clone,
                                            format,
                                            &snapshot_for_fallback,
                                        )
                                    })
                                    .await;
                                let _ = this.update(cx, |store, cx| match save_res {
                                    Ok(()) => {
                                        store.record_export_completed(
                                            chosen_path,
                                            count,
                                            format,
                                            cx,
                                        );
                                    }
                                    Err(save_err) => {
                                        cx.emit(StoreEvent::Notify {
                                            kind: NotificationType::Error,
                                            message: format!("Export failed: {save_err:#}").into(),
                                        });
                                    }
                                });
                            }
                            Ok(Ok(None)) | Err(_) => {}
                            Ok(Err(panel_err)) => {
                                let _ = this.update(cx, |_store, cx| {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!("Export failed: {err:#} ({panel_err:#})")
                                            .into(),
                                    });
                                });
                            }
                        }
                    } else {
                        let _ = this.update(cx, |_store, cx| {
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Error,
                                message: format!("Export failed: {err:#}").into(),
                            });
                        });
                    }
                }
            }
        })
        .detach();
    }

    fn record_export_completed(
        &mut self,
        dest_path: std::path::PathBuf,
        count: usize,
        format: ExportFormat,
        cx: &mut Context<Self>,
    ) {
        self.last_export_path = Some(dest_path.clone());
        cx.emit(StoreEvent::ExportCompleted {
            path: dest_path,
            count,
            format,
        });
        cx.notify();
    }

    // ── Stage 2 / Step 2.3: Multi-Video Horizontal Topic Comparison (2..=5 videos, 0 extra quota) ──

    pub fn is_video_in_compare(&self, video_id: &str) -> bool {
        self.compare_selected_ids.iter().any(|id| id == video_id)
    }

    pub const fn compare_selected_count(&self) -> usize {
        self.compare_selected_ids.len()
    }

    /// Resolves currently checked video IDs into full `VideoOutlier` records in selection order.
    pub fn compare_selected_videos(&self) -> Vec<Arc<VideoOutlier>> {
        let mut resolved = Vec::with_capacity(self.compare_selected_ids.len());
        for vid in &self.compare_selected_ids {
            if let Some(found) = self
                .visible_outliers
                .iter()
                .find(|v| v.video_id == *vid)
                .or_else(|| self.all_cached_outliers.iter().find(|v| v.video_id == *vid))
                .or_else(|| self.bookmarked_outliers.iter().find(|v| v.video_id == *vid))
            {
                resolved.push(Arc::clone(found));
                continue;
            }
            for prof in self.channel_dna_profiles.values() {
                if let Some(found) = prof.recent_uploads.iter().find(|v| v.video_id == *vid) {
                    resolved.push(Arc::new(found.clone()));
                    break;
                }
            }
        }
        resolved
    }

    /// Toggles a video in the 2--5 video comparison tray. Returns `true` if now selected.
    pub fn toggle_compare_video(&mut self, video_id: &str, cx: &mut Context<Self>) -> bool {
        let clean = video_id.trim();
        if clean.is_empty() {
            return false;
        }
        if let Some(pos) = self.compare_selected_ids.iter().position(|id| id == clean) {
            self.compare_selected_ids.remove(pos);
            cx.emit(StoreEvent::CompareSelectionChanged);
            cx.notify();
            return false;
        }
        if self.compare_selected_ids.len() >= MAX_COMPARE_VIDEOS {
            let msg = match self.locale {
                Locale::En => format!(
                    "Topic Compare supports up to {MAX_COMPARE_VIDEOS} videos. Uncheck one before adding another."
                ),
                Locale::ZhCn => format!(
                    "多片横向对比最多同时勾选 {MAX_COMPARE_VIDEOS} 条视频，请先取消一条后再添加。"
                ),
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return false;
        }
        self.compare_selected_ids.push(clean.to_owned());
        cx.emit(StoreEvent::CompareSelectionChanged);
        cx.notify();
        true
    }

    /// Clears all checked videos from the comparison tray.
    pub fn clear_compare_selection(&mut self, cx: &mut Context<Self>) {
        if self.compare_selected_ids.is_empty() {
            return;
        }
        self.compare_selected_ids.clear();
        cx.emit(StoreEvent::CompareSelectionChanged);
        cx.notify();
    }

    /// Assembles a [`TopicComparisonBrief`] strictly from local SQLite cache (0 API quota, 0 network).
    pub fn assemble_compare_brief_blocking(
        paths: &AppPaths,
        videos: &[Arc<VideoOutlier>],
        study_notes: &HashMap<String, VideoStudyNote>,
        active_materials: Option<&Arc<TeardownMaterials>>,
        active_forensics: Option<&Arc<VideoForensicsExt>>,
        locale: Locale,
    ) -> anyhow::Result<TopicComparisonBrief> {
        let conn_opt = open_db(&paths.sqlite_db_path()).ok();
        let mut inputs = Vec::with_capacity(videos.len());

        for video in videos {
            let cached_mats = conn_opt
                .as_ref()
                .and_then(|c| {
                    load_cached_teardown_record(c, &video.video_id)
                        .ok()
                        .flatten()
                })
                .map(CachedTeardownRecord::into_materials)
                .or_else(|| {
                    active_materials
                        .filter(|m| m.video_id == video.video_id)
                        .map(|m| (**m).clone())
                });
            let cached_forensics = conn_opt
                .as_ref()
                .and_then(|c| get_video_forensics_ext(c, &video.video_id).ok().flatten())
                .or_else(|| {
                    active_forensics
                        .filter(|f| f.video_id == video.video_id)
                        .map(|f| (**f).clone())
                });
            let note = study_notes.get(&video.video_id).cloned();

            inputs.push(CompareVideoInput {
                outlier: (**video).clone(),
                materials: cached_mats,
                forensics: cached_forensics,
                study_note: note,
            });
        }

        build_topic_comparison_brief(&inputs, locale, Utc::now().timestamp())
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Assembles a strictly tool-agnostic [`SourceDossier`] (`1` or `2..=5` videos)
    /// from local SQLite cache plus active in-memory teardown materials at 0 API quota.
    pub fn assemble_source_dossier_blocking(
        paths: &AppPaths,
        videos: &[Arc<VideoOutlier>],
        study_notes: &HashMap<String, VideoStudyNote>,
        active_materials: Option<&Arc<TeardownMaterials>>,
        active_forensics: Option<&Arc<VideoForensicsExt>>,
    ) -> anyhow::Result<SourceDossier> {
        let conn_opt = open_db(&paths.sqlite_db_path()).ok();
        let mut inputs = Vec::with_capacity(videos.len());

        for video in videos {
            let cached_mats = conn_opt
                .as_ref()
                .and_then(|c| {
                    load_cached_teardown_record(c, &video.video_id)
                        .ok()
                        .flatten()
                })
                .map(CachedTeardownRecord::into_materials)
                .or_else(|| {
                    active_materials
                        .filter(|m| m.video_id == video.video_id)
                        .map(|m| (**m).clone())
                });
            let cached_forensics = conn_opt
                .as_ref()
                .and_then(|c| get_video_forensics_ext(c, &video.video_id).ok().flatten())
                .or_else(|| {
                    active_forensics
                        .filter(|f| f.video_id == video.video_id)
                        .map(|f| (**f).clone())
                });
            let note = study_notes.get(&video.video_id).cloned();

            inputs.push(SourceDossierInput {
                outlier: (**video).clone(),
                materials: cached_mats,
                forensics: cached_forensics,
                study_note: note,
            });
        }

        build_source_dossier(&inputs, Utc::now().timestamp()).map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Copies the tool-agnostic [`SourceDossier`] (Markdown or JSON) for the currently selected
    /// video in the Right Forensic Inspector at 0 API quota.
    pub fn copy_selected_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            let msg = self.locale.pick(
                "Select a video first to copy its Source Dossier.",
                "请先选择一条视频再复制原始素材档案。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return;
        };
        self.copy_source_dossier_for_videos(vec![video], as_json, cx);
    }

    /// Exports the tool-agnostic [`SourceDossier`] (`.md` or `.json`) for the currently selected
    /// video in the Right Forensic Inspector to Downloads at 0 API quota.
    pub fn export_selected_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            let msg = self.locale.pick(
                "Select a video first to export its Source Dossier.",
                "请先选择一条视频再导出原始素材档案。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return;
        };
        let scope = format!("source_dossier_{}", video.video_id);
        self.export_source_dossier_for_videos(vec![video], scope, as_json, cx);
    }

    /// Copies the merged cross-source [`SourceDossier`] (Markdown or JSON) for `2..=5` checked
    /// videos in the center Compare Action Bar at 0 API quota.
    pub fn copy_compare_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        self.copy_source_dossier_for_videos(videos, as_json, cx);
    }

    /// Exports the merged cross-source [`SourceDossier`] (`.md` or `.json`) for `2..=5` checked
    /// videos in the center Compare Action Bar to Downloads at 0 API quota.
    pub fn export_compare_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        self.export_source_dossier_for_videos(
            videos,
            "source_dossier_multi".to_owned(),
            as_json,
            cx,
        );
    }

    fn copy_source_dossier_for_videos(
        &mut self,
        videos: Vec<Arc<VideoOutlier>>,
        as_json: bool,
        cx: &mut Context<Self>,
    ) {
        let count = videos.len();
        if !(MIN_DOSSIER_VIDEOS..=MAX_DOSSIER_VIDEOS).contains(&count) {
            return;
        }
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dossier = Self::assemble_source_dossier_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                    )?;
                    let body = if as_json {
                        serialize_source_dossier_json(&dossier)
                            .map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_source_dossier_markdown(&dossier, locale)
                    };
                    Ok::<String, anyhow::Error>(body)
                })
                .await;

            let _ = this.update(cx, |store, cx| match result {
                Ok(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    let fmt = if as_json { "JSON" } else { "Markdown" };
                    let msg: SharedString = match (count == 1, store.locale) {
                        (true, Locale::En) => {
                            format!("Copied Source Dossier ({fmt}) to clipboard (0 quota)").into()
                        }
                        (true, Locale::ZhCn) => {
                            format!("已复制原始素材档案 ({fmt}) 到剪贴板（0 额外配额）").into()
                        }
                        (false, Locale::En) => format!(
                            "Copied {count}-video Cross-Source Dossier ({fmt}) to clipboard (0 quota)"
                        )
                        .into(),
                        (false, Locale::ZhCn) => format!(
                            "已复制 {count} 条视频跨源原始素材档案 ({fmt}) 到剪贴板（0 额外配额）"
                        )
                        .into(),
                    };
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Success,
                        message: msg,
                    });
                }
                Err(err) => {
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Error,
                        message: format!("Source Dossier failed: {err:#}").into(),
                    });
                }
            });
        })
        .detach();
    }

    fn export_source_dossier_for_videos(
        &mut self,
        videos: Vec<Arc<VideoOutlier>>,
        scope: String,
        as_json: bool,
        cx: &mut Context<Self>,
    ) {
        let count = videos.len();
        if !(MIN_DOSSIER_VIDEOS..=MAX_DOSSIER_VIDEOS).contains(&count) {
            return;
        }
        let ext = if as_json { "json" } else { "md" };
        let format_label: SharedString = if as_json {
            SharedString::new_static("JSON")
        } else {
            SharedString::new_static("Markdown")
        };
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;
        let scope_for_bg = scope.clone();

        cx.spawn(async move |this, cx| {
            let payload_res = cx
                .background_executor()
                .spawn(async move {
                    let dossier = Self::assemble_source_dossier_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                    )?;
                    let body = if as_json {
                        serialize_source_dossier_json(&dossier)
                            .map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_source_dossier_markdown(&dossier, locale)
                    };
                    let written = write_text_export_file(&paths, &scope_for_bg, ext, &body);
                    Ok::<(String, Result<std::path::PathBuf, StorageError>), anyhow::Error>((
                        body, written,
                    ))
                })
                .await;

            match payload_res {
                Ok((_, Ok(dest_path))) => {
                    let _ = this.update(cx, |store, cx| {
                        store.last_dossier_export_path = Some(dest_path.clone());
                        store.last_export_path = Some(dest_path.clone());
                        cx.emit(StoreEvent::SourceDossierExported {
                            path: dest_path,
                            video_count: count,
                            format_label,
                        });
                        cx.notify();
                    });
                }
                Ok((body, Err(write_err))) => {
                    let maybe_receiver = this
                        .update(cx, |store, cx| {
                            if cx.is_test() {
                                return None;
                            }
                            let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
                            let suggested = build_scoped_export_filename(&scope, ext, &ts);
                            let dir = store.paths.downloads_dir();
                            Some(cx.prompt_for_new_path(&dir, Some(&suggested)))
                        })
                        .ok()
                        .flatten();

                    if let Some(receiver) = maybe_receiver {
                        if let Ok(Ok(Some(chosen_path))) = receiver.await {
                            let chosen_clone = chosen_path.clone();
                            let save_res = cx
                                .background_executor()
                                .spawn(
                                    async move { write_text_export_to_path(&chosen_clone, &body) },
                                )
                                .await;
                            let _ = this.update(cx, |store, cx| match save_res {
                                Ok(()) => {
                                    store.last_dossier_export_path = Some(chosen_path.clone());
                                    store.last_export_path = Some(chosen_path.clone());
                                    cx.emit(StoreEvent::SourceDossierExported {
                                        path: chosen_path,
                                        video_count: count,
                                        format_label,
                                    });
                                    cx.notify();
                                }
                                Err(save_err) => {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!(
                                            "Source Dossier export failed: {save_err:#}"
                                        )
                                        .into(),
                                    });
                                }
                            });
                        }
                    } else {
                        let _ = this.update(cx, |_store, cx| {
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Error,
                                message: format!("Source Dossier export failed: {write_err:#}")
                                    .into(),
                            });
                        });
                    }
                }
                Err(err) => {
                    let _ = this.update(cx, |_store, cx| {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Source Dossier export failed: {err:#}").into(),
                        });
                    });
                }
            }
        })
        .detach();
    }

    fn prepare_compare_snapshot(&self, cx: &mut Context<Self>) -> Option<Vec<Arc<VideoOutlier>>> {
        let videos = self.compare_selected_videos();
        if videos.len() < MIN_COMPARE_VIDEOS || videos.len() > MAX_COMPARE_VIDEOS {
            let msg = match self.locale {
                Locale::En => format!(
                    "Select {MIN_COMPARE_VIDEOS}--{MAX_COMPARE_VIDEOS} videos on the grid first to build a Topic Compare Brief."
                ),
                Locale::ZhCn => format!(
                    "请先在中栏卡片勾选 {MIN_COMPARE_VIDEOS}--{MAX_COMPARE_VIDEOS} 条视频再生成横向对比简报。"
                ),
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return None;
        }
        Some(videos)
    }

    /// Copies the multi-video horizontal Topic Comparison Brief (Markdown) to the system clipboard at 0 quota.
    pub fn copy_compare_brief_markdown(&mut self, cx: &mut Context<Self>) {
        self.copy_compare_payload(false, None, cx);
    }

    /// Copies the multi-video AI Differentiation Topic Prompt to the system clipboard at 0 quota.
    pub fn copy_compare_ai_prompt(&mut self, target_niche: Option<String>, cx: &mut Context<Self>) {
        self.copy_compare_payload(true, target_niche, cx);
    }

    fn copy_compare_payload(
        &mut self,
        as_ai_prompt: bool,
        target_niche: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        let count = videos.len();
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let brief = Self::assemble_compare_brief_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                        locale,
                    )?;
                    let body = if as_ai_prompt {
                        build_comparison_ai_prompt(&brief, target_niche.as_deref(), locale)
                    } else {
                        render_comparison_brief_markdown(&brief, locale)
                    };
                    Ok::<String, anyhow::Error>(body)
                })
                .await;

            let _ = this.update(cx, |store, cx| match result {
                Ok(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    let msg: SharedString = match (as_ai_prompt, store.locale) {
                        (true, Locale::En) => format!(
                            "Copied AI Differentiation Topic Prompt for {count} videos (0 quota)"
                        )
                        .into(),
                        (true, Locale::ZhCn) => {
                            format!("已复制 {count} 条视频的 AI 差异化定题指令（0 额外配额）")
                                .into()
                        }
                        (false, Locale::En) => format!(
                            "Copied Markdown Topic Compare Brief for {count} videos (0 quota)"
                        )
                        .into(),
                        (false, Locale::ZhCn) => {
                            format!("已复制 {count} 条视频的横向对比简报 Markdown（0 额外配额）")
                                .into()
                        }
                    };
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Success,
                        message: msg,
                    });
                }
                Err(err) => {
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Error,
                        message: format!("Compare brief failed: {err:#}").into(),
                    });
                }
            });
        })
        .detach();
    }

    /// Saves (inserts or updates) a single reusable viral building block in `swipe_atoms` (Step 3.3).
    pub fn save_swipe_atom(
        &mut self,
        mut atom: SwipeAtom,
        notify_toast: bool,
        cx: &mut Context<Self>,
    ) -> Result<SwipeAtom, String> {
        if atom.id.trim().is_empty() {
            atom.id = self.next_swipe_atom_id(atom.atom_kind, atom.source_video_id.as_deref());
        }
        if atom.platform.trim().is_empty() {
            PLATFORM_YOUTUBE.clone_into(&mut atom.platform);
        }
        atom.title_or_template = String::from(atom.title_or_template.trim());
        atom.content_body = String::from(atom.content_body.trim());
        atom.takeaway_note = String::from(atom.takeaway_note.trim());
        atom.tags = atom
            .tags
            .into_iter()
            .map(|t| t.trim().trim_start_matches('#').to_owned())
            .filter(|t| !t.is_empty())
            .collect();
        if atom.created_at_unix <= 0 {
            atom.created_at_unix = Utc::now().timestamp();
        }

        if atom.title_or_template.is_empty() {
            return Err(self
                .locale
                .pick(
                    "Title or formula must not be empty.",
                    "标题或填空母版不能为空。",
                )
                .to_owned());
        }
        if contains_forbidden_emoji(&atom.title_or_template)
            || contains_forbidden_emoji(&atom.content_body)
            || contains_forbidden_emoji(&atom.takeaway_note)
            || atom.tags.iter().any(|t| contains_forbidden_emoji(t))
        {
            return Err(self
                .locale
                .pick(
                    "Unicode emoji glyphs are prohibited by Outspike's Zero-Emoji policy.",
                    "系统零 Emoji 契约禁止写入 Unicode 表情符号。",
                )
                .to_owned());
        }

        let db_path = self.paths.sqlite_db_path();
        if let Ok(conn) = open_db(&db_path) {
            upsert_swipe_atom(&conn, &atom).map_err(|e| e.to_string())?;
        } else {
            return Err("Failed to open local SQLite database for swipe_atoms".to_owned());
        }

        self.swipe_atoms.retain(|existing| existing.id != atom.id);
        self.swipe_atoms.push(atom.clone());
        self.swipe_atoms.sort_by(|a, b| {
            b.created_at_unix
                .cmp(&a.created_at_unix)
                .then_with(|| a.id.cmp(&b.id))
        });

        cx.emit(StoreEvent::SwipeAtomsUpdated);
        if notify_toast {
            let msg: SharedString = match self.locale {
                Locale::En => format!(
                    "Saved [{}] to Atomic Swipe Library.",
                    atom.atom_kind.label(Locale::En)
                )
                .into(),
                Locale::ZhCn => format!(
                    "已保存「{}」到原子级爆款元件库。",
                    atom.atom_kind.label(Locale::ZhCn)
                )
                .into(),
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Success,
                message: msg,
            });
        }
        cx.notify();
        Ok(atom)
    }

    /// Removes an atom from `swipe_atoms` both in memory and in SQLite.
    pub fn delete_swipe_atom_by_id(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let before = self.swipe_atoms.len();
        self.swipe_atoms.retain(|a| a.id != id);
        let removed_mem = self.swipe_atoms.len() < before;

        let db_path = self.paths.sqlite_db_path();
        let target_id = id.to_owned();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = delete_swipe_atom(&conn, &target_id);
                }
            })
            .detach();

        if removed_mem {
            cx.emit(StoreEvent::SwipeAtomsUpdated);
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: self
                    .locale
                    .pick(
                        "Removed atom from Swipe Library.",
                        "已从爆款元件库删除该元件。",
                    )
                    .into(),
            });
            cx.notify();
        }
        removed_mem
    }

    /// Opens the cached source video referenced by a [`SwipeAtom`] at 0 API quota.
    pub fn open_source_video_from_swipe_atom(
        &mut self,
        video_id: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let found = self
            .all_cached_outliers
            .iter()
            .chain(self.bookmarked_outliers.iter())
            .find(|v| v.video_id == video_id)
            .cloned()
            .or_else(|| {
                let conn = open_db(&self.paths.sqlite_db_path()).ok()?;
                let item = get_cached_outlier_by_id(&conn, video_id).ok()??;
                let mut one = vec![item];
                hydrate_existing_local_thumbnails(&self.paths.thumb_cache_dir(), &mut one);
                one.into_iter().next()
            });

        if let Some(video) = found {
            self.active_nav = NavTarget::AllOutliers;
            self.active_custom_query = None;
            self.active_direct_banner = None;
            if !self
                .all_cached_outliers
                .iter()
                .any(|v| v.video_id == video.video_id)
            {
                self.all_cached_outliers.push(Arc::clone(&video));
            }
            self.recompute_visible_snapshot();
            self.apply_selected_video(Some(video), cx);
            cx.emit(StoreEvent::NavChanged(NavTarget::AllOutliers));
            cx.emit(StoreEvent::OpenInspectorRequested);
            cx.emit(StoreEvent::OutliersUpdated);
            cx.notify();
            true
        } else {
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: self
                    .locale
                    .pick(
                        "Source video is not in local cache; paste its ID in Cmd+K to inspect.",
                        "原视频不在本地缓存中，可在顶部 Cmd+K 粘贴视频 ID 重新直拆。",
                    )
                    .into(),
            });
            false
        }
    }

    /// Exports filtered [`SwipeAtom`] entries to Downloads as clean one-way `.md` or `.json`.
    pub fn export_swipe_atoms(
        &mut self,
        atoms: Vec<SwipeAtom>,
        kind_filter: Option<SwipeAtomKind>,
        tag_filter: Option<String>,
        query_filter: Option<String>,
        as_json: bool,
        cx: &mut Context<Self>,
    ) {
        if atoms.is_empty() {
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: self
                    .locale
                    .pick(
                        "No matching swipe atoms to export.",
                        "当前筛选下无可导出的爆款元件。",
                    )
                    .into(),
            });
            return;
        }
        let count = atoms.len();
        let ext = if as_json { "json" } else { "md" };
        let format_label: SharedString = if as_json {
            SharedString::new_static("JSON")
        } else {
            SharedString::new_static("Markdown")
        };
        let paths = self.paths.clone();
        let locale = self.locale;
        let report = AtomSearchReport {
            platform: PLATFORM_YOUTUBE.to_owned(),
            filters: AtomSearchFilters {
                kind: kind_filter.map(|k| k.as_code().to_owned()),
                tag: tag_filter,
                status: None,
                query: query_filter,
                limit: count,
            },
            total_matches: count,
            atoms,
            study_notes: Vec::new(),
            generated_at_unix: Utc::now().timestamp(),
        };

        cx.spawn(async move |this, cx| {
            let payload_res = cx
                .background_executor()
                .spawn(async move {
                    let body = if as_json {
                        serde_json::to_string_pretty(&report).map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_atom_search_markdown(&report, locale)
                    };
                    let written = write_text_export_file(&paths, "swipe_atoms", ext, &body);
                    Ok::<(String, Result<std::path::PathBuf, StorageError>), anyhow::Error>((
                        body, written,
                    ))
                })
                .await;

            match payload_res {
                Ok((_, Ok(dest_path))) => {
                    let _ = this.update(cx, |store, cx| {
                        store.last_swipe_export_path = Some(dest_path.clone());
                        store.last_export_path = Some(dest_path.clone());
                        cx.emit(StoreEvent::SwipeAtomsExported {
                            path: dest_path,
                            count,
                            format_label,
                        });
                        cx.notify();
                    });
                }
                Ok((body, Err(write_err))) => {
                    let maybe_receiver = this
                        .update(cx, |store, cx| {
                            if cx.is_test() {
                                return None;
                            }
                            let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
                            let suggested = build_scoped_export_filename("swipe_atoms", ext, &ts);
                            let dir = store.paths.downloads_dir();
                            Some(cx.prompt_for_new_path(&dir, Some(&suggested)))
                        })
                        .ok()
                        .flatten();

                    if let Some(receiver) = maybe_receiver {
                        if let Ok(Ok(Some(chosen_path))) = receiver.await {
                            let chosen_clone = chosen_path.clone();
                            let save_res = cx
                                .background_executor()
                                .spawn(
                                    async move { write_text_export_to_path(&chosen_clone, &body) },
                                )
                                .await;
                            let _ = this.update(cx, |store, cx| match save_res {
                                Ok(()) => {
                                    store.last_swipe_export_path = Some(chosen_path.clone());
                                    store.last_export_path = Some(chosen_path.clone());
                                    cx.emit(StoreEvent::SwipeAtomsExported {
                                        path: chosen_path,
                                        count,
                                        format_label,
                                    });
                                    cx.notify();
                                }
                                Err(save_err) => {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!(
                                            "Swipe Library export failed: {save_err:#}"
                                        )
                                        .into(),
                                    });
                                }
                            });
                        }
                    } else {
                        let _ = this.update(cx, |_store, cx| {
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Error,
                                message: format!("Swipe Library export failed: {write_err:#}")
                                    .into(),
                            });
                        });
                    }
                }
                Err(err) => {
                    let _ = this.update(cx, |_store, cx| {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Swipe Library export failed: {err:#}").into(),
                        });
                    });
                }
            }
        })
        .detach();
    }

    /// Exports the multi-video Topic Comparison Brief as `.md` or `.json` into Downloads (0 API quota).
    pub fn export_compare_brief(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        let count = videos.len();
        let ext = if as_json { "json" } else { "md" };
        let format_label: SharedString = if as_json {
            SharedString::new_static("JSON")
        } else {
            SharedString::new_static("Markdown")
        };
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;

        cx.spawn(async move |this, cx| {
            let payload_res = cx
                .background_executor()
                .spawn(async move {
                    let brief = Self::assemble_compare_brief_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                        locale,
                    )?;
                    let body = if as_json {
                        serialize_comparison_brief_json(&brief)
                            .map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_comparison_brief_markdown(&brief, locale)
                    };
                    let written = write_text_export_file(&paths, "compare_brief", ext, &body);
                    Ok::<(String, Result<std::path::PathBuf, StorageError>), anyhow::Error>((
                        body, written,
                    ))
                })
                .await;

            match payload_res {
                Ok((_, Ok(dest_path))) => {
                    let _ = this.update(cx, |store, cx| {
                        store.last_compare_export_path = Some(dest_path.clone());
                        store.last_export_path = Some(dest_path.clone());
                        cx.emit(StoreEvent::CompareBriefExported {
                            path: dest_path,
                            video_count: count,
                            format_label,
                        });
                        cx.notify();
                    });
                }
                Ok((body, Err(write_err))) => {
                    let maybe_receiver = this
                        .update(cx, |store, cx| {
                            if cx.is_test() {
                                return None;
                            }
                            let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
                            let suggested = build_scoped_export_filename("compare_brief", ext, &ts);
                            let dir = store.paths.downloads_dir();
                            Some(cx.prompt_for_new_path(&dir, Some(&suggested)))
                        })
                        .ok()
                        .flatten();

                    if let Some(receiver) = maybe_receiver {
                        if let Ok(Ok(Some(chosen_path))) = receiver.await {
                            let chosen_clone = chosen_path.clone();
                            let save_res = cx
                                .background_executor()
                                .spawn(
                                    async move { write_text_export_to_path(&chosen_clone, &body) },
                                )
                                .await;
                            let _ = this.update(cx, |store, cx| match save_res {
                                Ok(()) => {
                                    store.last_compare_export_path = Some(chosen_path.clone());
                                    store.last_export_path = Some(chosen_path.clone());
                                    cx.emit(StoreEvent::CompareBriefExported {
                                        path: chosen_path,
                                        video_count: count,
                                        format_label,
                                    });
                                    cx.notify();
                                }
                                Err(save_err) => {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!("Compare export failed: {save_err:#}")
                                            .into(),
                                    });
                                }
                            });
                        }
                    } else {
                        let _ = this.update(cx, |_store, cx| {
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Error,
                                message: format!("Compare export failed: {write_err:#}").into(),
                            });
                        });
                    }
                }
                Err(err) => {
                    let _ = this.update(cx, |_store, cx| {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Compare export failed: {err:#}").into(),
                        });
                    });
                }
            }
        })
        .detach();
    }

    /// Triggered by sidebar `Scout Active Pack` button or `Cmd+R` (`RefreshRadar`).
    pub fn scout_active_pack(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.refresh_watchlist_now(force_refresh, cx);
            return;
        }
        if let NavTarget::CreatorLab(ref cid) = self.active_nav
            && !cid.is_empty()
        {
            let target = cid.to_string();
            let is_self = self.self_channel_id.as_deref() == Some(target.as_str());
            self.open_creator_lab_by_ref(ChannelLookupRef::Id(target), is_self, true, cx);
            return;
        }
        if let Some(direct) = self.active_direct_banner.clone()
            && matches!(self.active_nav, NavTarget::AllOutliers)
        {
            match direct {
                DirectInspectBanner::Video { video_id, .. } => {
                    self.inspect_video_by_id(video_id.as_ref(), force_refresh, cx);
                }
                DirectInspectBanner::Channel { channel_id, .. } => {
                    self.scout_channel_direct(
                        ChannelLookupRef::Id(channel_id.to_string()),
                        force_refresh,
                        cx,
                    );
                }
            }
            return;
        }

        if let Some(custom_kw) = self.active_custom_query.clone()
            && matches!(self.active_nav, NavTarget::AllOutliers)
        {
            self.scout_custom_keyword_inner(&custom_kw, force_refresh, cx);
            return;
        }

        let pack_id = self.active_pack_id.clone();
        self.active_custom_query = None;
        self.active_direct_banner = None;
        self.active_nav = NavTarget::NichePack(pack_id.clone());
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        if let Some(pack) = self.active_pack() {
            if effective_pack_for_mode(&pack, self.radar_mode).enabled_query_count() == 0 {
                let msg: SharedString = self
                    .locale
                    .pick(
                        "All seed phrases in this Niche Pack are paused. Open Edit Niche Pack and enable at least 1 seed phrase to scan.",
                        "当前赛道包内的种子词已全部暂停，请先在编辑赛道包中启用至少 1 条种子词后再发起扫描。",
                    )
                    .into();
                cx.emit(StoreEvent::Notify {
                    kind: NotificationType::Warning,
                    message: msg,
                });
                cx.notify();
                return;
            }
            self.scan_generation = self.scan_generation.wrapping_add(1);
            let generation = self.scan_generation;
            self.spawn_scan_pipeline(pack, force_refresh, true, generation, cx);
        }
        cx.notify();
    }

    /// Topbar `Cmd+K` Enter action (Step 1.3 three-in-one router):
    /// - YouTube video URL / short link / bare 11-char ID -> direct 1--4 unit inspection in Right Inspector;
    /// - YouTube channel URL / `@handle` / `UC...` -> direct 3 unit channel recent uploads scout;
    /// - Normal keyword phrase -> universal all-domain outlier blitz search.
    pub fn scout_custom_keyword(
        &mut self,
        keyword: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let raw: SharedString = keyword.into();
        let Some(target) = parse_quick_search_target(raw.as_ref()) else {
            return;
        };

        match target {
            QuickSearchTarget::VideoId(video_id) => {
                self.inspect_video_by_id(&video_id, false, cx);
            }
            QuickSearchTarget::ChannelHandle(handle) => {
                self.open_creator_lab_by_ref(ChannelLookupRef::Handle(handle), false, false, cx);
            }
            QuickSearchTarget::ChannelId(cid) => {
                self.open_creator_lab_by_ref(ChannelLookupRef::Id(cid), false, false, cx);
            }
            QuickSearchTarget::Keyword(clean) => {
                let clean_kw: SharedString = clean.into();
                self.scout_custom_keyword_inner(&clean_kw, false, cx);
            }
        }
    }

    /// Records a `Cmd+K` video, channel, or keyword lookup into in-memory history and SQLite `recent_lookups`.
    pub fn record_recent_lookup(&mut self, entry: RecentLookup, cx: &mut Context<Self>) {
        self.recent_lookups
            .retain(|existing| existing.lookup_key != entry.lookup_key);
        self.recent_lookups.insert(0, entry.clone());
        if self.recent_lookups.len() > DEFAULT_RECENT_LOOKUPS_LIMIT {
            self.recent_lookups.truncate(DEFAULT_RECENT_LOOKUPS_LIMIT);
        }
        cx.emit(StoreEvent::RecentLookupsUpdated);
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = upsert_recent_lookup(&conn, &entry, DEFAULT_RECENT_LOOKUPS_LIMIT);
                }
            })
            .detach();
    }

    /// Re-opens a recent `Cmd+K` lookup from local memory / 24h SQLite cache at 0 API quota when available.
    pub fn reopen_recent_lookup(&mut self, entry: &RecentLookup, cx: &mut Context<Self>) {
        let mut refreshed = entry.clone();
        refreshed.last_used_unix = Utc::now().timestamp();
        self.record_recent_lookup(refreshed, cx);

        match entry.lookup_kind {
            RecentLookupKind::Video => {
                if let Some(cached) = self
                    .all_cached_outliers
                    .iter()
                    .find(|v| v.video_id == entry.target_value)
                    .cloned()
                {
                    self.last_source_was_cache = true;
                    self.apply_direct_video_result(cached, cx);
                } else {
                    self.inspect_video_by_id(&entry.target_value, false, cx);
                }
            }
            RecentLookupKind::Channel => {
                let is_self = self.self_channel_id.as_deref() == Some(entry.target_value.as_str());
                let lookup_ref = if entry.target_value.starts_with("UC") {
                    ChannelLookupRef::Id(entry.target_value.clone())
                } else {
                    ChannelLookupRef::Handle(entry.target_value.clone())
                };
                self.open_creator_lab_by_ref(lookup_ref, is_self, false, cx);
            }
            RecentLookupKind::Keyword => {
                let kw: SharedString = entry.target_value.clone().into();
                let custom_pack_id = format!("custom:{}", entry.target_value.to_ascii_lowercase());
                let cached_hits: Vec<Arc<VideoOutlier>> = self
                    .all_cached_outliers
                    .iter()
                    .filter(|v| v.pack_id == custom_pack_id)
                    .cloned()
                    .collect();
                if !cached_hits.is_empty() && !self.auto_network_fetch {
                    self.filters.keyword.clear();
                    self.active_direct_banner = None;
                    self.active_custom_query = Some(kw);
                    self.active_nav = NavTarget::AllOutliers;
                    self.current_pack_outliers = cached_hits;
                    self.last_source_was_cache = true;
                    self.recompute_visible_snapshot();
                    let first = self.visible_outliers.front().cloned();
                    self.apply_selected_video(first, cx);
                    cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
                    cx.emit(StoreEvent::OutliersUpdated);
                    cx.notify();
                } else {
                    self.scout_custom_keyword_inner(&kw, false, cx);
                }
            }
        }
    }

    pub fn remove_recent_lookup(&mut self, lookup_key: &str, cx: &mut Context<Self>) {
        let key_owned = lookup_key.to_owned();
        self.recent_lookups
            .retain(|entry| entry.lookup_key != key_owned);
        cx.emit(StoreEvent::RecentLookupsUpdated);
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = delete_recent_lookup(&conn, &key_owned);
                }
            })
            .detach();
    }

    pub fn clear_all_recent_lookups(&mut self, cx: &mut Context<Self>) {
        if self.recent_lookups.is_empty() {
            return;
        }
        self.recent_lookups.clear();
        cx.emit(StoreEvent::RecentLookupsUpdated);
        let msg = self.locale.pick(
            "Cleared recent lookup history.",
            "已清空最近直拆与搜索历史。",
        );
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = clear_recent_lookups(&conn);
                }
            })
            .detach();
    }

    /// One-click promotes the active `Cmd+K` keyword blitz (or an explicit keyword) into a permanent
    /// custom Niche Pack in the left sidebar and migrates any already-discovered blitz hits into it.
    pub fn promote_custom_query_to_niche_pack(
        &mut self,
        keyword_override: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<NichePack, SharedString> {
        let locale = self.locale;
        let raw_kw = keyword_override
            .or_else(|| self.active_custom_query.as_ref().map(ToString::to_string))
            .unwrap_or_default();
        let clean_kw = raw_kw.trim().to_owned();
        if clean_kw.is_empty() {
            return Err(locale
                .pick(
                    "No active keyword search to save as a Niche Pack.",
                    "当前没有可保存为赛道包的关键词检索。",
                )
                .into());
        }

        let source_pack_id = format!("custom:{}", clean_kw.to_ascii_lowercase());
        let migrated_source: Vec<Arc<VideoOutlier>> = self
            .current_pack_outliers
            .iter()
            .filter(|v| v.pack_id == source_pack_id)
            .cloned()
            .chain(
                self.all_cached_outliers
                    .iter()
                    .filter(|v| v.pack_id == source_pack_id)
                    .cloned(),
            )
            .collect();

        let draft = NichePack {
            id: String::new(),
            name_en: clean_kw.clone(),
            name_zh: clean_kw.clone(),
            icon: "Search".to_owned(),
            queries: vec![clean_kw.clone()],
            disabled_queries: Vec::new(),
            default_lang: self.search_lang.to_string(),
            default_max_subs: self.filters.max_subs,
            is_builtin: false,
            sort_order: 100,
        };

        let saved = self.save_custom_niche_pack(draft, None, cx)?;

        // Migrate any already-loaded hits from the temporary `custom:<kw>` blitz into the new pack
        let mut migrated: Vec<Arc<VideoOutlier>> = Vec::new();
        let mut seen = HashSet::new();
        for item in migrated_source {
            if seen.insert(item.video_id.clone()) {
                let mut cloned = (*item).clone();
                cloned.pack_id.clone_from(&saved.id);
                cloned.lane_label.clone_from(&saved.name_en);
                migrated.push(Arc::new(cloned));
            }
        }
        if !migrated.is_empty() {
            self.merge_scanned_outliers(&migrated);
            self.current_pack_outliers.clone_from(&migrated);
            self.recompute_pack_counts();
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
            cx.emit(StoreEvent::OutliersUpdated);

            let db_path = self.paths.sqlite_db_path();
            let cache_pack_key = if saved.default_lang.eq_ignore_ascii_case("en") {
                saved.id.clone()
            } else {
                format!("{}:{}", saved.id, saved.default_lang)
            };
            cx.background_executor()
                .spawn(async move {
                    if let Ok(conn) = open_db(&db_path) {
                        let _ = commit_scan_results(&conn, &cache_pack_key, &migrated, &[]);
                    }
                })
                .detach();
        }

        let toast: SharedString = match locale {
            Locale::En => format!(
                "Saved \"{}\" as a custom Niche Pack in the sidebar.",
                saved.name_en
            )
            .into(),
            Locale::ZhCn => format!("已将「{}」固化为左侧自定义赛道包。", saved.name_zh).into(),
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: toast,
        });
        cx.notify();
        Ok(saved)
    }

    /// Opens the Creator Lab workbench for the user's bound `My Channel` (or onboarding card if unbound).
    pub fn open_my_channel_lab(&mut self, cx: &mut Context<Self>) {
        if let Some(cid) = self.self_channel_id.clone()
            && self.channel_dna_profiles.contains_key(&cid)
        {
            let shared: SharedString = cid.into();
            self.active_creator_channel_id = Some(shared.clone());
            self.active_nav = NavTarget::CreatorLab(shared);
            cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
            cx.emit(StoreEvent::CreatorLabUpdated);
            cx.notify();
            return;
        }

        let configured = self.settings.my_channel_handle.trim().to_owned();
        if !configured.is_empty() && self.auto_network_fetch {
            self.bind_and_open_my_channel(&configured, cx);
            return;
        }

        self.active_creator_channel_id = None;
        self.active_nav = NavTarget::CreatorLab(SharedString::default());
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.notify();
    }

    /// Normalizes a pasted `@handle`, `youtube.com/@handle`, or `UC...` ID, binds it as `My Channel`,
    /// persists `settings.my_channel_handle`, and opens its Creator Lab profile.
    pub fn bind_and_open_my_channel(&mut self, raw_input: &str, cx: &mut Context<Self>) {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            let msg = self.locale.pick(
                "Enter your YouTube @handle, channel URL, or UC... channel ID.",
                "请输入你的 YouTube @handle、频道主页链接或 UC... 频道 ID。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return;
        }

        let parsed = parse_quick_search_target(trimmed);
        let (lookup_ref, normalized_label) = match parsed {
            Some(QuickSearchTarget::ChannelHandle(h)) => (ChannelLookupRef::Handle(h.clone()), h),
            Some(QuickSearchTarget::ChannelId(cid)) => (ChannelLookupRef::Id(cid.clone()), cid),
            _ => {
                if trimmed.contains(char::is_whitespace) {
                    let msg = self.locale.pick(
                        "Invalid YouTube channel handle or URL.",
                        "无效的 YouTube 频道 @handle 或链接格式。",
                    );
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Warning,
                        message: msg.into(),
                    });
                    return;
                }
                let handle = if trimmed.starts_with('@') {
                    trimmed.to_owned()
                } else {
                    format!("@{trimmed}")
                };
                (ChannelLookupRef::Handle(handle.clone()), handle)
            }
        };

        self.settings.my_channel_handle = normalized_label;
        self.persist_preferences_async(cx);
        self.open_creator_lab_by_ref(lookup_ref, true, false, cx);
    }

    /// Marks an already-loaded Creator Lab profile as `My Channel` and persists to SQLite & `settings.json`.
    pub fn set_channel_as_my_channel(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let Some(target) = self.channel_dna_profiles.get(channel_id).cloned() else {
            return;
        };
        let cid = target.channel_id.clone();
        let handle = target.channel_handle.clone();
        for (id, prof) in &mut self.channel_dna_profiles {
            Arc::make_mut(prof).is_self_channel = id == &cid;
        }
        self.self_channel_id = Some(cid.clone());
        self.settings.my_channel_handle.clone_from(&handle);
        self.persist_preferences_async(cx);

        let msg: SharedString = match self.locale {
            Locale::En => {
                format!("Bound {} ({handle}) as My Channel.", target.channel_title).into()
            }
            Locale::ZhCn => format!(
                "已将 {} ({handle}) 绑定为「我的频道」对标基线。",
                target.channel_title
            )
            .into(),
        };
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = set_self_channel_dna_flag(&conn, Some(&cid));
                }
            })
            .detach();
    }

    /// Unbinds `My Channel` while retaining cached Creator Lab profiles for reference.
    pub fn unbind_my_channel(&mut self, cx: &mut Context<Self>) {
        for prof in self.channel_dna_profiles.values_mut() {
            if prof.is_self_channel {
                Arc::make_mut(prof).is_self_channel = false;
            }
        }
        self.self_channel_id = None;
        self.settings.my_channel_handle.clear();
        self.persist_preferences_async(cx);

        if matches!(&self.active_nav, NavTarget::CreatorLab(cid) if cid.is_empty()) {
            self.active_creator_channel_id = None;
        }
        let msg = self.locale.pick(
            "Unbound My Channel benchmark.",
            "已解除「我的频道」个人对标绑定。",
        );
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = set_self_channel_dna_flag(&conn, None);
                }
            })
            .detach();
    }

    /// Opens Creator Lab for a channel by `channel_id` (or `@handle` stub if imported offline).
    pub fn open_creator_lab_for_channel_id(
        &mut self,
        channel_id: &str,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let is_self = self.self_channel_id.as_deref() == Some(channel_id);
        let lookup = if let Some(handle) = clean_channel_handle(channel_id) {
            ChannelLookupRef::Handle(handle)
        } else {
            ChannelLookupRef::Id(channel_id.to_owned())
        };
        self.open_creator_lab_by_ref(lookup, is_self, force_refresh, cx);
    }

    /// Opens Creator Lab for a channel by `@handle` or `UC...` channel ID:
    /// hits in-memory/SQLite `channel_dna_profiles` at 0 quota unless `force_refresh` is requested,
    /// otherwise fetches up to 50 recent uploads in 3 quota units on `background_executor`.
    pub fn open_creator_lab_by_ref(
        &mut self,
        channel_ref: ChannelLookupRef,
        is_self: bool,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        // Fast path: already hydrated in memory and no forced refresh requested
        if !force_refresh {
            let cached_match = self
                .channel_dna_profiles
                .values()
                .find(|p| match &channel_ref {
                    ChannelLookupRef::Id(cid) => p.channel_id == *cid,
                    ChannelLookupRef::Handle(h) => p.channel_handle.eq_ignore_ascii_case(h),
                })
                .cloned();
            if let Some(prof) = cached_match {
                let cid = prof.channel_id.clone();
                if is_self && !prof.is_self_channel {
                    self.set_channel_as_my_channel(&cid, cx);
                }
                let shared_cid: SharedString = cid.into();
                self.active_creator_channel_id = Some(shared_cid.clone());
                self.active_nav = NavTarget::CreatorLab(shared_cid);
                self.creator_lab_loading = false;
                self.creator_lab_status = SharedString::default();
                let meta = format!(
                    "{} {} · {} {}",
                    format_compact_views(prof.subs),
                    self.locale.strings().metric_subs,
                    prof.sample_count,
                    self.locale.pick("long-form", "期长片")
                );
                self.record_recent_lookup(
                    RecentLookup::for_channel(
                        prof.channel_id.clone(),
                        prof.channel_title.clone(),
                        &prof.channel_handle,
                        meta,
                        Utc::now().timestamp(),
                    ),
                    cx,
                );
                if let Some(first_vid) = prof.recent_uploads.first() {
                    let chosen = self
                        .all_cached_outliers
                        .iter()
                        .find(|v| v.video_id == first_vid.video_id)
                        .cloned()
                        .unwrap_or_else(|| Arc::new(first_vid.clone()));
                    self.apply_selected_video(Some(chosen), cx);
                }
                cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
                cx.emit(StoreEvent::CreatorLabUpdated);
                cx.notify();
                return;
            }
        }

        let target_label = match &channel_ref {
            ChannelLookupRef::Handle(h) | ChannelLookupRef::Id(h) => h.clone(),
        };
        let initial_cid: SharedString = match &channel_ref {
            ChannelLookupRef::Id(cid) => cid.clone().into(),
            ChannelLookupRef::Handle(_) => SharedString::default(),
        };

        self.active_creator_channel_id = if initial_cid.is_empty() {
            None
        } else {
            Some(initial_cid.clone())
        };
        self.active_nav = NavTarget::CreatorLab(initial_cid);
        self.creator_lab_generation = self.creator_lab_generation.wrapping_add(1);
        let generation = self.creator_lab_generation;
        let locale = self.locale;
        let status_label: SharedString = match locale {
            Locale::En => format!("Analyzing {target_label} (50-upload Creator Lab DNA)...").into(),
            Locale::ZhCn => {
                format!("正在深度建档 {target_label}（拉取近 50 期长片清洗对照）...").into()
            }
        };
        self.creator_lab_loading = true;
        self.creator_lab_status = status_label;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::CreatorLabUpdated);

        if !self.auto_network_fetch {
            self.creator_lab_loading = false;
            self.creator_lab_status = SharedString::default();
            cx.emit(StoreEvent::CreatorLabUpdated);
            cx.notify();
            return;
        }

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_creator_lab_job(&paths, &channel_ref, is_self, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.creator_lab_generation != generation {
                    return;
                }
                store.creator_lab_loading = false;
                store.creator_lab_status = SharedString::default();

                match outcome {
                    Ok(CreatorLabJobOutcome::Loaded {
                        profile,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        let ch_title = profile.channel_title.clone();
                        let sample_cnt = profile.sample_count;
                        let total_wall = profile.recent_uploads.len();
                        store.apply_creator_lab_profile(*profile, true, cx);
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "Creator Lab ready for {ch_title}: {sample_cnt} matured long-form ({total_wall} on wall)."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "已生成 {ch_title} 作者档案：{sample_cnt} 期成熟样本（视觉墙 {total_wall} 期）。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(CreatorLabJobOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.emit(StoreEvent::CreatorLabUpdated);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_creator_lab_profile(
        &mut self,
        profile: ChannelDnaProfile,
        record_history: bool,
        cx: &mut Context<Self>,
    ) {
        let cid = profile.channel_id.clone();
        if profile.is_self_channel {
            for existing in self.channel_dna_profiles.values_mut() {
                if existing.is_self_channel && existing.channel_id != cid {
                    Arc::make_mut(existing).is_self_channel = false;
                }
            }
            self.self_channel_id = Some(cid.clone());
            self.settings
                .my_channel_handle
                .clone_from(&profile.channel_handle);
            self.persist_preferences_async(cx);
        }

        // Update matching Watchlist stats (and upgrade any pending `@handle` stub to `UC...`)
        let matched_watched = self
            .watched_channels
            .iter()
            .any(|ch| ch.matches_id_or_handle(&cid, &profile.channel_handle));
        if matched_watched {
            let upgraded = WatchedChannel {
                channel_id: cid.clone(),
                channel_title: profile.channel_title.clone(),
                channel_handle: profile.channel_handle.clone(),
                subs: profile.subs,
                median_views: profile.median_views,
                group_name: String::new(),
                added_at_unix: Utc::now().timestamp(),
            };
            let obsolete_stubs = self.merge_updated_watched_channels(vec![upgraded]);
            let synced_row = self
                .watched_channels
                .iter()
                .find(|ch| ch.channel_id == cid)
                .cloned();
            if let Some(row_to_save) = synced_row {
                let db_path = self.paths.sqlite_db_path();
                cx.background_executor()
                    .spawn(async move {
                        if let Ok(conn) = open_db(&db_path) {
                            let _ = apply_watchlist_batch_with_stub_cleanup(
                                &conn,
                                &obsolete_stubs,
                                &[row_to_save],
                                false,
                            );
                        }
                    })
                    .detach();
            }
        }

        let upload_arcs: Vec<Arc<VideoOutlier>> = profile
            .recent_uploads
            .iter()
            .cloned()
            .map(Arc::new)
            .collect();
        self.merge_scanned_outliers(&upload_arcs);
        self.recompute_pack_counts();

        let shared_cid: SharedString = cid.clone().into();
        let meta = format!(
            "{} {} · {} {}",
            format_compact_views(profile.subs),
            self.locale.strings().metric_subs,
            profile.sample_count,
            self.locale.pick("long-form", "期长片")
        );
        let history_entry = RecentLookup::for_channel(
            cid.clone(),
            profile.channel_title.clone(),
            &profile.channel_handle,
            meta,
            Utc::now().timestamp(),
        );
        let first_upload = upload_arcs.first().cloned();

        self.channel_dna_profiles.insert(cid, Arc::new(profile));
        self.active_creator_channel_id = Some(shared_cid.clone());
        self.active_nav = NavTarget::CreatorLab(shared_cid);

        if record_history {
            self.record_recent_lookup(history_entry, cx);
        }
        if let Some(first) = first_upload {
            self.apply_selected_video(Some(first), cx);
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Returns `(named_groups_with_counts, ungrouped_count)` sorted case-insensitively.
    pub fn watchlist_groups_summary(&self) -> (Vec<(String, usize)>, usize) {
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut ungrouped = 0usize;
        for ch in &self.watched_channels {
            let grp = ch.normalized_group();
            if grp.is_empty() {
                ungrouped += 1;
            } else {
                *counts.entry(grp.to_owned()).or_insert(0) += 1;
            }
        }
        let mut named: Vec<(String, usize)> = counts.into_iter().collect();
        named.sort_by(|a, b| {
            a.0.to_ascii_lowercase()
                .cmp(&b.0.to_ascii_lowercase())
                .then_with(|| a.0.cmp(&b.0))
        });
        (named, ungrouped)
    }

    pub fn channel_matches_watchlist_group(&self, ch: &WatchedChannel) -> bool {
        match self.watchlist_group_filter.as_deref() {
            None => true,
            Some(target) => ch.normalized_group() == target.trim(),
        }
    }

    pub fn watchlist_filtered_channels(&self) -> Vec<WatchedChannel> {
        self.watched_channels
            .iter()
            .filter(|ch| self.channel_matches_watchlist_group(ch))
            .cloned()
            .collect()
    }

    /// Switches the active Watchlist channel group filter (`None` = All, `Some("")` = Ungrouped, `Some(group)`).
    pub fn set_watchlist_group_filter(&mut self, group: Option<String>, cx: &mut Context<Self>) {
        let normalized = group.map(|g| g.trim().to_owned());
        if self.watchlist_group_filter == normalized {
            return;
        }
        self.watchlist_group_filter = normalized;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Switches Watchlist duration policy (`LongformOnly >=180s` / `IncludeShortClips >=60s` / `All`).
    pub fn set_watchlist_duration_mode(
        &mut self,
        mode: WatchlistDurationMode,
        cx: &mut Context<Self>,
    ) {
        if self.watchlist_duration_mode == mode {
            return;
        }
        self.watchlist_duration_mode = mode;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Assigns or clears a single tracked Watchlist channel's group name (`""` = Ungrouped).
    pub fn update_watched_channel_group(
        &mut self,
        channel_id: &str,
        group_name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        let locale = self.locale;
        let clean_group = group_name.trim().to_owned();
        if contains_forbidden_emoji(&clean_group) {
            return Err(locale
                .pick(
                    "Group name must not contain Unicode emoji (Zero-Emoji policy).",
                    "分组名称禁止包含 Emoji 表情符号（遵循 Zero-Emoji 规范）。",
                )
                .into());
        }
        let cid = channel_id.trim().to_owned();
        let Some(target) = self
            .watched_channels
            .iter_mut()
            .find(|ch| ch.channel_id == cid)
        else {
            return Err(locale
                .pick("Tracked channel not found.", "未找到该追踪频道。")
                .into());
        };
        let ch_title = target.channel_title.clone();
        target.group_name.clone_from(&clean_group);

        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg: SharedString = if clean_group.is_empty() {
            match locale {
                Locale::En => format!("Moved {ch_title} to Ungrouped.").into(),
                Locale::ZhCn => format!("已将 {ch_title} 移至「未分组」。").into(),
            }
        } else {
            match locale {
                Locale::En => format!("Assigned {ch_title} to group \"{clean_group}\".").into(),
                Locale::ZhCn => format!("已将 {ch_title} 归入分组「{clean_group}」。").into(),
            }
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = update_watched_channel_group(&conn, &cid, &clean_group);
                }
            })
            .detach();
        Ok(())
    }

    /// Renames an existing Watchlist group across all member channels (`new_group == ""` ungroups them).
    pub fn rename_watchlist_group(
        &mut self,
        old_group: &str,
        new_group: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        let clean_old = old_group.trim().to_owned();
        let clean_new = new_group.trim().to_owned();
        if clean_old.is_empty() {
            return Err(locale
                .pick(
                    "Choose an existing group to rename.",
                    "请选择要重命名的已有分组。",
                )
                .into());
        }
        if contains_forbidden_emoji(&clean_new) {
            return Err(locale
                .pick(
                    "Group name must not contain Unicode emoji (Zero-Emoji policy).",
                    "分组名称禁止包含 Emoji 表情符号（遵循 Zero-Emoji 规范）。",
                )
                .into());
        }

        let mut moved = 0usize;
        for ch in &mut self.watched_channels {
            if ch.normalized_group() == clean_old {
                ch.group_name.clone_from(&clean_new);
                moved += 1;
            }
        }
        if moved == 0 {
            return Err(locale
                .pick("No channels found in that group.", "该分组下暂无频道。")
                .into());
        }
        if self.watchlist_group_filter.as_deref() == Some(clean_old.as_str()) {
            self.watchlist_group_filter = if clean_new.is_empty() {
                None
            } else {
                Some(clean_new.clone())
            };
        }
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg: SharedString = if clean_new.is_empty() {
            match locale {
                Locale::En => format!("Cleared group \"{clean_old}\" ({moved} channels).").into(),
                Locale::ZhCn => format!("已解散分组「{clean_old}」（共 {moved} 个频道）。").into(),
            }
        } else {
            match locale {
                Locale::En => {
                    format!("Renamed group \"{clean_old}\" -> \"{clean_new}\" ({moved} channels).")
                        .into()
                }
                Locale::ZhCn => {
                    format!("已将分组「{clean_old}」重命名为「{clean_new}」（{moved} 个频道）。")
                        .into()
                }
            }
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = rename_watchlist_group(&conn, &clean_old, &clean_new);
                }
            })
            .detach();
        Ok(moved)
    }

    fn merge_updated_watched_channels(&mut self, incoming: Vec<WatchedChannel>) -> Vec<String> {
        merge_resolved_watchlist_channels(&mut self.watched_channels, incoming)
    }

    /// Computes 0-quota SNR health diagnostics (`Dormant >90d`, `ShortsHeavy >=60%`,
    /// `LowOrganicEngagement`) for every tracked Watchlist channel using only locally cached
    /// video outliers and optional Creator Lab DNA profiles.
    pub fn watchlist_channel_health_map(&self) -> HashMap<String, ChannelHealthReport> {
        if self.watched_channels.is_empty() {
            return HashMap::new();
        }
        let now_utc = Utc::now();
        let mut videos_by_cid: HashMap<&str, Vec<&VideoOutlier>> = HashMap::new();
        let mut videos_by_handle: HashMap<String, Vec<&VideoOutlier>> = HashMap::new();
        for v in &self.all_cached_outliers {
            let cid = v.channel_id.trim();
            if !cid.is_empty() {
                videos_by_cid.entry(cid).or_default().push(v.as_ref());
            }
            let h = v.channel_handle.trim();
            if h.starts_with('@') {
                videos_by_handle
                    .entry(h.to_ascii_lowercase())
                    .or_default()
                    .push(v.as_ref());
            }
        }

        let mut reports = HashMap::with_capacity(self.watched_channels.len());
        for ch in &self.watched_channels {
            let mut matched_videos: Vec<&VideoOutlier> = Vec::new();
            let mut seen_vids: HashSet<&str> = HashSet::new();
            if !ch.is_handle_stub()
                && let Some(list) = videos_by_cid.get(ch.channel_id.trim())
            {
                for &v in list {
                    if seen_vids.insert(v.video_id.as_str()) {
                        matched_videos.push(v);
                    }
                }
            }
            let handle_key = if ch.channel_handle.trim().starts_with('@') {
                Some(ch.channel_handle.trim().to_ascii_lowercase())
            } else if ch.is_handle_stub() {
                Some(ch.channel_id.trim().to_ascii_lowercase())
            } else {
                None
            };
            if let Some(ref h_lower) = handle_key
                && let Some(list) = videos_by_handle.get(h_lower)
            {
                for &v in list {
                    if seen_vids.insert(v.video_id.as_str()) {
                        matched_videos.push(v);
                    }
                }
            }

            let dna_opt = self
                .channel_dna_profiles
                .get(&ch.channel_id)
                .map(Arc::as_ref)
                .or_else(|| {
                    self.channel_dna_profiles
                        .values()
                        .map(Arc::as_ref)
                        .find(|p| ch.matches_id_or_handle(&p.channel_id, &p.channel_handle))
                });

            let report = diagnose_watchlist_channel_health(ch, &matched_videos, dna_opt, now_utc);
            reports.insert(ch.channel_id.clone(), report);
        }
        reports
    }

    /// Switches the Watchlist feed recency filter (`None` = All, `Some(1)` = Today 24h, `Some(5)` = 5d, `Some(7)` = 7d, `Some(30)` = 30d).
    pub fn set_watchlist_window(&mut self, days: Option<u32>, cx: &mut Context<Self>) {
        if self.watchlist_window_days == days {
            return;
        }
        self.watchlist_window_days = days;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Switches Watchlist ordering (`ViewsPerHour` / `ViewsPerDay` / `OutlierMultiplier` / `TotalViews`).
    pub fn set_watchlist_sort(&mut self, sort: SortBy, cx: &mut Context<Self>) {
        if self.watchlist_sort == sort {
            return;
        }
        self.watchlist_sort = sort;
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Zero-quota RSS Today Fast Scan: probes YouTube's official channel Atom RSS feeds (`0` quota)
    /// for tracked channels in the active group (or all tracked channels) and batch-queries `videos.list`
    /// (`1` unit per 50 videos) for live views, VPH, and channel multiplier.
    pub fn fast_scan_watchlist_rss_now(&mut self, cx: &mut Context<Self>) {
        if self.watchlist_refreshing || self.watchlist_rss_refreshing {
            return;
        }
        let targets = self.watchlist_filtered_channels();
        if targets.is_empty() {
            let msg = self.locale.pick(
                "Add or select at least one tracked creator before running RSS Fast Scan.",
                "请先添加或选择至少一位关注频道后再执行 RSS 今日快扫。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg.into(),
            });
            return;
        }

        self.watchlist_rss_refreshing = true;
        let locale = self.locale;
        let count = targets.len();
        let progress_msg: SharedString = match locale {
            Locale::En => {
                format!("RSS fast-scanning {count} tracked channels (0-quota probe)...").into()
            }
            Locale::ZhCn => format!("正在 0 配额 RSS 快扫 {count} 个追踪频道最新视频...").into(),
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        if !self.auto_network_fetch {
            self.watchlist_rss_refreshing = false;
            self.scanning = false;
            self.scan_progress_label = SharedString::default();
            cx.emit(StoreEvent::ScanStateChanged {
                scanning: false,
                progress_label: SharedString::default(),
            });
            cx.notify();
            return;
        }

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let duration_mode = self.watchlist_duration_mode;
        let max_age_days = self.watchlist_window_days;

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_watchlist_rss_job(
                        &paths,
                        &targets,
                        duration_mode,
                        max_age_days,
                        &proxy_uri,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                store.watchlist_rss_refreshing = false;
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(WatchlistRefreshOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store.merge_updated_watched_channels(result.updated_channels);
                        let total_cnt = result.recent_outliers.len();
                        let fresh_24h_cnt = result
                            .recent_outliers
                            .iter()
                            .filter(|v| v.effective_age_hours() <= 24.0)
                            .count();
                        let probed = result.rss_probed_channels;
                        let failed = result.rss_failed_channels.len();
                        store.merge_scanned_outliers(&result.recent_outliers);
                        store.watchlist_sort = SortBy::ViewsPerHour;
                        store.recompute_pack_counts();
                        store.recompute_visible_snapshot();
                        if !store.selection_in_visible() {
                            let first = store.visible_outliers.front().cloned();
                            store.apply_selected_video(first, cx);
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let kind = if probed == 0 && failed > 0 {
                            NotificationType::Warning
                        } else {
                            NotificationType::Success
                        };
                        let msg: SharedString = match (store.locale, failed > 0) {
                            (Locale::En, false) => format!(
                                "RSS Fast Scan ready: {total_cnt} videos ({fresh_24h_cnt} in 24h) across {probed} channels."
                            )
                            .into(),
                            (Locale::En, true) => format!(
                                "RSS Fast Scan: {total_cnt} videos ({fresh_24h_cnt} in 24h) from {probed} channels ({failed} RSS failed/429, skipped safely)."
                            )
                            .into(),
                            (Locale::ZhCn, false) => format!(
                                "RSS 今日快扫完成：{probed} 个频道捕获 {total_cnt} 条视频（24h 内 {fresh_24h_cnt} 条）。"
                            )
                            .into(),
                            (Locale::ZhCn, true) => format!(
                                "RSS 今日快扫完成：{probed} 个频道成功获取 {total_cnt} 条视频（24h 内 {fresh_24h_cnt} 条，{failed} 个频道 RSS 429/超时已跳过）。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify { kind, message: msg });
                    }
                    Ok(WatchlistRefreshOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Deep-refreshes tracked Watchlist channels in the active group (or all tracked channels)
    /// using `playlistItems.list(50)` (`1` unit/ch) + batched `videos.list`, updating subscriber &
    /// median baselines and pulling up to 50 uploads per channel according to `watchlist_duration_mode`.
    pub fn refresh_watchlist_now(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        if self.watchlist_refreshing || self.watchlist_rss_refreshing {
            return;
        }
        let targets = self.watchlist_filtered_channels();
        if targets.is_empty() {
            let msg = self.locale.pick(
                "Add at least one creator to Watchlist first.",
                "请先将至少一位对标作者加入追踪列表。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg.into(),
            });
            return;
        }

        self.watchlist_refreshing = true;
        let locale = self.locale;
        let count = targets.len();
        let progress_msg: SharedString = match locale {
            Locale::En => format!(
                "Deep-refreshing {count} tracked Watchlist creators (up to 50 uploads/ch)..."
            )
            .into(),
            Locale::ZhCn => {
                format!("正在深度强刷 {count} 位关注作者（单频道最多 50 期）...").into()
            }
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        if !self.auto_network_fetch {
            self.watchlist_refreshing = false;
            self.scanning = false;
            self.scan_progress_label = SharedString::default();
            cx.emit(StoreEvent::ScanStateChanged {
                scanning: false,
                progress_label: SharedString::default(),
            });
            cx.notify();
            return;
        }

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let duration_mode = self.watchlist_duration_mode;

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_watchlist_refresh_job(
                        &paths,
                        &targets,
                        duration_mode,
                        &proxy_uri,
                        force_refresh,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                store.watchlist_refreshing = false;
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(WatchlistRefreshOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store.merge_updated_watched_channels(result.updated_channels);
                        let fresh_30d_cnt = result
                            .recent_outliers
                            .iter()
                            .filter(|v| v.age_days <= 30.0)
                            .count();
                        let total_cnt = result.recent_outliers.len();
                        store.merge_scanned_outliers(&result.recent_outliers);
                        if fresh_30d_cnt > 0 && store.watchlist_window_days.is_none() {
                            store.watchlist_window_days = Some(30);
                        }
                        store.recompute_pack_counts();
                        store.recompute_visible_snapshot();
                        if !store.selection_in_visible() {
                            let first = store.visible_outliers.front().cloned();
                            store.apply_selected_video(first, cx);
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "Deep Watchlist sync ready: {fresh_30d_cnt} uploads in 30d ({total_cnt} total refreshed)."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "深度强刷完成：近 30 天新增 {fresh_30d_cnt} 条视频（共刷新 {total_cnt} 条）。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(WatchlistRefreshOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Batch-imports Watchlist channels parsed from TXT or JSON (`@handle`, `youtube.com/@handle`,
    /// `channel/UC...`, or exported Outspike JSON). Preserves user-renamed groups and existing
    /// `subs` / `median_views` baselines.
    pub fn import_watchlist_from_text(
        &mut self,
        raw_text: &str,
        default_group: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        let report = parse_watchlist_import_text(raw_text, default_group)
            .map_err(|err| SharedString::from(err.to_string()))?;
        if report.entries.is_empty() {
            return Err(locale
                .pick(
                    "No valid @handle or channel/UC... URLs found in the input.",
                    "输入中未解析出有效的 @handle 或 channel/UC... 频道链接。",
                )
                .into());
        }
        self.import_watchlist_entries(&report.entries, cx)
    }

    /// Batch-imports selected thematic groups from Outspike's built-in 5-group / 80-channel
    /// curated vertical Watchlist seed catalog, deduplicating against already-tracked channels
    /// without overwriting user-renamed groups or existing `subs` / `median_views` baselines.
    pub fn import_curated_watchlist_seed_groups(
        &mut self,
        selected_groups: &[String],
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        let entries = curated_seed_entries_for_groups(selected_groups)
            .map_err(|err| SharedString::from(err.to_string()))?;
        if entries.is_empty() {
            return Err(locale
                .pick(
                    "Select at least one built-in curated seed group to import.",
                    "请至少勾选一个内置精选频道种子分组。",
                )
                .into());
        }
        self.import_watchlist_entries(&entries, cx)
    }

    /// Combined Watchlist import entrypoint supporting selected built-in seed groups, custom
    /// TXT/JSON manifest text, or both together in one deduplicated transaction.
    pub fn import_watchlist_seed_and_text(
        &mut self,
        selected_seed_groups: &[String],
        raw_text: &str,
        default_group: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let has_seeds = !selected_seed_groups.is_empty();
        let has_text = !raw_text.trim().is_empty();
        match (has_seeds, has_text) {
            (false, false) => Err(self
                .locale
                .pick(
                    "Select a curated seed group or paste @handle / channel/UC... links first.",
                    "请先勾选内置精选种子分组，或在下方粘贴 @handle / channel/UC... 链接。",
                )
                .into()),
            (true, false) => self.import_curated_watchlist_seed_groups(selected_seed_groups, cx),
            (false, true) => self.import_watchlist_from_text(raw_text, default_group, cx),
            (true, true) => {
                let mut combined = curated_seed_entries_for_groups(selected_seed_groups)
                    .map_err(|err| SharedString::from(err.to_string()))?;
                let text_report = parse_watchlist_import_text(raw_text, default_group)
                    .map_err(|err| SharedString::from(err.to_string()))?;
                combined.extend(text_report.entries);
                self.import_watchlist_entries(&combined, cx)
            }
        }
    }

    /// Shared baseline-preserving Watchlist batch import engine.
    pub fn import_watchlist_entries(
        &mut self,
        entries: &[WatchlistImportEntry],
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        if entries.is_empty() {
            return Err(locale
                .pick(
                    "No valid Watchlist channels to import.",
                    "没有可导入的有效频道。",
                )
                .into());
        }

        let plan =
            plan_watchlist_import_merge(&self.watched_channels, entries, Utc::now().timestamp());
        let total_processed =
            plan.newly_added_count + plan.upgraded_ungrouped_count + plan.preserved_existing_count;

        if !plan.immediate_channels.is_empty() {
            let batch_to_save = plan.immediate_channels.clone();
            let _ = self.merge_updated_watched_channels(plan.immediate_channels);
            if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
                self.recompute_visible_snapshot();
            }
            cx.emit(StoreEvent::OutliersUpdated);
            let db_path = self.paths.sqlite_db_path();
            cx.background_executor()
                .spawn(async move {
                    if let Ok(conn) = open_db(&db_path) {
                        let _ = upsert_watched_channels_batch(&conn, &batch_to_save);
                    }
                })
                .detach();
        }

        let can_resolve_online =
            !plan.to_resolve_online.is_empty() && self.auto_network_fetch && self.has_api_key;
        if !can_resolve_online {
            let added_or_grouped = plan.newly_added_count + plan.upgraded_ungrouped_count;
            let preserved = plan.preserved_existing_count;
            let msg: SharedString = match (locale, preserved > 0) {
                (Locale::En, false) => {
                    format!("Imported {added_or_grouped} channels into Watchlist.").into()
                }
                (Locale::En, true) => format!(
                    "Imported {added_or_grouped} new/grouped channels ({preserved} existing channels preserved)."
                )
                .into(),
                (Locale::ZhCn, false) => {
                    format!("已导入 {added_or_grouped} 个频道至追踪列表。").into()
                }
                (Locale::ZhCn, true) => format!(
                    "已导入/归组 {added_or_grouped} 个频道（{preserved} 个已有频道保留原分组与统计基线）。"
                )
                .into(),
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Success,
                message: msg,
            });
            cx.notify();
            return Ok(total_processed.max(1));
        }

        if self.watchlist_importing {
            cx.notify();
            return Ok(total_processed.max(1));
        }

        self.watchlist_importing = true;
        let to_resolve = plan.to_resolve_online;
        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let pending_cnt = to_resolve.len();
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: match locale {
                Locale::En => format!("Resolving {pending_cnt} YouTube channels...").into(),
                Locale::ZhCn => format!("正在解析 {pending_cnt} 个 YouTube 频道信息...").into(),
            },
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_watchlist_import_resolve_job(&paths, &to_resolve, &proxy_uri)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                store.watchlist_importing = false;
                match outcome {
                    Ok(WatchlistImportResolveOutcome::Resolved { result, quota }) => {
                        store.has_api_key = true;
                        store.quota = quota.clone();
                        let imported_cnt = result.resolved.len();
                        let failed_cnt = result.failed_inputs.len();
                        let obsolete_stubs = store.merge_updated_watched_channels(result.resolved);
                        let snapshot_rows = store.watched_channels.clone();
                        let db_path = store.paths.sqlite_db_path();
                        cx.background_executor()
                            .spawn(async move {
                                if let Ok(conn) = open_db(&db_path) {
                                    let _ = apply_watchlist_batch_with_stub_cleanup(
                                        &conn,
                                        &obsolete_stubs,
                                        &snapshot_rows,
                                        false,
                                    );
                                }
                            })
                            .detach();
                        if matches!(store.active_nav, NavTarget::ChannelWatchlist) {
                            store.recompute_visible_snapshot();
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let msg: SharedString = match (store.locale, failed_cnt > 0) {
                            (Locale::En, false) => {
                                format!("Imported {imported_cnt} channels into Watchlist.").into()
                            }
                            (Locale::En, true) => format!(
                                "Imported {imported_cnt} channels ({failed_cnt} could not be resolved)."
                            )
                            .into(),
                            (Locale::ZhCn, false) => {
                                format!("已批量导入 {imported_cnt} 个频道至追踪列表。").into()
                            }
                            (Locale::ZhCn, true) => format!(
                                "已批量导入 {imported_cnt} 个频道（{failed_cnt} 条未能解析）。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: if imported_cnt > 0 {
                                NotificationType::Success
                            } else {
                                NotificationType::Warning
                            },
                            message: msg,
                        });
                    }
                    Ok(WatchlistImportResolveOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "Saved channels locally; configure YouTube Data API v3 Key in Settings ({PRIMARY_MOD}+,) to resolve @handles."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "频道已存入本地分组；按 {PRIMARY_MOD}+, 配置 YouTube API 密钥后即可联网解析 @handle。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Info,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();

        Ok(total_processed.max(1))
    }

    /// Explicitly assigns 1..N discovered channels (from center video cards or multi-select
    /// `compare-action-bar`) into `group_name` (`""` = Ungrouped), deduplicating duplicate channels,
    /// enforcing Zero-Emoji validation, and preserving richer `subs` / `median_views` baselines.
    pub fn batch_assign_channels_to_watchlist_group(
        &mut self,
        channels: &[WatchedChannel],
        group_name: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        if channels.is_empty() {
            return Err(locale
                .pick(
                    "No channels selected to add to Watchlist.",
                    "未选择要加入观察列表的频道。",
                )
                .into());
        }
        let clean_group = group_name.trim().to_owned();
        if contains_forbidden_emoji(&clean_group) {
            return Err(locale
                .pick(
                    "Group name must not contain Unicode emoji (Zero-Emoji policy).",
                    "分组名称禁止包含 Emoji 表情符号（遵循 Zero-Emoji 规范）。",
                )
                .into());
        }

        let (upserted, obsolete_stubs) = assign_channels_to_group_deduped(
            &mut self.watched_channels,
            channels,
            &clean_group,
            Utc::now().timestamp(),
        )
        .map_err(|err| SharedString::from(err.to_string()))?;

        let count = upserted.len();
        if count == 0 {
            return Err(locale
                .pick("No valid channels found.", "未解析到有效频道。")
                .into());
        }

        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
        }
        cx.emit(StoreEvent::OutliersUpdated);

        let msg: SharedString = if clean_group.is_empty() {
            match locale {
                Locale::En => format!("Added {count} channel(s) to Watchlist (Ungrouped).").into(),
                Locale::ZhCn => format!("已将 {count} 个频道加入观察列表（未分组）。").into(),
            }
        } else {
            match locale {
                Locale::En => {
                    format!("Assigned {count} channel(s) to Watchlist group \"{clean_group}\".")
                        .into()
                }
                Locale::ZhCn => {
                    format!("已将 {count} 个频道批量归入观察分组「{clean_group}」。").into()
                }
            }
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = apply_watchlist_batch_with_stub_cleanup(
                        &conn,
                        &obsolete_stubs,
                        &upserted,
                        true,
                    );
                }
            })
            .detach();

        Ok(count)
    }

    /// Exports tracked Watchlist channels (all or active group) as TXT or JSON into Downloads.
    pub fn export_watchlist_channels(
        &mut self,
        format: &str,
        only_active_group: bool,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let channels = if only_active_group && self.watchlist_group_filter.is_some() {
            self.watchlist_filtered_channels()
        } else {
            self.watched_channels.clone()
        };
        if channels.is_empty() {
            let msg = locale.pick(
                "No tracked channels available to export.",
                "当前没有可导出的追踪频道。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg.into(),
            });
            return;
        }

        let is_json = format.eq_ignore_ascii_case("json");
        let ext = if is_json { "json" } else { "txt" };
        let scope = match (only_active_group, self.watchlist_group_filter.as_deref()) {
            (true, Some(grp)) if !grp.trim().is_empty() => format!("watchlist-{}", grp.trim()),
            (true, Some(_)) => "watchlist-ungrouped".to_owned(),
            _ => "watchlist-channels".to_owned(),
        };
        let count = channels.len();
        let body = if is_json {
            match serialize_watchlist_json(&channels) {
                Ok(b) => b,
                Err(err) => {
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Error,
                        message: format!("Watchlist export failed: {err}").into(),
                    });
                    return;
                }
            }
        } else {
            serialize_watchlist_txt(&channels)
        };

        let paths = self.paths.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { write_text_export_file(&paths, &scope, ext, &body) })
                .await;

            let _ = this.update(cx, |store, cx| match result {
                Ok(path) => {
                    store.last_watchlist_export_path = Some(path.clone());
                    let filename = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("watchlist-export");
                    let msg: SharedString = match store.locale {
                        Locale::En => format!("Exported {count} channels -> {filename}").into(),
                        Locale::ZhCn => format!("已导出 {count} 个追踪频道 -> {filename}").into(),
                    };
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Success,
                        message: msg,
                    });
                    cx.notify();
                }
                Err(err) => {
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Error,
                        message: format!("Watchlist export failed: {err}").into(),
                    });
                }
            });
        })
        .detach();
    }

    /// Helper used by `WatchlistImportDialog` live preview so UI stays decoupled from storage internals.
    pub fn preview_watchlist_import(
        raw_text: &str,
        default_group: &str,
    ) -> Result<Vec<WatchlistImportEntry>, SharedString> {
        parse_watchlist_import_text(raw_text, default_group)
            .map(|r| r.entries)
            .map_err(|e| SharedString::from(e.to_string()))
    }

    /// Applies an already-fetched direct video inspection result into store state, bypassing
    /// strict discovery filters so any pasted reference video opens immediately in the Inspector.
    pub fn apply_direct_video_result(
        &mut self,
        outlier: Arc<VideoOutlier>,
        cx: &mut Context<Self>,
    ) {
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        self.active_direct_banner = Some(DirectInspectBanner::Video {
            video_id: outlier.video_id.clone().into(),
            title: outlier.title.clone().into(),
        });
        let history_entry = RecentLookup::for_video(
            outlier.video_id.clone(),
            outlier.title.clone(),
            format!(
                "{:.1}x · {}",
                outlier.outlier_multiplier, outlier.channel_handle
            ),
            Utc::now().timestamp(),
        );
        self.merge_scanned_outliers(std::slice::from_ref(&outlier));
        self.current_pack_outliers = vec![Arc::clone(&outlier)];
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        self.apply_selected_video(Some(outlier), cx);
        self.record_recent_lookup(history_entry, cx);
        if !self.settings.window.right_inspector_open {
            self.settings.window.right_inspector_open = true;
            self.persist_preferences_async(cx);
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.emit(StoreEvent::OpenInspectorRequested);
        cx.notify();
    }

    /// Applies an already-fetched direct channel scout result into store state, showing all
    /// scored long-form uploads of that creator without discovery max-subs filtering.
    pub fn apply_direct_channel_result(
        &mut self,
        result: ChannelScoutResult,
        cx: &mut Context<Self>,
    ) {
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        let history_entry = RecentLookup::for_channel(
            result.channel_id.clone(),
            result.channel_title.clone(),
            &result.channel_handle,
            format!(
                "{} {} · {} {}",
                format_compact_views(result.subs),
                self.locale.strings().metric_subs,
                result.outliers.len(),
                self.locale.pick("uploads", "期长片")
            ),
            Utc::now().timestamp(),
        );
        self.active_direct_banner = Some(DirectInspectBanner::Channel {
            channel_id: result.channel_id.into(),
            channel_title: result.channel_title.into(),
            channel_handle: result.channel_handle.into(),
            channel_url: result.channel_url.into(),
            subs: result.subs,
            median_views: result.median_views,
            upload_count: result.outliers.len(),
        });
        self.merge_scanned_outliers(&result.outliers);
        self.current_pack_outliers = result.outliers;
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        let first = self.visible_outliers.front().cloned();
        self.apply_selected_video(first, cx);
        self.record_recent_lookup(history_entry, cx);
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Fetches a single pasted YouTube video ID + its channel's recent 15-upload baseline
    /// on `background_executor` (2--4 quota units) and opens it directly in the Inspector.
    pub fn inspect_video_by_id(
        &mut self,
        video_id: &str,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let vid = video_id.trim().to_owned();
        if vid.is_empty() {
            return;
        }
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let locale = self.locale;
        let progress_msg: SharedString = match locale {
            Locale::En => format!("Inspecting video {vid} + 15-upload baseline...").into(),
            Locale::ZhCn => format!("正在直拆视频 {vid} 与频道近 15 期基线...").into(),
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_direct_video_job(&paths, &vid, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.scan_generation != generation {
                    return;
                }
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(DirectVideoOutcome::Loaded {
                        outlier,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        let title = outlier.title.clone();
                        let mult = outlier.outlier_multiplier;
                        store.apply_direct_video_result(outlier, cx);
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        let msg: SharedString = match store.locale {
                            Locale::En => {
                                format!("Direct inspect ready ({mult:.1}x median): {title}").into()
                            }
                            Locale::ZhCn => {
                                format!("已直达拆解（频道中位数 {mult:.1}x）：{title}").into()
                            }
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(DirectVideoOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Fetches a specific creator's recent long-form uploads by `@handle` or `UC...` channel ID
    /// on `background_executor` (3 quota units) and displays them in the center grid.
    pub fn scout_channel_direct(
        &mut self,
        channel_ref: ChannelLookupRef,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let locale = self.locale;
        let label = match &channel_ref {
            ChannelLookupRef::Handle(h) | ChannelLookupRef::Id(h) => h.clone(),
        };
        let progress_msg: SharedString = match locale {
            Locale::En => format!("Scouting channel {label} recent long-form uploads...").into(),
            Locale::ZhCn => format!("正在拉取频道 {label} 近期长视频基线...").into(),
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_direct_channel_job(&paths, &channel_ref, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.scan_generation != generation {
                    return;
                }
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(DirectChannelOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        let ch_title = result.channel_title.clone();
                        let count = result.outliers.len();
                        store.apply_direct_channel_result(result, cx);
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        let msg: SharedString = match store.locale {
                            Locale::En => {
                                format!("Loaded {count} long-form uploads from {ch_title}.").into()
                            }
                            Locale::ZhCn => {
                                format!("已拉取 {ch_title} 近期 {count} 期长视频并按倍数排序。")
                                    .into()
                            }
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(DirectChannelOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn scout_custom_keyword_inner(
        &mut self,
        clean_kw: &SharedString,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        // Clear local filter keyword so deep-mined sibling hits on qualifying channels remain visible.
        self.filters.keyword.clear();
        self.active_direct_banner = None;
        self.active_custom_query = Some(clean_kw.clone());
        self.active_nav = NavTarget::AllOutliers;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        let lang = self.search_lang.to_string();
        let adhoc_pack = NichePack {
            id: format!("custom:{}", clean_kw.to_ascii_lowercase()),
            name_en: format!("Search: {clean_kw}"),
            name_zh: format!("突击搜索: {clean_kw}"),
            icon: "Search".to_owned(),
            queries: vec![clean_kw.to_string()],
            disabled_queries: Vec::new(),
            default_lang: lang,
            default_max_subs: self.filters.max_subs,
            is_builtin: false,
            sort_order: 999,
        };

        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        self.spawn_scan_pipeline(adhoc_pack, force_refresh, true, generation, cx);
        cx.notify();
    }

    fn spawn_scan_pipeline(
        &mut self,
        pack: NichePack,
        force_refresh: bool,
        user_initiated: bool,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let initial_msg: SharedString = locale.strings().status_scanning.into();
        self.scanning = true;
        self.scan_progress_label = initial_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: initial_msg.clone(),
        });

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let search_lang = self.search_lang.to_string();
        let radar_mode = self.radar_mode;
        let scan_filters = self.filters.clone();
        let allow_network = self.auto_network_fetch;
        let progress_slot: Arc<Mutex<SharedString>> = Arc::new(Mutex::new(initial_msg));
        let finished_flag = Arc::new(AtomicBool::new(false));

        let progress_writer = Arc::clone(&progress_slot);
        let finished_writer = Arc::clone(&finished_flag);

        // Poll shared stage progress every 80ms while background job runs so the CTA button & StatusBar update live.
        let progress_reader = Arc::clone(&progress_slot);
        let finished_reader = Arc::clone(&finished_flag);
        cx.spawn(async move |this, cx| {
            while !finished_reader.load(Ordering::Acquire) {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                if finished_reader.load(Ordering::Acquire) {
                    break;
                }
                let latest = progress_reader
                    .lock()
                    .ok()
                    .map_or_else(SharedString::default, |g| g.clone());
                let should_stop = this
                    .update(cx, |store, cx| {
                        if store.scan_generation != generation || !store.scanning {
                            return true;
                        }
                        if store.scan_progress_label != latest && !latest.is_empty() {
                            store.scan_progress_label = latest.clone();
                            cx.emit(StoreEvent::ScanStateChanged {
                                scanning: true,
                                progress_label: latest,
                            });
                            cx.notify();
                        }
                        false
                    })
                    .unwrap_or(true);
                if should_stop {
                    break;
                }
            }
        })
        .detach();

        let scanned_pack_id = pack.id.clone();
        let is_custom_blitz = scanned_pack_id.starts_with("custom:");
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let res = execute_scan_job(
                        &paths,
                        &pack,
                        &proxy_uri,
                        &search_lang,
                        radar_mode,
                        &scan_filters,
                        force_refresh,
                        allow_network,
                        locale,
                        &progress_writer,
                    );
                    finished_writer.store(true, Ordering::Release);
                    res
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.scan_generation != generation {
                    return;
                }
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(ScanOutcome::Loaded {
                        outliers,
                        quota,
                        from_cache,
                        cache_pack_key,
                        fetched_at_unix,
                        params,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store
                            .pack_scan_snapshots
                            .insert(cache_pack_key.clone(), fetched_at_unix);
                        store.pool_provenance_by_pack.insert(
                            scanned_pack_id.clone(),
                            PoolScanProvenance {
                                pack_id: scanned_pack_id.clone(),
                                mode: radar_mode,
                                days: params.days,
                                search_order: params.search_order,
                                include_long: params.include_long,
                                cache_key: cache_pack_key,
                                fetched_at_unix,
                                from_cache,
                            },
                        );
                        store.merge_scanned_outliers(&outliers);
                        if is_custom_blitz
                            && let Some(ref custom_kw) = store.active_custom_query
                        {
                            let kw_str = custom_kw.to_string();
                            let meta = match store.locale {
                                Locale::En => format!("{} outlier hits", outliers.len()),
                                Locale::ZhCn => format!("命中 {} 条黑马", outliers.len()),
                            };
                            store.record_recent_lookup(
                                RecentLookup::for_keyword(kw_str, meta, Utc::now().timestamp()),
                                cx,
                            );
                        }
                        if is_custom_blitz {
                            store.current_pack_outliers = outliers;
                        } else if store.active_pack_id.as_ref() == scanned_pack_id {
                            store.current_pack_outliers = store
                                .all_cached_outliers
                                .iter()
                                .filter(|v| v.pack_id == scanned_pack_id)
                                .cloned()
                                .collect();
                        }
                        store.recompute_pack_counts();
                        store.recompute_visible_snapshot();
                        if !store.selection_in_visible() {
                            let first = store.visible_outliers.front().cloned();
                            store.apply_selected_video(first, cx);
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                    }
                    Ok(ScanOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        if user_initiated {
                            let msg: SharedString = match store.locale {
                                Locale::En => format!(
                                    "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                                )
                                .into(),
                                Locale::ZhCn => format!(
                                    "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                                )
                                .into(),
                            };
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Warning,
                                message: msg,
                            });
                        }
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn merge_scanned_outliers(&mut self, fresh: &[Arc<VideoOutlier>]) {
        if fresh.is_empty() {
            return;
        }
        let fresh_by_id: HashMap<&str, &Arc<VideoOutlier>> = fresh
            .iter()
            .map(|item| (item.video_id.as_str(), item))
            .collect();

        let mut merged: Vec<Arc<VideoOutlier>> =
            Vec::with_capacity(self.all_cached_outliers.len() + fresh.len());
        let mut seen = HashSet::with_capacity(self.all_cached_outliers.len() + fresh.len());

        for item in fresh {
            if seen.insert(item.video_id.clone()) {
                merged.push(Arc::clone(item));
            }
        }
        for existing in &self.all_cached_outliers {
            if seen.insert(existing.video_id.clone()) {
                if let Some(updated) = fresh_by_id.get(existing.video_id.as_str()) {
                    merged.push(Arc::clone(updated));
                } else {
                    merged.push(Arc::clone(existing));
                }
            }
        }
        self.all_cached_outliers = merged;
    }

    fn recompute_pack_counts(&mut self) {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for item in &self.all_cached_outliers {
            if !item.pack_id.is_empty() {
                *counts.entry(item.pack_id.clone()).or_insert(0) += 1;
            }
        }
        self.pack_hit_counts = counts;
    }

    /// Center pane filter bar action: pure in-memory millisecond filtering (0 API quota).
    pub fn update_filters(&mut self, next: FilterSpec, cx: &mut Context<Self>) {
        self.filters = next.clone();
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters = next,
            RadarMode::FreshBreakout => self.fresh_mode_filters = next,
        }
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::CachesCleared);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Resets the active radar mode's local filter thresholds back to its own preset defaults
    /// (preserving the inactive mode's independent parameters) AND clears the topbar keyword filter.
    pub fn reset_all_filters(&mut self, cx: &mut Context<Self>) {
        let defaults = self.radar_mode.default_filter_spec();
        self.filters = defaults.clone();
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters = defaults,
            RadarMode::FreshBreakout => self.fresh_mode_filters = defaults,
        }
        self.saved_status_filter = None;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::FiltersReset);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn set_local_keyword_filter(&mut self, keyword: &str, cx: &mut Context<Self>) {
        let trimmed = keyword.trim();
        if self.filters.keyword == trimmed {
            return;
        }
        trimmed.clone_into(&mut self.filters.keyword);
        match self.radar_mode {
            RadarMode::Outlier => trimmed.clone_into(&mut self.outlier_mode_filters.keyword),
            RadarMode::FreshBreakout => trimmed.clone_into(&mut self.fresh_mode_filters.keyword),
        }
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn set_search_language(&mut self, lang: impl Into<SharedString>, cx: &mut Context<Self>) {
        let next = lang.into();
        if self.search_lang == next {
            return;
        }
        self.search_lang = next;
        cx.notify();
    }

    /// Toggles whether YouTube Data API v3 Stage 1 `search.list` also queries `videoDuration=long`
    /// (`>20min` deep long-form videos) in addition to `medium` (`4..20min`), isolated per radar mode.
    pub fn set_include_long(&mut self, include_long: bool, cx: &mut Context<Self>) {
        if self.filters.include_long == include_long {
            return;
        }
        self.filters.include_long = include_long;
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters.include_long = include_long,
            RadarMode::FreshBreakout => self.fresh_mode_filters.include_long = include_long,
        }
        cx.emit(StoreEvent::FiltersSynced);
        cx.notify();
    }

    /// Center pane card click: select outlier -> wake Right Forensic Teardown Inspector.
    pub fn select_video(&mut self, outlier: Option<Arc<VideoOutlier>>, cx: &mut Context<Self>) {
        let same_video = match (&self.selected_video, &outlier) {
            (Some(a), Some(b)) => a.video_id == b.video_id,
            (None, None) => true,
            _ => false,
        };
        if same_video {
            return;
        }
        self.apply_selected_video(outlier, cx);
        cx.notify();
    }

    fn apply_selected_video(&mut self, outlier: Option<Arc<VideoOutlier>>, cx: &mut Context<Self>) {
        // Persist any settled materials/forensics for the outgoing video before switching.
        self.cache_active_inspection_snapshot();

        self.selected_video.clone_from(&outlier);
        self.active_materials = None;
        self.active_forensics = None;
        self.comments_state = CommentsLoadState::NotLoaded;
        self.transcript_state = TranscriptLoadState::NotLoaded;
        self.forensics_state = ForensicsLoadState::NotLoaded;
        self.materials_generation = self.materials_generation.wrapping_add(1);
        self.materials_revision = self.materials_revision.wrapping_add(1);
        let generation = self.materials_generation;

        let cached_session = outlier
            .as_ref()
            .and_then(|v| self.session_inspection_cache.get(&v.video_id).cloned());
        if let Some(ref snap) = cached_session {
            self.active_materials.clone_from(&snap.materials);
            self.active_forensics.clone_from(&snap.forensics);
            self.comments_state = snap.comments_state.clone();
            self.transcript_state = snap.transcript_state.clone();
            self.forensics_state = snap.forensics_state.clone();
            if let Some(v) = outlier.as_ref() {
                self.session_inspection_lru.retain(|k| k != &v.video_id);
                self.session_inspection_lru.push_back(v.video_id.clone());
            }
        }

        cx.emit(StoreEvent::VideoSelected(outlier.clone()));

        let Some(video) = outlier else {
            return;
        };

        let paths = self.paths.clone();
        let video_id = video.video_id.clone();
        let thumb_url = video.thumbnail_url.clone();
        let needs_thumb = video.local_thumb_path.is_none() && self.auto_network_fetch;
        let proxy_uri = self.proxy_uri.to_string();
        let auto_fetch_network = self.auto_network_fetch;

        // Instant 0ms synchronous return when this video's transcript or forensics is already warm
        // in the session cache (eliminating frame flashes and redundant SQLite/network lookups).
        if let Some(snap) = cached_session
            && (!matches!(snap.transcript_state, TranscriptLoadState::NotLoaded)
                || !matches!(snap.forensics_state, ForensicsLoadState::NotLoaded))
        {
            if snap.materials.is_some() {
                cx.emit(StoreEvent::MaterialsLoaded {
                    video_id: video_id.clone().into(),
                });
            }
            if snap.forensics.is_some() {
                cx.emit(StoreEvent::ForensicsLoaded {
                    video_id: video_id.clone().into(),
                });
            }
            if needs_thumb && !thumb_url.trim().is_empty() {
                cx.spawn(async move |this, cx| {
                    let hydrated_thumb = cx
                        .background_executor()
                        .spawn(async move {
                            build_proxied_agent(&proxy_uri).ok().and_then(|agent| {
                                fetch_or_cache_thumbnail(
                                    &agent,
                                    &paths.thumb_cache_dir(),
                                    &video_id,
                                    &thumb_url,
                                )
                                .ok()
                            })
                        })
                        .await;
                    if let Some(local_path) = hydrated_thumb {
                        let _ = this.update(cx, |store, cx| {
                            if let Some(cur) = store.selected_video.as_ref() {
                                let cur_id = cur.video_id.clone();
                                store.attach_hydrated_thumbnail(&cur_id, local_path, cx);
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }
            return;
        }

        cx.spawn(async move |this, cx| {
            let (cached_rec, cached_forensics, hydrated_thumb) = cx
                .background_executor()
                .spawn(async move {
                    let (rec, forensics) =
                        read_cached_teardown_and_forensics_blocking(&paths, &video_id)
                            .unwrap_or((None, None));
                    let thumb = if needs_thumb && !thumb_url.trim().is_empty() {
                        build_proxied_agent(&proxy_uri).ok().and_then(|agent| {
                            fetch_or_cache_thumbnail(
                                &agent,
                                &paths.thumb_cache_dir(),
                                &video_id,
                                &thumb_url,
                            )
                            .ok()
                        })
                    } else {
                        None
                    };
                    (rec, forensics, thumb)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.materials_generation != generation {
                    return;
                }
                let Some(current_video) = store.selected_video.clone() else {
                    return;
                };
                let current_vid = current_video.video_id.clone();

                if let Some(local_path) = hydrated_thumb {
                    store.attach_hydrated_thumbnail(&current_vid, local_path, cx);
                }

                let mut comments = Vec::new();
                let mut transcript = Vec::new();
                let mut fetched_at_unix = Utc::now().timestamp();
                let mut has_cached_transcript_record = false;
                let mut has_non_empty_transcript = false;

                if let Some(rec) = cached_rec {
                    fetched_at_unix = rec.fetched_at_unix;
                    if let Some(cached_comments) = rec.comments {
                        comments = cached_comments;
                        store.comments_state = CommentsLoadState::Loaded { from_cache: true };
                    }
                    if let Some(cached_transcript) = rec.transcript {
                        has_cached_transcript_record = true;
                        if cached_transcript.is_empty() {
                            // Negative cache hit: watch page previously confirmed no public captions.
                            store.transcript_state = TranscriptLoadState::Unavailable {
                                reason: store
                                    .locale
                                    .pick(
                                        "No public captions (SQLite cached · click Retry Extract to re-check)",
                                        "该视频无公开字幕（已离线缓存 · 如需复查可点「重试提取」）",
                                    )
                                    .into(),
                            };
                        } else {
                            transcript = cached_transcript;
                            has_non_empty_transcript = true;
                            store.transcript_state =
                                TranscriptLoadState::Loaded { from_cache: true };
                        }
                    }
                }

                if matches!(store.comments_state, CommentsLoadState::Loaded { .. })
                    || has_non_empty_transcript
                {
                    store.active_materials = Some(Arc::new(TeardownMaterials {
                        video_id: current_vid.clone(),
                        comments: comments.clone(),
                        transcript: transcript.clone(),
                        fetched_at_unix,
                    }));
                    store.materials_revision = store.materials_revision.wrapping_add(1);
                    cx.emit(StoreEvent::MaterialsLoaded {
                        video_id: current_vid.clone().into(),
                    });
                }

                let has_cached_forensics = cached_forensics.is_some();
                if let Some(mut ext) = cached_forensics {
                    reconcile_forensics_with_materials(
                        &mut ext,
                        &current_video,
                        &comments,
                        &transcript,
                    );
                    let has_heatmap = ext.heatmap.is_some();
                    store.active_forensics = Some(Arc::new(ext));
                    store.forensics_state = ForensicsLoadState::Loaded {
                        from_cache: true,
                        has_heatmap,
                    };
                    if !has_cached_transcript_record {
                        // Watch page was already fetched earlier (saving forensics) without finding captions;
                        // avoid infinite re-fetch loops on revisit (user can still click Retry Extract).
                        store.transcript_state = TranscriptLoadState::Unavailable {
                            reason: store
                                .locale
                                .pick(
                                    "No public captions found during previous fetch · Click Retry Extract to re-check",
                                    "上次抓取未检测到公开字幕 · 如需复查可点击「重试提取」",
                                )
                                .into(),
                        };
                    }
                    store.materials_revision = store.materials_revision.wrapping_add(1);
                    cx.emit(StoreEvent::ForensicsLoaded {
                        video_id: current_vid.clone().into(),
                    });
                }

                store.cache_active_inspection_snapshot();

                // Zero-quota background watch-page extraction ONLY on first visit when neither
                // transcript record nor forensics has been fetched/cached yet.
                if !has_cached_transcript_record && !has_cached_forensics && auto_fetch_network {
                    store.fetch_transcript_for_selected(false, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn attach_hydrated_thumbnail(
        &mut self,
        video_id: &str,
        local_path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let mut updated_selected: Option<Arc<VideoOutlier>> = None;
        for slot in &mut self.all_cached_outliers {
            if slot.video_id == video_id {
                let mut cloned = (**slot).clone();
                cloned.local_thumb_path = Some(local_path.clone());
                let arc = Arc::new(cloned);
                *slot = Arc::clone(&arc);
                updated_selected = Some(arc);
            }
        }
        for slot in &mut self.current_pack_outliers {
            if slot.video_id == video_id {
                let mut cloned = (**slot).clone();
                cloned.local_thumb_path = Some(local_path.clone());
                *slot = Arc::new(cloned);
            }
        }
        for slot in &mut self.bookmarked_outliers {
            if slot.video_id == video_id {
                let mut cloned = (**slot).clone();
                cloned.local_thumb_path = Some(local_path.clone());
                *slot = Arc::new(cloned);
            }
        }
        for prof in self.channel_dna_profiles.values_mut() {
            if prof.recent_uploads.iter().any(|u| u.video_id == video_id) {
                for upload in &mut Arc::make_mut(prof).recent_uploads {
                    if upload.video_id == video_id {
                        upload.local_thumb_path = Some(local_path.clone());
                    }
                }
            }
        }
        if let Some(ref sel) = self.selected_video
            && sel.video_id == video_id
        {
            let arc = updated_selected.unwrap_or_else(|| {
                let mut cloned = (**sel).clone();
                cloned.local_thumb_path = Some(local_path);
                Arc::new(cloned)
            });
            self.selected_video = Some(Arc::clone(&arc));
            cx.emit(StoreEvent::VideoSelected(Some(arc)));
        }
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
    }

    /// Reads cached Top 20 hot comments from SQLite `teardown_materials`, or fetches via
    /// `commentThreads.list` (1 quota unit) on `background_executor`, updates `quota_ledger`,
    /// and emits `StoreEvent::QuotaUpdated` so the TopBar quota capsule updates live.
    pub fn fetch_hot_comments_for_selected(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            return;
        };
        if matches!(self.comments_state, CommentsLoadState::Loading) {
            return;
        }
        if !force_refresh && matches!(self.comments_state, CommentsLoadState::Loaded { .. }) {
            return;
        }

        let paths = self.paths.clone();
        let generation = self.materials_generation;
        let video_id = video.video_id.clone();
        let proxy_uri = self.proxy_uri.to_string();

        self.comments_state = CommentsLoadState::Loading;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_hot_comments_job(&paths, &video_id, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.materials_generation != generation {
                    return;
                }
                let Some(current_vid) = store.selected_video.as_ref().map(|v| v.video_id.clone())
                else {
                    return;
                };

                match outcome {
                    Ok(HotCommentsJobOutcome::Loaded {
                        comments,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.quota = quota.clone();
                        store.comments_state = CommentsLoadState::Loaded { from_cache };

                        let existing_transcript = store
                            .active_materials
                            .as_ref()
                            .map_or_else(Vec::new, |m| m.transcript.clone());
                        store.active_materials = Some(Arc::new(TeardownMaterials {
                            video_id: current_vid.clone(),
                            comments: comments.clone(),
                            transcript: existing_transcript.clone(),
                            fetched_at_unix: Utc::now().timestamp(),
                        }));

                        // Re-bind cached retention peaks against newly arrived comment timestamps
                        if let Some(ref current_video) = store.selected_video
                            && let Some(ref existing_ext) = store.active_forensics
                            && existing_ext.video_id == current_vid
                        {
                            let mut updated_ext = (**existing_ext).clone();
                            reconcile_forensics_with_materials(
                                &mut updated_ext,
                                current_video,
                                &comments,
                                &existing_transcript,
                            );
                            let should_persist =
                                matches!(store.forensics_state, ForensicsLoadState::Loaded { .. });
                            let ext_for_disk = updated_ext.clone();
                            store.active_forensics = Some(Arc::new(updated_ext));
                            if should_persist {
                                let paths_bg = store.paths.clone();
                                cx.background_executor()
                                    .spawn(async move {
                                        if let Ok(conn) = open_db(&paths_bg.sqlite_db_path()) {
                                            let _ =
                                                upsert_video_forensics_ext(&conn, &ext_for_disk);
                                        }
                                    })
                                    .detach();
                            }
                        }

                        store.materials_revision = store.materials_revision.wrapping_add(1);
                        store.cache_active_inspection_snapshot();
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::MaterialsLoaded {
                            video_id: current_vid.into(),
                        });
                    }
                    Ok(HotCommentsJobOutcome::DisabledByCreator) => {
                        store.comments_state = CommentsLoadState::DisabledByCreator;
                        store.cache_active_inspection_snapshot();
                    }
                    Ok(HotCommentsJobOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        store.comments_state = CommentsLoadState::MissingApiKey;
                    }
                    Err(err) => {
                        store.comments_state = CommentsLoadState::Failed(format!("{err:#}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_forensics_job_outcome(
        &mut self,
        video_id: &str,
        outcome: ForensicsJobOutcome,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            ForensicsJobOutcome::Loaded {
                forensics,
                from_cache,
            } => {
                let has_heatmap = forensics.heatmap.is_some();
                self.forensics_state = ForensicsLoadState::Loaded {
                    from_cache,
                    has_heatmap,
                };
                self.active_forensics = Some(Arc::new(*forensics));
            }
            ForensicsJobOutcome::Degraded {
                offline_forensics,
                reason,
            } => {
                self.forensics_state = ForensicsLoadState::Degraded {
                    reason: reason.into(),
                };
                self.active_forensics = Some(Arc::new(*offline_forensics));
            }
        }
        self.materials_revision = self.materials_revision.wrapping_add(1);
        self.cache_active_inspection_snapshot();
        cx.emit(StoreEvent::ForensicsLoaded {
            video_id: video_id.to_owned().into(),
        });
    }

    /// Zero-quota background timeline transcript extraction (`00:00 - 00:45` Golden Hook auto-isolated)
    /// with SQLite `teardown_materials` caching and single-request watch-page `Most Replayed` /
    /// Storyboard extraction into `video_forensics_ext`.
    pub fn fetch_transcript_for_selected(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            return;
        };
        if matches!(self.transcript_state, TranscriptLoadState::Extracting) {
            return;
        }
        if !force_refresh && matches!(self.transcript_state, TranscriptLoadState::Loaded { .. }) {
            return;
        }

        let paths = self.paths.clone();
        let generation = self.materials_generation;
        let proxy_uri = self.proxy_uri.to_string();
        let preferred_lang = self.search_lang.to_string();
        let existing_comments = self
            .active_materials
            .as_ref()
            .filter(|m| m.video_id == video.video_id)
            .map_or_else(Vec::new, |m| m.comments.clone());
        let also_extract_forensics = force_refresh
            || matches!(
                self.forensics_state,
                ForensicsLoadState::NotLoaded | ForensicsLoadState::Degraded { .. }
            );

        self.transcript_state = TranscriptLoadState::Extracting;
        if also_extract_forensics {
            self.forensics_state = ForensicsLoadState::Loading;
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_transcript_job(
                        &paths,
                        &video,
                        &existing_comments,
                        &preferred_lang,
                        &proxy_uri,
                        force_refresh,
                        also_extract_forensics,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.materials_generation != generation {
                    return;
                }
                let Some(current_vid) = store.selected_video.as_ref().map(|v| v.video_id.clone())
                else {
                    return;
                };

                match outcome {
                    Ok(TranscriptJobOutcome::Loaded {
                        segments,
                        from_cache,
                        forensics,
                    }) => {
                        store.transcript_state = TranscriptLoadState::Loaded { from_cache };
                        let existing_comments = store
                            .active_materials
                            .as_ref()
                            .map_or_else(Vec::new, |m| m.comments.clone());
                        store.active_materials = Some(Arc::new(TeardownMaterials {
                            video_id: current_vid.clone(),
                            comments: existing_comments,
                            transcript: segments,
                            fetched_at_unix: Utc::now().timestamp(),
                        }));
                        store.materials_revision = store.materials_revision.wrapping_add(1);
                        cx.emit(StoreEvent::MaterialsLoaded {
                            video_id: current_vid.clone().into(),
                        });
                        if let Some(f_out) = forensics {
                            store.apply_forensics_job_outcome(&current_vid, f_out, cx);
                        }
                        store.cache_active_inspection_snapshot();
                    }
                    Ok(TranscriptJobOutcome::Unavailable { reason, forensics }) => {
                        // Friendly silent degradation (no error toast; Prompt Studio still works cleanly)
                        store.transcript_state = TranscriptLoadState::Unavailable {
                            reason: reason.into(),
                        };
                        if let Some(f_out) = forensics {
                            store.apply_forensics_job_outcome(&current_vid, f_out, cx);
                        } else if matches!(store.forensics_state, ForensicsLoadState::Loading) {
                            store.forensics_state = ForensicsLoadState::NotLoaded;
                        }
                        store.cache_active_inspection_snapshot();
                    }
                    Err(err) => {
                        store.transcript_state = TranscriptLoadState::Unavailable {
                            reason: format!("{err:#}").into(),
                        };
                        if matches!(store.forensics_state, ForensicsLoadState::Loading) {
                            store.forensics_state = ForensicsLoadState::Degraded {
                                reason: format!("{err:#}").into(),
                            };
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Lazy single-video fetcher for `Most Replayed` heatmap, Storyboard spec, optional `SponsorBlock`,
    /// offline `PacingTelemetry`, and production hints (0 YouTube Data API quota, persisted in
    /// SQLite `video_forensics_ext`). Strictly single-video on demand -- never called during list scans.
    pub fn fetch_forensics_for_selected(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            return;
        };
        if matches!(self.forensics_state, ForensicsLoadState::Loading) {
            return;
        }
        if !force_refresh && matches!(self.forensics_state, ForensicsLoadState::Loaded { .. }) {
            return;
        }

        let paths = self.paths.clone();
        let generation = self.materials_generation;
        let proxy_uri = self.proxy_uri.to_string();
        let (comments, transcript) = self
            .active_materials
            .as_ref()
            .filter(|m| m.video_id == video.video_id)
            .map_or_else(
                || (Vec::new(), Vec::new()),
                |m| (m.comments.clone(), m.transcript.clone()),
            );

        self.forensics_state = ForensicsLoadState::Loading;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_forensics_job(
                        &paths,
                        &video,
                        &comments,
                        &transcript,
                        &proxy_uri,
                        force_refresh,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.materials_generation != generation {
                    return;
                }
                let Some(current_vid) = store.selected_video.as_ref().map(|v| v.video_id.clone())
                else {
                    return;
                };

                match outcome {
                    Ok(job_outcome) => {
                        store.apply_forensics_job_outcome(&current_vid, job_outcome, cx);
                    }
                    Err(err) => {
                        store.forensics_state = ForensicsLoadState::Degraded {
                            reason: format!("{err:#}").into(),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Switches the Saved Bookmarks workflow status filter (`None` = All).
    pub fn set_saved_status_filter(
        &mut self,
        status: Option<StudyWorkflowStatus>,
        cx: &mut Context<Self>,
    ) {
        if self.saved_status_filter == status {
            return;
        }
        self.saved_status_filter = status;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Saves a creator's one-line takeaway note and workflow status for `video` with 0ms optimistic
    /// UI update and background SQLite persistence. Automatically bookmarks the video if a non-empty
    /// note or non-default workflow status (`Adaptable` / `Produced`) is set so the study note never
    /// disappears when transient scan cache expires.
    pub fn save_study_note(
        &mut self,
        video: &VideoOutlier,
        status: StudyWorkflowStatus,
        takeaway_note: &str,
        notify_toast: bool,
        cx: &mut Context<Self>,
    ) {
        let clean_note = takeaway_note.trim().to_owned();
        let existing_status = self.workflow_status_for(&video.video_id);
        let existing_note = self
            .study_notes
            .get(&video.video_id)
            .map_or("", |n| n.takeaway_note.as_str());
        let existing_tags = self
            .study_notes
            .get(&video.video_id)
            .map_or_default(|n| n.tags.clone());

        if existing_status == status && existing_note == clean_note {
            return;
        }

        let note_record = VideoStudyNote {
            video_id: video.video_id.clone(),
            workflow_status: status,
            takeaway_note: clean_note.clone(),
            tags: existing_tags,
            updated_at_unix: Utc::now().timestamp(),
        };

        if note_record.workflow_status == StudyWorkflowStatus::ToStudy
            && note_record.takeaway_note.is_empty()
            && note_record.tags.is_empty()
        {
            self.study_notes.remove(&video.video_id);
        } else {
            self.study_notes
                .insert(video.video_id.clone(), note_record.clone());
        }

        let auto_bookmarked = !video.is_bookmarked
            && (!clean_note.is_empty() || status != StudyWorkflowStatus::ToStudy);
        let mut updated_outlier_opt: Option<VideoOutlier> = None;

        if auto_bookmarked {
            let mut updated_record = video.clone();
            updated_record.is_bookmarked = true;
            let updated_arc = Arc::new(updated_record.clone());
            for slot in &mut self.all_cached_outliers {
                if slot.video_id == video.video_id {
                    *slot = Arc::clone(&updated_arc);
                }
            }
            for slot in &mut self.current_pack_outliers {
                if slot.video_id == video.video_id {
                    *slot = Arc::clone(&updated_arc);
                }
            }
            self.bookmarked_outliers
                .retain(|v| v.video_id != video.video_id);
            self.bookmarked_outliers.insert(0, Arc::clone(&updated_arc));
            if self
                .selected_video
                .as_ref()
                .is_some_and(|sel| sel.video_id == video.video_id)
            {
                self.selected_video = Some(updated_arc);
            }
            updated_outlier_opt = Some(updated_record);
        }

        self.study_notes_revision = self.study_notes_revision.wrapping_add(1);
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() && matches!(self.active_nav, NavTarget::SavedBookmarks) {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        cx.emit(StoreEvent::StudyNoteUpdated {
            video_id: video.video_id.clone().into(),
        });
        cx.emit(StoreEvent::OutliersUpdated);
        if notify_toast {
            let msg = if auto_bookmarked {
                match self.locale {
                    Locale::En => format!(
                        "Saved study note ({}) & added to Bookmarks.",
                        status.label(self.locale)
                    ),
                    Locale::ZhCn => format!(
                        "已保存复盘笔记（{}）并自动加入收藏。",
                        status.label(self.locale)
                    ),
                }
            } else {
                match self.locale {
                    Locale::En => format!("Updated study note ({}).", status.label(self.locale)),
                    Locale::ZhCn => format!("已更新复盘笔记（{}）。", status.label(self.locale)),
                }
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Success,
                message: msg.into(),
            });
        }
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    if let Some(ref bm) = updated_outlier_opt {
                        let _ = set_outlier_bookmarked(&conn, bm, true);
                    }
                    let _ = upsert_video_study_note(&conn, &note_record);
                }
            })
            .detach();
    }

    /// Toggles bookmark state on an outlier card (`Saved Bookmarks`) with 0ms optimistic UI update + async SQLite write.
    pub fn toggle_bookmark(&mut self, target: &VideoOutlier, cx: &mut Context<Self>) {
        let next_bookmarked = !target.is_bookmarked;
        let mut updated_record = target.clone();
        updated_record.is_bookmarked = next_bookmarked;
        let updated_arc = Arc::new(updated_record.clone());

        for slot in &mut self.all_cached_outliers {
            if slot.video_id == target.video_id {
                *slot = Arc::clone(&updated_arc);
            }
        }
        for slot in &mut self.current_pack_outliers {
            if slot.video_id == target.video_id {
                *slot = Arc::clone(&updated_arc);
            }
        }
        for prof in self.channel_dna_profiles.values_mut() {
            if prof
                .recent_uploads
                .iter()
                .any(|u| u.video_id == target.video_id)
            {
                for upload in &mut Arc::make_mut(prof).recent_uploads {
                    if upload.video_id == target.video_id {
                        upload.is_bookmarked = next_bookmarked;
                    }
                }
            }
        }

        if next_bookmarked {
            self.bookmarked_outliers
                .retain(|v| v.video_id != target.video_id);
            self.bookmarked_outliers.insert(0, Arc::clone(&updated_arc));
        } else {
            self.bookmarked_outliers
                .retain(|v| v.video_id != target.video_id);
        }

        if self
            .selected_video
            .as_ref()
            .is_some_and(|sel| sel.video_id == target.video_id)
        {
            self.selected_video = Some(Arc::clone(&updated_arc));
            cx.emit(StoreEvent::VideoSelected(self.selected_video.clone()));
        }

        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
        let toast_msg = if next_bookmarked {
            self.locale
                .pick("Saved outlier to Bookmarks.", "已收藏至爆款样板库。")
        } else {
            self.locale
                .pick("Removed from Saved Bookmarks.", "已从收藏库移除。")
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: toast_msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = set_outlier_bookmarked(&conn, &updated_record, next_bookmarked);
                }
            })
            .detach();
    }

    /// Adds or removes a channel entry from `Channel Watchlist` (`watched_channels`).
    pub fn toggle_watch_channel_entry(&mut self, entry: WatchedChannel, cx: &mut Context<Self>) {
        if self.is_channel_watched(&entry.channel_id) {
            let cid = entry.channel_id;
            self.remove_watched_channel_by_id(&cid, cx);
            return;
        }

        self.watched_channels
            .retain(|c| c.channel_id != entry.channel_id);
        self.watched_channels.insert(0, entry.clone());

        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg = self.locale.pick(
            "Added channel to Watchlist.",
            "已将该黑马频道加入追踪列表。",
        );
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = upsert_watched_channel(&conn, &entry);
                }
            })
            .detach();
    }

    /// Adds or removes a channel from `Channel Watchlist` (`watched_channels`).
    pub fn toggle_watch_channel_from_video(
        &mut self,
        video: &VideoOutlier,
        cx: &mut Context<Self>,
    ) {
        let default_group = self
            .watchlist_group_filter
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .unwrap_or("")
            .to_owned();
        let entry = WatchedChannel {
            channel_id: video.channel_id.clone(),
            channel_title: video.channel_title.clone(),
            channel_handle: video.channel_handle.clone(),
            subs: video.subs,
            median_views: video.median_views,
            group_name: default_group,
            added_at_unix: Utc::now().timestamp(),
        };
        self.toggle_watch_channel_entry(entry, cx);
    }

    pub fn remove_watched_channel_by_id(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let cid = channel_id.to_owned();
        self.watched_channels.retain(|c| c.channel_id != cid);
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg = self.locale.pick(
            "Removed channel from Watchlist.",
            "已从追踪列表移除该频道。",
        );
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = remove_watched_channel(&conn, &cid);
                }
            })
            .detach();
    }

    /// Hot-switches English <-> Simplified Chinese without reloading the window (`Contract 6`).
    pub fn toggle_locale(&mut self, cx: &mut Context<Self>) {
        self.locale = self.locale.toggle();
        self.settings.locale = self.locale;
        gpui_kit::component::set_locale(self.locale.gpui_code());
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::LocaleChanged(self.locale));
        cx.notify();
        cx.refresh_windows();
    }

    /// Hot-switches Dark <-> Light theme by inverting the currently rendered effective appearance
    /// (`TI-BC-05`) while restoring `14px * scale` typography & corner radius (`BC-10` / `TI-BC-02`).
    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.settings.theme = ThemePreference::toggle_from_effective(self.theme_mode.is_dark());
        self.theme_mode = apply_from_settings(&self.settings, self.paths.is_isolated, None, cx);
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.notify();
    }

    /// Re-evaluates the effective theme when macOS/Windows/Linux switches system appearance while
    /// Outspike is configured to `ThemePreference::System` (`TI-BC-05`).
    pub fn on_os_appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.theme != ThemePreference::System {
            return;
        }
        let next_mode =
            apply_from_settings(&self.settings, self.paths.is_isolated, Some(window), cx);
        self.theme_mode = next_mode;
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.notify();
    }

    /// Applies an in-memory live preview of `draft` (appearance, scale, radius, icon slot, locale)
    /// without writing `settings.json` or touching disk (`SettingsDialog` live preview & rollback).
    pub fn preview_settings_in_memory(
        &mut self,
        draft: AppSettings,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let locale_changed = self.locale != draft.locale;
        self.settings.locale = draft.locale;
        self.settings.theme = draft.theme;
        self.settings.theme_dark = draft.theme_dark;
        self.settings.theme_light = draft.theme_light;
        self.settings.ui_radius = draft.ui_radius;
        self.settings.ui_scale = draft.ui_scale;
        self.settings.app_icon = draft.app_icon;
        self.locale = draft.locale;

        gpui_kit::component::set_locale(self.locale.gpui_code());
        self.theme_mode = apply_from_settings(&self.settings, self.paths.is_isolated, window, cx);

        if locale_changed {
            cx.emit(StoreEvent::LocaleChanged(self.locale));
        }
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.notify();
        cx.refresh_windows();
    }

    /// Atomically commits all SettingsDialog preferences (proxy, API key presence, locale,
    /// appearance mode/theme, radius, scale, app icon) and persists `settings.json`.
    pub fn commit_all_settings(
        &mut self,
        mut next_settings: AppSettings,
        has_api_key: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        next_settings.window = self.settings.window.clone();
        let clean = next_settings.sanitized();
        let locale_changed = self.locale != clean.locale;
        let prev_my_channel = self.settings.my_channel_handle.clone();

        self.proxy_uri = clean.proxy_url.clone().into();
        self.locale = clean.locale;
        self.has_api_key = has_api_key;
        self.settings = clean;

        if self.settings.my_channel_handle != prev_my_channel {
            let next_handle = self.settings.my_channel_handle.trim().to_owned();
            if next_handle.is_empty() {
                for prof in self.channel_dna_profiles.values_mut() {
                    if prof.is_self_channel {
                        Arc::make_mut(prof).is_self_channel = false;
                    }
                }
                self.self_channel_id = None;
                let db_path = self.paths.sqlite_db_path();
                cx.background_executor()
                    .spawn(async move {
                        if let Ok(conn) = open_db(&db_path) {
                            let _ = set_self_channel_dna_flag(&conn, None);
                        }
                    })
                    .detach();
            } else {
                let matched_cid = self
                    .channel_dna_profiles
                    .values()
                    .find(|p| {
                        p.channel_id == next_handle
                            || p.channel_handle.eq_ignore_ascii_case(&next_handle)
                            || p.channel_handle
                                .trim_start_matches('@')
                                .eq_ignore_ascii_case(next_handle.trim_start_matches('@'))
                    })
                    .map(|p| p.channel_id.clone());
                if let Some(cid) = matched_cid {
                    for (id, prof) in &mut self.channel_dna_profiles {
                        Arc::make_mut(prof).is_self_channel = id == &cid;
                    }
                    self.self_channel_id = Some(cid.clone());
                    let db_path = self.paths.sqlite_db_path();
                    cx.background_executor()
                        .spawn(async move {
                            if let Ok(conn) = open_db(&db_path) {
                                let _ = set_self_channel_dna_flag(&conn, Some(&cid));
                            }
                        })
                        .detach();
                } else {
                    self.self_channel_id = None;
                }
            }
            cx.emit(StoreEvent::CreatorLabUpdated);
        }

        gpui_kit::component::set_locale(self.locale.gpui_code());
        self.theme_mode = apply_from_settings(&self.settings, self.paths.is_isolated, window, cx);
        self.persist_preferences_async(cx);

        if locale_changed {
            cx.emit(StoreEvent::LocaleChanged(self.locale));
        }
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.emit(StoreEvent::SettingsUpdated);
        cx.notify();
        cx.refresh_windows();
    }

    /// Updates proxy URI & API key presence after `SettingsDialog` save.
    pub fn apply_saved_settings(
        &mut self,
        proxy_uri: &SharedString,
        has_api_key: bool,
        cx: &mut Context<Self>,
    ) {
        self.proxy_uri = proxy_uri.clone();
        self.settings.proxy_url = proxy_uri.to_string();
        self.has_api_key = has_api_key;
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.notify();
    }

    /// Clears transient 24h API cache, unbookmarked scan hits, and local `.jpg` thumbnails while keeping Saved Bookmarks.
    pub fn clear_local_caches_adopted(&mut self, cx: &mut Context<Self>) {
        self.all_cached_outliers.retain(|v| v.is_bookmarked);
        self.current_pack_outliers.retain(|v| v.is_bookmarked);
        for slot in &mut self.all_cached_outliers {
            Arc::make_mut(slot).local_thumb_path = None;
        }
        for slot in &mut self.bookmarked_outliers {
            Arc::make_mut(slot).local_thumb_path = None;
        }
        for prof in self.channel_dna_profiles.values_mut() {
            for upload in &mut Arc::make_mut(prof).recent_uploads {
                upload.local_thumb_path = None;
            }
        }
        self.last_source_was_cache = false;
        self.pack_scan_snapshots.clear();
        self.pool_provenance_by_pack.clear();
        self.session_inspection_cache.clear();
        self.session_inspection_lru.clear();
        self.compare_selected_ids.retain(|id| {
            self.all_cached_outliers.iter().any(|v| v.video_id == *id)
                || self.bookmarked_outliers.iter().any(|v| v.video_id == *id)
        });
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::CachesCleared);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn persist_sidebar_and_inspector_visibility(
        &mut self,
        show_sidebar: bool,
        show_inspector: bool,
        cx: &mut Context<Self>,
    ) {
        self.settings.window.left_sidebar_collapsed = !show_sidebar;
        self.settings.window.right_inspector_open = show_inspector;
        self.persist_preferences_async(cx);
    }

    fn persist_preferences_async(&self, cx: &mut Context<Self>) {
        let snapshot = self.settings.clone();
        let path = self.paths.settings_file_path();
        cx.background_executor()
            .spawn(async move {
                let _ = save_settings_to(&path, &snapshot);
            })
            .detach();
    }

    fn selection_in_visible(&self) -> bool {
        let Some(ref sel) = self.selected_video else {
            return false;
        };
        self.visible_outliers
            .iter()
            .any(|item| item.video_id == sel.video_id)
    }

    fn filter_curated_pool_without_discovery_caps(
        pool: &[Arc<VideoOutlier>],
        spec: &FilterSpec,
        study_notes: &HashMap<String, VideoStudyNote>,
    ) -> Vec<Arc<VideoOutlier>> {
        let kw = spec.keyword.trim().to_ascii_lowercase();
        let mut items: Vec<Arc<VideoOutlier>> = pool
            .iter()
            .filter(|item| {
                if let Some(req_style) = spec.style
                    && item.content_style != req_style
                {
                    return false;
                }
                if !kw.is_empty() {
                    let title_match = item.title.to_ascii_lowercase().contains(&kw);
                    let ch_match = item.channel_title.to_ascii_lowercase().contains(&kw);
                    let note_match = study_notes
                        .get(&item.video_id)
                        .is_some_and(|n| n.takeaway_note.to_ascii_lowercase().contains(&kw));
                    if !(title_match || ch_match || note_match) {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();
        sort_outliers(&mut items, spec.sort_by);
        items
    }

    fn recompute_visible_snapshot(&mut self) {
        let mut effective_spec = self.filters.clone();
        effective_spec.pack_id = None;

        // Direct URL/ID or @handle inspection bypasses strict discovery caps (max_subs, min_multiplier,
        // max_age_days, per_channel cap) so creators can study any benchmark video or channel freely.
        if matches!(self.active_nav, NavTarget::AllOutliers) && self.active_direct_banner.is_some()
        {
            let direct_items = Self::filter_curated_pool_without_discovery_caps(
                &self.current_pack_outliers,
                &effective_spec,
                &self.study_notes,
            );
            let unique_channels: HashSet<&str> =
                direct_items.iter().map(|v| v.channel_id.as_str()).collect();
            self.visible_channel_count = unique_channels.len();
            self.visible_outliers = Vector::from(direct_items);
            return;
        }

        // Saved Bookmarks are explicitly curated by the user (including high-sub benchmark videos
        // inspected via Cmd+K URLs), so they must never be silently hidden by discovery thresholds.
        if matches!(self.active_nav, NavTarget::SavedBookmarks) {
            let status_scoped: Vec<Arc<VideoOutlier>> = match self.saved_status_filter {
                Some(req_status) => self
                    .bookmarked_outliers
                    .iter()
                    .filter(|v| self.workflow_status_for(&v.video_id) == req_status)
                    .cloned()
                    .collect(),
                None => self.bookmarked_outliers.clone(),
            };
            let saved_items = Self::filter_curated_pool_without_discovery_caps(
                &status_scoped,
                &effective_spec,
                &self.study_notes,
            );
            let unique_channels: HashSet<&str> =
                saved_items.iter().map(|v| v.channel_id.as_str()).collect();
            self.visible_channel_count = unique_channels.len();
            self.visible_outliers = Vector::from(saved_items);
            return;
        }

        // Watchlist tracks explicitly chosen benchmark creators (including >50K channels discovered
        // via Cmd+K @handle), so bypass discovery subs/multiplier caps and apply group, duration,
        // hourly recency, and user-chosen Watchlist sort.
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            let mut watched_ids: HashSet<&str> = HashSet::new();
            let mut watched_handles_lower: HashSet<String> = HashSet::new();
            for ch in self
                .watched_channels
                .iter()
                .filter(|c| self.channel_matches_watchlist_group(c))
            {
                if !ch.is_handle_stub() && !ch.channel_id.trim().is_empty() {
                    watched_ids.insert(ch.channel_id.as_str());
                }
                if ch.channel_handle.trim().starts_with('@') {
                    watched_handles_lower.insert(ch.channel_handle.trim().to_ascii_lowercase());
                } else if ch.is_handle_stub() {
                    watched_handles_lower.insert(ch.channel_id.trim().to_ascii_lowercase());
                }
            }
            let watched_pool: Vec<Arc<VideoOutlier>> = self
                .all_cached_outliers
                .iter()
                .filter(|v| {
                    watched_ids.contains(v.channel_id.as_str())
                        || (v.channel_handle.trim().starts_with('@')
                            && watched_handles_lower
                                .contains(&v.channel_handle.trim().to_ascii_lowercase()))
                })
                .filter(|v| {
                    self.watchlist_duration_mode
                        .matches_video(v.duration_sec, &v.title)
                })
                .filter(|v| {
                    self.watchlist_window_days
                        .is_none_or(|max_d| v.effective_age_hours() <= f64::from(max_d) * 24.0)
                })
                .cloned()
                .collect();
            let mut wl_spec = effective_spec;
            wl_spec.sort_by = self.watchlist_sort;
            let wl_items = Self::filter_curated_pool_without_discovery_caps(
                &watched_pool,
                &wl_spec,
                &self.study_notes,
            );
            let unique_channels: HashSet<&str> =
                wl_items.iter().map(|v| v.channel_id.as_str()).collect();
            self.visible_channel_count = unique_channels.len();
            self.visible_outliers = Vector::from(wl_items);
            return;
        }

        let source_pool: Vec<Arc<VideoOutlier>> = match &self.active_nav {
            NavTarget::AllOutliers => {
                if self.active_custom_query.is_some() {
                    self.current_pack_outliers.clone()
                } else {
                    self.all_cached_outliers.clone()
                }
            }
            NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist => {
                unreachable!("handled above without discovery caps")
            }
            NavTarget::CreatorLab(cid) => self
                .channel_dna_profiles
                .get(cid.as_ref())
                .map_or_else(Vec::new, |p| {
                    p.recent_uploads.iter().cloned().map(Arc::new).collect()
                }),
            NavTarget::RecentLookups | NavTarget::SwipeLibrary => Vec::new(),
            NavTarget::NichePack(pack_id) => {
                if !self.current_pack_outliers.is_empty()
                    && self
                        .current_pack_outliers
                        .first()
                        .is_some_and(|v| v.pack_id == pack_id.as_ref())
                {
                    self.current_pack_outliers.clone()
                } else {
                    self.all_cached_outliers
                        .iter()
                        .filter(|v| v.pack_id == pack_id.as_ref())
                        .cloned()
                        .collect()
                }
            }
        };

        let filtered = apply_local_filters(&source_pool, &effective_spec);
        let unique_channels: HashSet<&str> =
            filtered.iter().map(|v| v.channel_id.as_str()).collect();
        self.visible_channel_count = unique_channels.len();
        self.visible_outliers = Vector::from(filtered);
    }
}

fn load_cold_start_state(paths: &AppPaths) -> anyhow::Result<ColdStartPayload> {
    let _ = paths.ensure_dirs();
    let has_api_key = read_youtube_api_key_with_paths(paths).is_ok();
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();

    let conn = open_db(&db_path)?;
    // Prune stale >24h API response blobs on startup so SQLite does not grow without bound.
    if let Ok(purged) =
        purge_expired_api_cache(&conn, Utc::now().timestamp(), DEFAULT_CACHE_TTL_SECS)
        && purged > 0
    {
        tracing::info!(purged, "Purged expired api_cache entries on cold start");
    }
    let packs = list_niche_packs(&conn)?;
    let quota = read_today_pt_quota(&conn)?;
    let mut all_outliers = list_all_cached_outliers(&conn)?;
    hydrate_existing_local_thumbnails(&thumb_dir, &mut all_outliers);

    let mut bookmarked = list_bookmarked_outliers(&conn)?;
    hydrate_existing_local_thumbnails(&thumb_dir, &mut bookmarked);

    let watchlist = list_watched_channels(&conn)?;
    let study_notes = list_all_video_study_notes(&conn)?;
    let mut creator_profiles = list_channel_dna_profiles(&conn)?;
    for prof in &mut creator_profiles {
        let mut arcs: Vec<Arc<VideoOutlier>> =
            prof.recent_uploads.drain(..).map(Arc::new).collect();
        hydrate_existing_local_thumbnails(&thumb_dir, &mut arcs);
        prof.recent_uploads = arcs.into_iter().map(|a| (*a).clone()).collect();
    }
    let recent_lookups = list_recent_lookups(&conn, DEFAULT_RECENT_LOOKUPS_LIMIT)?;
    let swipe_atoms = search_swipe_atoms(&conn, None, None, None, 500)?;
    let pack_scan_snapshots = list_pack_scan_cache_timestamps(&conn).unwrap_or_default();

    Ok(ColdStartPayload {
        has_api_key,
        packs,
        quota,
        all_outliers,
        bookmarked,
        watchlist,
        study_notes,
        creator_profiles,
        recent_lookups,
        swipe_atoms,
        pack_scan_snapshots,
    })
}

fn format_stage_progress(stage: ScanStage, locale: Locale) -> SharedString {
    match stage {
        ScanStage::SearchingSeeds { current, total } => match locale {
            Locale::En => format!("1/5 Searching seeds ({current}/{total})...").into(),
            Locale::ZhCn => format!("1/5 检索种子句式 ({current}/{total})...").into(),
        },
        ScanStage::AuditingVideos { candidate_count } => match locale {
            Locale::En => format!("2/5 Auditing {candidate_count} videos...").into(),
            Locale::ZhCn => format!("2/5 批量核验 {candidate_count} 条候选长片...").into(),
        },
        ScanStage::FilteringChannels { channel_count } => match locale {
            Locale::En => format!("3/5 Filtering {channel_count} channels...").into(),
            Locale::ZhCn => format!("3/5 筛选 {channel_count} 个低粉频道...").into(),
        },
        ScanStage::MiningBaselines {
            small_channel_count,
        } => match locale {
            Locale::En => format!("4/5 Mining {small_channel_count} channel medians...").into(),
            Locale::ZhCn => format!("4/5 穿透 {small_channel_count} 个小号近15期中位数...").into(),
        },
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Background scan job explicitly captures isolated paths, pack config, dual-mode params, proxy, and progress slot without borrowing AppStore."
)]
fn execute_scan_job(
    paths: &AppPaths,
    pack: &NichePack,
    proxy_uri: &str,
    search_lang: &str,
    radar_mode: RadarMode,
    scan_filters: &FilterSpec,
    force_refresh: bool,
    allow_network: bool,
    locale: Locale,
    progress_slot: &Arc<Mutex<SharedString>>,
) -> anyhow::Result<ScanOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();

    let conn = open_db(&db_path)?;
    let norm_lang = search_lang.trim().to_ascii_lowercase();
    let effective_lang = if norm_lang.is_empty() {
        pack.default_lang.clone()
    } else {
        norm_lang
    };

    let params = ScanParams::for_pack_with_mode(pack, radar_mode, scan_filters, &effective_lang);
    let cache_pack_key = params.pack_scan_cache_key(pack, radar_mode, &effective_lang);
    let cache_ttl_secs = params.pack_scan_cache_ttl_secs();
    let now_unix = Utc::now().timestamp();

    if !force_refresh
        && let Some(mut cached) =
            load_cached_pack_outliers_at(&conn, &cache_pack_key, now_unix, cache_ttl_secs)?
    {
        hydrate_existing_local_thumbnails(&thumb_dir, &mut cached);
        let missing_thumbs = cached.iter().any(|v| v.local_thumb_path.is_none());
        if allow_network
            && missing_thumbs
            && let Ok(agent) = build_proxied_agent(proxy_uri)
        {
            let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut cached);
        }
        let fetched_at_unix = list_pack_scan_cache_timestamps(&conn)
            .ok()
            .and_then(|m| m.get(&cache_pack_key).copied())
            .unwrap_or(now_unix);
        let quota = read_today_pt_quota(&conn)?;
        return Ok(ScanOutcome::Loaded {
            outliers: cached,
            quota,
            from_cache: true,
            cache_pack_key,
            fetched_at_unix,
            params,
        });
    }

    if !allow_network {
        return Ok(ScanOutcome::MissingApiKey);
    }

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(ScanOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    // In Fresh Breakout mode on built-in packs, switch to 1--3 word high-recall topic seeds
    // tailored for `order=viewCount` while keeping pack.id / display names intact.
    let effective_pack = effective_pack_for_mode(pack, radar_mode);

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh { 0 } else { cache_ttl_secs };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut outliers, spent_entries) = run_four_stage_funnel_with_progress(
        &agent,
        &api_key,
        &effective_pack,
        &params,
        &mut sqlite_cache,
        |stage| {
            if let Ok(mut guard) = progress_slot.lock() {
                *guard = format_stage_progress(stage, locale);
            }
        },
    )?;

    commit_scan_results(&conn, &cache_pack_key, &outliers, &spent_entries)?;

    if !outliers.is_empty() {
        if let Ok(mut guard) = progress_slot.lock() {
            *guard = match locale {
                Locale::En => format!("5/5 Caching {} HD thumbnails...", outliers.len()).into(),
                Locale::ZhCn => format!("5/5 并发缓存 {} 张高清封面...", outliers.len()).into(),
            };
        }
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut outliers);
    }

    // Re-load from SQLite pack cache so existing bookmark flags on previously saved videos are preserved.
    if let Some(mut synced) = load_cached_pack_outliers_at(
        &conn,
        &cache_pack_key,
        Utc::now().timestamp(),
        cache_ttl_secs,
    )? {
        hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
        outliers = synced;
    }

    let quota = read_today_pt_quota(&conn)?;
    let fetched_at_unix = Utc::now().timestamp();
    Ok(ScanOutcome::Loaded {
        outliers,
        quota,
        from_cache: false,
        cache_pack_key,
        fetched_at_unix,
        params,
    })
}

fn execute_direct_video_job(
    paths: &AppPaths,
    video_id: &str,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<DirectVideoOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(DirectVideoOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh { 0 } else { 86_400 };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (outlier, spends) = inspect_single_video(&agent, &api_key, video_id, &mut sqlite_cache)?;
    let from_cache = spends.is_empty();
    let cache_key = format!("direct_video:{video_id}");
    let mut list = vec![outlier];
    commit_scan_results(&conn, &cache_key, &list, &spends)?;
    let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut list);

    if let Some(mut synced) = load_cached_pack_outliers(&conn, &cache_key)?
        && let Some(first) = synced.pop()
    {
        let mut arr = vec![first];
        hydrate_existing_local_thumbnails(&thumb_dir, &mut arr);
        list = arr;
    }

    let quota = read_today_pt_quota(&conn)?;
    let Some(final_outlier) = list.into_iter().next() else {
        anyhow::bail!("Direct video inspect returned empty record");
    };
    Ok(DirectVideoOutcome::Loaded {
        outlier: final_outlier,
        quota,
        from_cache,
    })
}

fn execute_direct_channel_job(
    paths: &AppPaths,
    channel_ref: &ChannelLookupRef,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<DirectChannelOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(DirectChannelOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh { 0 } else { 86_400 };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut result, spends) =
        scout_channel_uploads(&agent, &api_key, channel_ref, 20, &mut sqlite_cache)?;
    let from_cache = spends.is_empty();
    let cache_key = format!("direct_channel:{}", result.channel_id);
    commit_scan_results(&conn, &cache_key, &result.outliers, &spends)?;
    if !result.outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.outliers);
        if let Some(mut synced) = load_cached_pack_outliers(&conn, &cache_key)? {
            hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
            result.outliers = synced;
        }
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(DirectChannelOutcome::Loaded {
        result,
        quota,
        from_cache,
    })
}

fn execute_creator_lab_job(
    paths: &AppPaths,
    channel_ref: &ChannelLookupRef,
    is_self: bool,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<CreatorLabJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    // Check SQLite `channel_dna_profiles` first on non-forced ID lookup (0 API quota!)
    if !force_refresh
        && let ChannelLookupRef::Id(cid) = channel_ref
        && let Some(mut cached_prof) = get_channel_dna_profile(&conn, cid)?
        && Utc::now()
            .timestamp()
            .saturating_sub(cached_prof.last_synced_unix)
            <= DEFAULT_CACHE_TTL_SECS
    {
        if is_self && !cached_prof.is_self_channel {
            cached_prof.is_self_channel = true;
            set_self_channel_dna_flag(&conn, Some(cid))?;
        }
        let mut arcs: Vec<Arc<VideoOutlier>> =
            cached_prof.recent_uploads.drain(..).map(Arc::new).collect();
        hydrate_existing_local_thumbnails(&thumb_dir, &mut arcs);
        let missing_top = arcs.iter().take(20).any(|v| v.local_thumb_path.is_none());
        if missing_top && let Ok(agent) = build_proxied_agent(proxy_uri) {
            let mut top_slice: Vec<Arc<VideoOutlier>> = arcs.iter().take(20).cloned().collect();
            let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut top_slice);
            for (slot, updated) in arcs.iter_mut().take(20).zip(top_slice) {
                *slot = updated;
            }
        }
        cached_prof.recent_uploads = arcs.into_iter().map(|a| (*a).clone()).collect();
        let quota = read_today_pt_quota(&conn)?;
        return Ok(CreatorLabJobOutcome::Loaded {
            profile: Box::new(cached_prof),
            quota,
            from_cache: true,
        });
    }

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(CreatorLabJobOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh {
        0
    } else {
        DEFAULT_CACHE_TTL_SECS
    };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut profile, spends) =
        fetch_channel_dna_profile(&agent, &api_key, channel_ref, is_self, &mut sqlite_cache)?;
    let from_cache = spends.is_empty();

    // Preserve existing `is_self_channel` flag if user refreshes their own channel without passing `is_self = true`
    if !is_self
        && let Ok(Some(prev)) = get_channel_dna_profile(&conn, &profile.channel_id)
        && prev.is_self_channel
    {
        profile.is_self_channel = true;
    }

    let mut upload_arcs: Vec<Arc<VideoOutlier>> = profile
        .recent_uploads
        .iter()
        .cloned()
        .map(Arc::new)
        .collect();
    let cache_key = format!("creator_lab:{}", profile.channel_id);
    commit_scan_results(&conn, &cache_key, &upload_arcs, &spends)?;

    // Cache thumbnails for the 20 Packaging Wall covers concurrently over proxy
    if !upload_arcs.is_empty() {
        let mut wall_batch: Vec<Arc<VideoOutlier>> = upload_arcs.iter().take(20).cloned().collect();
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut wall_batch);
        for (slot, updated) in upload_arcs.iter_mut().take(20).zip(wall_batch) {
            *slot = updated;
        }
        hydrate_existing_local_thumbnails(&thumb_dir, &mut upload_arcs);
    }

    profile.recent_uploads = upload_arcs.into_iter().map(|a| (*a).clone()).collect();
    upsert_channel_dna_profile(&conn, &profile)?;

    // Re-sync bookmark flags from SQLite
    if let Ok(Some(mut persisted)) = get_channel_dna_profile(&conn, &profile.channel_id) {
        let mut synced_arcs: Vec<Arc<VideoOutlier>> =
            persisted.recent_uploads.drain(..).map(Arc::new).collect();
        hydrate_existing_local_thumbnails(&thumb_dir, &mut synced_arcs);
        persisted.recent_uploads = synced_arcs.into_iter().map(|a| (*a).clone()).collect();
        profile = persisted;
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(CreatorLabJobOutcome::Loaded {
        profile: Box::new(profile),
        quota,
        from_cache,
    })
}

fn execute_watchlist_refresh_job(
    paths: &AppPaths,
    watched: &[WatchedChannel],
    duration_mode: WatchlistDurationMode,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<WatchlistRefreshOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(WatchlistRefreshOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh {
        0
    } else {
        DEFAULT_CACHE_TTL_SECS
    };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut result, spends) = refresh_watchlist_channels(
        &agent,
        &api_key,
        watched,
        50,
        duration_mode,
        &mut sqlite_cache,
    )?;
    let from_cache = spends.is_empty();

    let _ = sync_watched_channels_resolving_stubs(&conn, watched, &result.updated_channels);
    commit_scan_results(
        &conn,
        "watchlist_weekly_radar",
        &result.recent_outliers,
        &spends,
    )?;

    if !result.recent_outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.recent_outliers);
        if let Some(mut synced) = load_cached_pack_outliers(&conn, "watchlist_weekly_radar")? {
            hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
            result.recent_outliers = synced;
        }
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(WatchlistRefreshOutcome::Loaded {
        result,
        quota,
        from_cache,
    })
}

fn execute_watchlist_rss_job(
    paths: &AppPaths,
    watched: &[WatchedChannel],
    duration_mode: WatchlistDurationMode,
    max_age_days: Option<u32>,
    proxy_uri: &str,
) -> anyhow::Result<WatchlistRefreshOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(WatchlistRefreshOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    // Bypass stale 24h read cache on `videos.list` so RSS Fast Scan always fetches live views & VPH
    // (1 quota unit per 50 videos; 0 units when RSS finds no in-window video IDs).
    let mut live_cache = SqliteApiCache::new(&conn).with_ttl_secs(0);

    let (mut result, spends) = fast_scan_watchlist_rss(
        &agent,
        &api_key,
        watched,
        duration_mode,
        max_age_days,
        &mut live_cache,
    )?;
    let from_cache = spends.is_empty();

    let _ = sync_watched_channels_resolving_stubs(&conn, watched, &result.updated_channels);
    commit_scan_results(
        &conn,
        "watchlist_rss_fast_radar",
        &result.recent_outliers,
        &spends,
    )?;

    if !result.recent_outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.recent_outliers);
        if let Some(mut synced) = load_cached_pack_outliers(&conn, "watchlist_rss_fast_radar")? {
            hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
            result.recent_outliers = synced;
        }
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(WatchlistRefreshOutcome::Loaded {
        result,
        quota,
        from_cache,
    })
}

fn execute_watchlist_import_resolve_job(
    paths: &AppPaths,
    requests: &[(ChannelLookupRef, String)],
    proxy_uri: &str,
) -> anyhow::Result<WatchlistImportResolveOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => {
            return Ok(WatchlistImportResolveOutcome::MissingApiKey);
        }
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(DEFAULT_CACHE_TTL_SECS);
    let (result, spends) =
        resolve_channels_for_watchlist(&agent, &api_key, requests, &mut sqlite_cache)?;

    if !result.resolved.is_empty() {
        upsert_watched_channels_batch(&conn, &result.resolved)?;
    }
    let now_utc = Utc::now();
    for entry in &spends {
        let _ = record_quota_spend_at(&conn, &entry.endpoint, entry.units, now_utc);
    }
    let quota = read_today_pt_quota(&conn)?;
    Ok(WatchlistImportResolveOutcome::Resolved { result, quota })
}

/// Clears local API cache + unbookmarked scan hits + `.jpg` thumbnail files on background executor.
pub fn clear_all_local_caches_blocking(paths: &AppPaths) -> anyhow::Result<u64> {
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    if db_path.exists() {
        let conn = open_db(&db_path)?;
        let _ = clear_transient_scan_cache(&conn)?;
        let _ = conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
    }
    let _ = clear_thumbnail_cache_dir(&thumb_dir)?;
    let _ = clear_thumbnail_cache_dir(&paths.storyboard_cache_dir())?;
    Ok(outspike_storage::thumb_cache::measure_local_cache_bytes(
        &db_path, &thumb_dir,
    ))
}

fn reconcile_forensics_with_materials(
    ext: &mut VideoForensicsExt,
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
) {
    if ext.chapters.is_empty() {
        ext.chapters = parse_description_chapters(&video.description, Some(video.duration_sec));
    }
    if !comments.is_empty() {
        ext.comment_insights = extract_comment_insights(comments, Some(video.duration_sec));
    }
    if !transcript.is_empty() {
        ext.pacing = compute_pacing_telemetry(transcript);
    }
    if ext.production_hints.is_empty() {
        ext.production_hints = extract_production_hints(video, &ext.chapters, transcript);
    }
    if let Some(ref mut curve) = ext.heatmap {
        bind_retention_peaks(curve, transcript, &ext.chapters, &ext.comment_insights);
    }
}

fn read_cached_teardown_and_forensics_blocking(
    paths: &AppPaths,
    video_id: &str,
) -> anyhow::Result<(Option<CachedTeardownRecord>, Option<VideoForensicsExt>)> {
    let db_path = paths.sqlite_db_path();
    if !db_path.exists() {
        return Ok((None, None));
    }
    let conn = open_db(&db_path)?;
    let rec = load_cached_teardown_record(&conn, video_id)?;
    let forensics = get_video_forensics_ext(&conn, video_id)?;
    Ok((rec, forensics))
}

fn execute_hot_comments_job(
    paths: &AppPaths,
    video_id: &str,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<HotCommentsJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh
        && let Some(rec) = load_cached_teardown_record(&conn, video_id)?
        && let Some(cached_comments) = rec.comments
    {
        let quota = read_today_pt_quota(&conn)?;
        return Ok(HotCommentsJobOutcome::Loaded {
            comments: cached_comments,
            quota,
            from_cache: true,
        });
    }

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(HotCommentsJobOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let client = YouTubeApiClient::new(&agent, &api_key)?;

    let api_res = if force_refresh {
        let mut noop = NoopApiCache;
        client.comment_threads_list(video_id, 20, &mut noop)
    } else {
        let mut sqlite_cache = SqliteApiCache::new(&conn);
        client.comment_threads_list(video_id, 20, &mut sqlite_cache)
    };

    match api_res {
        Ok((comments, spend)) => {
            if let Some(entry) = spend {
                record_quota_spend_at(&conn, &entry.endpoint, entry.units, Utc::now())?;
            }
            save_hot_comments(&conn, video_id, &comments)?;
            let quota = read_today_pt_quota(&conn)?;
            Ok(HotCommentsJobOutcome::Loaded {
                comments,
                quota,
                from_cache: false,
            })
        }
        Err(CoreError::YoutubeApi { ref reason, .. })
            if reason.eq_ignore_ascii_case("commentsDisabled") =>
        {
            Ok(HotCommentsJobOutcome::DisabledByCreator)
        }
        Err(err) => Err(err.into()),
    }
}

fn execute_transcript_job(
    paths: &AppPaths,
    video: &VideoOutlier,
    comments: &[HotComment],
    preferred_lang: &str,
    proxy_uri: &str,
    force_refresh: bool,
    also_extract_forensics: bool,
) -> anyhow::Result<TranscriptJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh
        && let Some(rec) = load_cached_teardown_record(&conn, &video.video_id)?
        && let Some(cached_transcript) = rec.transcript
    {
        let cached_forensics = if also_extract_forensics {
            get_video_forensics_ext(&conn, &video.video_id)?.map(|mut ext| {
                reconcile_forensics_with_materials(&mut ext, video, comments, &cached_transcript);
                ForensicsJobOutcome::Loaded {
                    forensics: Box::new(ext),
                    from_cache: true,
                }
            })
        } else {
            None
        };
        if cached_transcript.is_empty() {
            return Ok(TranscriptJobOutcome::Unavailable {
                reason: "No public captions (SQLite cached · click Retry Extract to re-check)"
                    .to_owned(),
                forensics: cached_forensics,
            });
        }
        return Ok(TranscriptJobOutcome::Loaded {
            segments: cached_transcript,
            from_cache: true,
            forensics: cached_forensics,
        });
    }

    let agent = build_proxied_agent(proxy_uri)?;
    let bundle = fetch_video_transcript_with_watch_html(
        &agent,
        &video.video_id,
        preferred_lang,
        proxy_uri,
        true,
    );

    let resolved_segments = match &bundle.transcript {
        Ok(segs) if !segs.is_empty() => {
            save_transcript(&conn, &video.video_id, segs)?;
            segs.as_slice()
        }
        Ok(_) | Err(CoreError::TranscriptUnavailable(_)) if bundle.watch_html.is_some() => {
            // Negative-cache confirmed captionless uploads when YouTube watch page was reachable
            // so switching back to this video never loops on repeated network requests.
            save_transcript(&conn, &video.video_id, &[])?;
            &[]
        }
        _ => &[],
    };

    let forensics_outcome = if also_extract_forensics {
        if let Some(ref html) = bundle.watch_html {
            let signals = extract_watch_page_signals_from_html(html, Some(video.duration_sec));
            let sponsor_segments = fetch_sponsor_segments(&agent, &video.video_id);
            let ext = build_video_forensics_ext(
                video,
                comments,
                resolved_segments,
                Some(signals),
                sponsor_segments,
                Utc::now().timestamp(),
            );
            upsert_video_forensics_ext(&conn, &ext)?;
            Some(ForensicsJobOutcome::Loaded {
                forensics: Box::new(ext),
                from_cache: false,
            })
        } else {
            let offline = build_video_forensics_ext(
                video,
                comments,
                resolved_segments,
                None,
                Vec::new(),
                Utc::now().timestamp(),
            );
            Some(ForensicsJobOutcome::Degraded {
                offline_forensics: Box::new(offline),
                reason: bundle
                    .watch_page_error
                    .unwrap_or_else(|| "Watch page unavailable".to_owned()),
            })
        }
    } else {
        None
    };

    match bundle.transcript {
        Ok(segments) if !segments.is_empty() => Ok(TranscriptJobOutcome::Loaded {
            segments,
            from_cache: false,
            forensics: forensics_outcome,
        }),
        Ok(_) => Ok(TranscriptJobOutcome::Unavailable {
            reason: "Video caption track contained zero spoken lines.".to_owned(),
            forensics: forensics_outcome,
        }),
        Err(CoreError::TranscriptUnavailable(msg)) => Ok(TranscriptJobOutcome::Unavailable {
            reason: msg,
            forensics: forensics_outcome,
        }),
        Err(err) => Ok(TranscriptJobOutcome::Unavailable {
            reason: err.to_string(),
            forensics: forensics_outcome,
        }),
    }
}

fn execute_forensics_job(
    paths: &AppPaths,
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<ForensicsJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh && let Some(mut cached) = get_video_forensics_ext(&conn, &video.video_id)? {
        reconcile_forensics_with_materials(&mut cached, video, comments, transcript);
        return Ok(ForensicsJobOutcome::Loaded {
            forensics: Box::new(cached),
            from_cache: true,
        });
    }

    let agent = build_proxied_agent(proxy_uri)?;
    let report = fetch_video_forensics_ext(&agent, video, comments, transcript);
    if report.watch_page_fetched {
        upsert_video_forensics_ext(&conn, &report.forensics)?;
        Ok(ForensicsJobOutcome::Loaded {
            forensics: Box::new(report.forensics),
            from_cache: false,
        })
    } else {
        Ok(ForensicsJobOutcome::Degraded {
            offline_forensics: Box::new(report.forensics),
            reason: report
                .watch_page_error
                .unwrap_or_else(|| "Watch page unavailable".to_owned()),
        })
    }
}
