mod compare_export;
mod creator_lab;
mod forensics;
mod forensics_workers;
mod notes_swipes;
mod packs_settings;
mod pools;
mod scan_filters;
mod scan_jobs;
mod settings_prefs;
mod test_seeds;
mod video_detail;
mod watchlist;
mod watchlist_jobs;

use pools::HiddenVideoDbQueue;
pub use scan_filters::DiscoveryModeContext;
use settings_prefs::SettingsSaveQueue;
pub use settings_prefs::clear_all_local_caches_blocking;
use watchlist_jobs::WatchlistDbQueue;

use crate::theme::theme_mode_from_pref;
use chrono::Utc;
use gpui_kit::component::{ThemeMode, notification::NotificationType};
use gpui_kit::{App, AppContext, Context, Entity, EventEmitter, Global, SharedString};
use imbl::Vector;
use outspike_core::{
    creator_lab::ChannelDnaProfile,
    export::ExportFormat,
    i18n::Locale,
    models::{
        FilterSpec, NichePack, QuotaStatus, RadarMode, RadarViewMode, RecentLookup, SearchOrder,
        SortBy, StudyWorkflowStatus, SwipeAtom, TeardownMaterials, VideoOutlier, VideoStudyNote,
        WatchedChannel, WatchlistDurationMode,
    },
    niche_presets::{PACK_INDIE_SAAS, builtin_niche_packs},
    retention::VideoForensicsExt,
    scoring::format_compact_views,
};
use outspike_storage::{
    db::{
        DEFAULT_CACHE_TTL_SECS, DEFAULT_RECENT_LOOKUPS_LIMIT, PersistedOutlierEntry,
        list_all_video_study_notes, list_channel_dna_profiles, list_hidden_video_ids,
        list_niche_packs, list_pack_scan_cache_timestamps, list_persisted_outlier_entries,
        list_recent_lookups, list_watched_channels, open_db, purge_expired_api_cache,
        purge_stale_quota_ledger, read_today_pt_quota, search_swipe_atoms,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    settings::AppSettings,
    thumb_cache::{hydrate_existing_local_thumbnails, hydrate_existing_local_thumbnails_plain},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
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

/// Niche Pack scope within a primary discovery workbench (`OutlierScout` or `FreshBreakouts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PackScope {
    /// Union across all already-scanned packs in the current discovery mode's isolated pool (`[全部 N]`).
    #[default]
    AllScanned,
    /// Single focused Niche Pack (`indie_saas`, `tech_ai`, `user_*`, etc.).
    Pack(SharedString),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavTarget {
    /// Primary Intent 1: Low-subscriber Outlier Scout (`<=50K` subs, `>=3.5x` median, `90d-180d`).
    OutlierScout,
    /// Primary Intent 2: Short-window Fresh Breakouts (`24h-14d`, open subs, `VPH` sorted).
    FreshBreakouts,
    /// Primary Intent 3: Tracked Channel Watchlist (`0-quota RSS` + group monitoring).
    ChannelWatchlist,
    SavedBookmarks,
    /// Dedicated Creator Lab channel DNA view (`""` when opening unbound `My Channel` setup).
    CreatorLab(SharedString),
    /// Recent `Cmd+K` lookups (last 20 non-bookmarked videos, channels, and keyword searches).
    RecentLookups,
    /// Atomic Swipe Library (`swipe_atoms`: hooks, title formulas, thumbnail frames, peak clips).
    SwipeLibrary,
    /// Dedicated full-width Focused Video Detail Studio for a single video ID.
    VideoDetail(SharedString),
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
    persisted_entries: Vec<PersistedOutlierEntry>,
    bookmarked: Vec<Arc<VideoOutlier>>,
    watchlist: Vec<WatchedChannel>,
    study_notes: HashMap<String, VideoStudyNote>,
    creator_profiles: Vec<ChannelDnaProfile>,
    recent_lookups: Vec<RecentLookup>,
    swipe_atoms: Vec<SwipeAtom>,
    pack_scan_snapshots: HashMap<String, i64>,
    hidden_video_ids: Vec<String>,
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

pub struct AppStore {
    pub paths: AppPaths,
    pub settings: AppSettings,
    pub locale: Locale,
    pub theme_mode: ThemeMode,
    pub proxy_uri: SharedString,
    pub has_api_key: bool,
    pub search_lang: SharedString,
    pub active_nav: NavTarget,
    pub detail_return_nav: NavTarget,
    pub creator_lab_return_nav: NavTarget,
    pub detail_context_ids: Vec<String>,
    pub outlier_scope: PackScope,
    pub fresh_scope: PackScope,
    pub active_pack_id: SharedString,
    pub active_custom_query: Option<SharedString>,
    pub active_direct_banner: Option<DirectInspectBanner>,
    pub packs: Arc<[NichePack]>,
    pub radar_mode: RadarMode,
    pub radar_view_mode: RadarViewMode,
    pub outlier_view_mode: RadarViewMode,
    pub fresh_view_mode: RadarViewMode,
    pub non_discovery_view_mode: RadarViewMode,
    pub filters: FilterSpec,
    outlier_mode_filters: FilterSpec,
    fresh_mode_filters: FilterSpec,
    pub pack_scan_snapshots: HashMap<String, i64>,
    pub pool_provenance_by_mode_pack: HashMap<(RadarMode, String), PoolScanProvenance>,
    pub(super) outlier_pool: Vec<Arc<VideoOutlier>>,
    pub(super) fresh_pool: Vec<Arc<VideoOutlier>>,
    pub(super) known_outliers: Vec<Arc<VideoOutlier>>,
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
    pub watchlist_focused_channel_id: Option<String>,
    pub watchlist_duration_mode: WatchlistDurationMode,
    pub watchlist_refreshing: bool,
    pub watchlist_rss_refreshing: bool,
    pub watchlist_importing: bool,
    pub(super) pending_watchlist_resolves:
        Vec<(outspike_core::youtube_api::ChannelLookupRef, String)>,
    pub last_watchlist_export_path: Option<std::path::PathBuf>,
    watchlist_db_queue: Arc<std::sync::Mutex<WatchlistDbQueue>>,
    pub outlier_pack_counts: HashMap<String, usize>,
    pub fresh_pack_counts: HashMap<String, usize>,
    /// Filtered & sorted O(1)-cloneable snapshot read directly by 120Hz `RadarGridView::render()`.
    pub visible_outliers: Vector<Arc<VideoOutlier>>,
    pub visible_outliers_arc: Arc<Vec<Arc<VideoOutlier>>>,
    pub visible_revision: u64,
    pub visible_channel_count: usize,
    /// Persistent user-hidden video IDs (`hidden_videos` table) filtered out across all channels & views.
    pub hidden_video_ids: HashSet<String>,
    /// When `true`, list views temporarily display only hidden videos in the current view for restoration.
    pub show_hidden_videos: bool,
    /// Ordered IDs of hidden videos belonging to the active view/filter scope.
    pub visible_hidden_ids: Vec<String>,
    hidden_db_queue: Arc<std::sync::Mutex<HiddenVideoDbQueue>>,
    settings_save_queue: Arc<std::sync::Mutex<SettingsSaveQueue>>,
    pub(super) cold_start_hydrated: bool,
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
    pub(super) pack_scanning: bool,
    pub scan_progress_label: SharedString,
    /// Monotonic request token: discards stale background scan results when user switches packs quickly.
    scan_generation: u64,
    /// Monotonic request token: discards stale background comment/transcript fetches on rapid card clicks.
    materials_generation: u64,
    /// Monotonic request token: discards stale background Creator Lab fetches on rapid channel switches.
    creator_lab_generation: u64,
    /// Monotonic counter incremented on custom pack CRUD so cold-start hydration never clobbers newer edits.
    packs_mutation_epoch: u64,
    /// Monotonic counter incremented whenever credentials change so background tasks never overwrite newer API key state.
    pub(super) credentials_epoch: u64,
    /// Monotonic sequence counter ordering async clipboard assembly tasks so slower earlier tasks never clobber newer copies.
    pub(super) clipboard_copy_seq: u64,
    /// Shared atomic epoch incremented at the start of Clear Caches so in-flight background jobs discard stale writes.
    pub(super) cache_clear_epoch: Arc<AtomicU64>,
    /// Enabled in desktop runtime; disabled in smoke tests and synthetic headless unit tests.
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
        outspike_core::i18n::set_active_ui_locale(locale);
        let theme_mode = theme_mode_from_pref(settings.theme);
        let proxy_uri: SharedString = settings.proxy_url.clone().into();
        let builtin = builtin_niche_packs();

        let outlier_view_mode = settings.outlier_view_mode;
        let fresh_view_mode = settings.fresh_view_mode;
        let cache_clear_epoch = Arc::new(AtomicU64::new(0));
        let auto_network_fetch = !crate::platform::os::is_smoke_test();

        let store = Self {
            paths: paths.clone(),
            settings,
            locale,
            theme_mode,
            proxy_uri,
            has_api_key: false,
            search_lang: SharedString::new_static("en"),
            active_nav: NavTarget::OutlierScout,
            detail_return_nav: NavTarget::OutlierScout,
            creator_lab_return_nav: NavTarget::OutlierScout,
            detail_context_ids: Vec::new(),
            outlier_scope: PackScope::AllScanned,
            fresh_scope: PackScope::AllScanned,
            active_pack_id: SharedString::new_static(PACK_INDIE_SAAS),
            active_custom_query: None,
            active_direct_banner: None,
            packs: Arc::from(builtin),
            radar_mode: RadarMode::Outlier,
            radar_view_mode: outlier_view_mode,
            outlier_view_mode,
            fresh_view_mode,
            non_discovery_view_mode: RadarViewMode::Grid,
            filters: FilterSpec::default(),
            outlier_mode_filters: FilterSpec::default(),
            fresh_mode_filters: RadarMode::FreshBreakout.default_filter_spec(),
            pack_scan_snapshots: HashMap::new(),
            pool_provenance_by_mode_pack: HashMap::new(),
            outlier_pool: Vec::new(),
            fresh_pool: Vec::new(),
            known_outliers: Vec::new(),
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
            watchlist_focused_channel_id: None,
            watchlist_duration_mode: WatchlistDurationMode::LongformOnly,
            watchlist_refreshing: false,
            watchlist_rss_refreshing: false,
            watchlist_importing: false,
            pending_watchlist_resolves: Vec::new(),
            last_watchlist_export_path: None,
            watchlist_db_queue: Arc::new(std::sync::Mutex::new(WatchlistDbQueue::default())),
            outlier_pack_counts: HashMap::new(),
            fresh_pack_counts: HashMap::new(),
            visible_outliers: Vector::new(),
            visible_outliers_arc: Arc::new(Vec::new()),
            visible_revision: 0,
            visible_channel_count: 0,
            hidden_video_ids: HashSet::new(),
            show_hidden_videos: false,
            visible_hidden_ids: Vec::new(),
            hidden_db_queue: Arc::new(std::sync::Mutex::new(HiddenVideoDbQueue::default())),
            settings_save_queue: Arc::new(std::sync::Mutex::new(SettingsSaveQueue::default())),
            cold_start_hydrated: false,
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
            pack_scanning: false,
            scan_progress_label: SharedString::default(),
            scan_generation: 0,
            materials_generation: 0,
            creator_lab_generation: 0,
            packs_mutation_epoch: 0,
            credentials_epoch: 0,
            clipboard_copy_seq: 0,
            cache_clear_epoch: Arc::clone(&cache_clear_epoch),
            auto_network_fetch,
        };

        Self::spawn_initial_hydration(paths, 0, 0, cx);
        store
    }

    pub fn set_auto_network_fetch(&mut self, enabled: bool) {
        self.auto_network_fetch = enabled;
    }

    pub fn saved_bookmarks_count(&self) -> usize {
        self.bookmarked_outliers
            .iter()
            .filter(|v| !self.hidden_video_ids.contains(&v.video_id))
            .count()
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

    pub(super) fn current_cache_clear_epoch(&self) -> u64 {
        self.cache_clear_epoch.load(Ordering::Acquire)
    }

    pub(super) fn sync_scanning_flag(&mut self) {
        self.scanning =
            self.pack_scanning || self.watchlist_refreshing || self.watchlist_rss_refreshing;
    }

    pub(super) fn record_creator_lab_return_nav(&mut self) {
        if !matches!(
            self.active_nav,
            NavTarget::CreatorLab(_) | NavTarget::VideoDetail(_)
        ) {
            self.creator_lab_return_nav = self.active_nav.clone();
        }
    }

    pub fn navigate_back_from_creator_lab(&mut self, cx: &mut Context<Self>) {
        let target = match &self.creator_lab_return_nav {
            NavTarget::CreatorLab(_) | NavTarget::VideoDetail(_) => NavTarget::OutlierScout,
            other => other.clone(),
        };
        self.select_discover_nav(target, cx);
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

    pub const fn is_auto_network_fetch_enabled(&self) -> bool {
        self.auto_network_fetch
    }

    /// Translates background storage/API errors into localized UI copy and resets `has_api_key`
    /// whenever the local encrypted vault fails AEAD decryption (`StorageError::Crypto`).
    pub(super) fn resolve_background_job_error(
        &mut self,
        err: &anyhow::Error,
        cred_epoch: u64,
    ) -> SharedString {
        if matches!(
            err.downcast_ref::<outspike_storage::StorageError>(),
            Some(outspike_storage::StorageError::Crypto(_))
        ) {
            if self.credentials_epoch == cred_epoch {
                self.has_api_key = false;
            }
            return outspike_core::i18n::tr::radar::toast_vault_decrypt_failed(
                self.locale,
                outspike_core::i18n::PRIMARY_MOD,
            )
            .into();
        }
        format!("{err:#}").into()
    }

    fn spawn_initial_hydration(
        paths: AppPaths,
        clear_epoch: u64,
        cred_epoch: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { load_cold_start_state(&paths) })
                .await;

            let _ = this.update(cx, |store, cx| match loaded {
                Ok(payload) => {
                    if store.credentials_epoch == cred_epoch {
                        store.has_api_key = payload.has_api_key;
                    }
                    if store.packs_mutation_epoch == 0 && !payload.packs.is_empty() {
                        store.packs = Arc::from(payload.packs);
                        cx.emit(StoreEvent::PacksUpdated);
                    }
                    store.quota = payload.quota.clone();
                    let transient_cache_valid = store.current_cache_clear_epoch() == clear_epoch;
                    if transient_cache_valid {
                        for (k, ts) in payload.pack_scan_snapshots {
                            store.pack_scan_snapshots.entry(k).or_insert(ts);
                        }
                    }
                    if !payload.hidden_video_ids.is_empty() {
                        store.hidden_video_ids.extend(payload.hidden_video_ids);
                        let before_cmp = store.compare_selected_ids.len();
                        store
                            .compare_selected_ids
                            .retain(|id| !store.hidden_video_ids.contains(id));
                        if store.compare_selected_ids.len() != before_cmp {
                            cx.emit(StoreEvent::CompareSelectionChanged);
                        }
                    }
                    if transient_cache_valid && !payload.persisted_entries.is_empty() {
                        let mut seen_out: HashSet<String> = store
                            .outlier_pool
                            .iter()
                            .map(|v| v.video_id.clone())
                            .collect();
                        let mut seen_fresh: HashSet<String> = store
                            .fresh_pool
                            .iter()
                            .map(|v| v.video_id.clone())
                            .collect();
                        let mut seen_known: HashSet<String> = store
                            .known_outliers
                            .iter()
                            .map(|v| v.video_id.clone())
                            .collect();
                        for entry in payload.persisted_entries {
                            if entry.pools.in_outlier_pool
                                && seen_out.insert(entry.outlier.video_id.clone())
                            {
                                store.outlier_pool.push(Arc::clone(&entry.outlier));
                            }
                            if entry.pools.in_fresh_pool
                                && seen_fresh.insert(entry.outlier.video_id.clone())
                            {
                                store.fresh_pool.push(Arc::clone(&entry.outlier));
                            }
                            if seen_known.insert(entry.outlier.video_id.clone()) {
                                store.known_outliers.push(entry.outlier);
                            }
                        }
                    }
                    if !payload.bookmarked.is_empty() {
                        let mut seen_bm: HashSet<String> = store
                            .bookmarked_outliers
                            .iter()
                            .map(|v| v.video_id.clone())
                            .collect();
                        for bm in payload.bookmarked {
                            if seen_bm.insert(bm.video_id.clone()) {
                                store.bookmarked_outliers.push(bm);
                            }
                        }
                    }
                    if !payload.watchlist.is_empty() {
                        if store.watched_channels.is_empty() {
                            store.watched_channels = payload.watchlist;
                        } else {
                            let _ = store.merge_updated_watched_channels(payload.watchlist);
                        }
                    }
                    if !payload.recent_lookups.is_empty() {
                        let mut added_lookup = false;
                        for entry in payload.recent_lookups {
                            if !store
                                .recent_lookups
                                .iter()
                                .any(|existing| existing.lookup_key == entry.lookup_key)
                                && store.recent_lookups.len() < DEFAULT_RECENT_LOOKUPS_LIMIT
                            {
                                store.recent_lookups.push(entry);
                                added_lookup = true;
                            }
                        }
                        if added_lookup {
                            cx.emit(StoreEvent::RecentLookupsUpdated);
                        }
                    }
                    if !payload.swipe_atoms.is_empty() {
                        let mut seen_atoms: HashSet<String> =
                            store.swipe_atoms.iter().map(|a| a.id.clone()).collect();
                        let mut added_atom = false;
                        for atom in payload.swipe_atoms {
                            if seen_atoms.insert(atom.id.clone()) {
                                store.swipe_atoms.push(atom);
                                added_atom = true;
                            }
                        }
                        if added_atom {
                            store.swipe_atoms.sort_by(|a, b| {
                                b.created_at_unix
                                    .cmp(&a.created_at_unix)
                                    .then_with(|| a.id.cmp(&b.id))
                            });
                            cx.emit(StoreEvent::SwipeAtomsUpdated);
                        }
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
                    store.cold_start_hydrated = true;
                    store.last_source_was_cache =
                        !store.outlier_pool.is_empty() || !store.fresh_pool.is_empty();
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
}

fn load_cold_start_state(paths: &AppPaths) -> anyhow::Result<ColdStartPayload> {
    let _ = paths.ensure_dirs();
    let has_api_key = read_youtube_api_key_with_paths(paths).is_ok();
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();

    let conn = open_db(&db_path)?;
    let now_utc = Utc::now();
    // Prune stale >24h API response blobs and historical PT quota rows on startup so SQLite stays compact.
    if let Ok(purged) = purge_expired_api_cache(&conn, now_utc.timestamp(), DEFAULT_CACHE_TTL_SECS)
        && purged > 0
    {
        tracing::info!(purged, "Purged expired api_cache entries on cold start");
    }
    let _ = purge_stale_quota_ledger(&conn, now_utc);

    let packs = list_niche_packs(&conn)?;
    let quota = read_today_pt_quota(&conn)?;
    let persisted_raw = list_persisted_outlier_entries(&conn)?;
    let mut pools_vec = Vec::with_capacity(persisted_raw.len());
    let mut outlier_arcs = Vec::with_capacity(persisted_raw.len());
    for entry in persisted_raw {
        pools_vec.push(entry.pools);
        outlier_arcs.push(entry.outlier);
    }
    // Single `read_dir` pass while each `Arc` still has `strong_count == 1` (zero `VideoOutlier` deep clones).
    hydrate_existing_local_thumbnails(&thumb_dir, &mut outlier_arcs);

    let mut bookmarked = Vec::new();
    let mut persisted_entries = Vec::with_capacity(outlier_arcs.len());
    for (outlier, pools) in outlier_arcs.into_iter().zip(pools_vec) {
        if outlier.is_bookmarked {
            bookmarked.push(Arc::clone(&outlier));
        }
        persisted_entries.push(PersistedOutlierEntry { outlier, pools });
    }

    let watchlist = list_watched_channels(&conn)?;
    let study_notes = list_all_video_study_notes(&conn)?;
    let mut creator_profiles = list_channel_dna_profiles(&conn)?;
    for prof in &mut creator_profiles {
        hydrate_existing_local_thumbnails_plain(&thumb_dir, &mut prof.recent_uploads);
    }
    let recent_lookups = list_recent_lookups(&conn, DEFAULT_RECENT_LOOKUPS_LIMIT)?;
    let swipe_atoms = search_swipe_atoms(&conn, None, None, None, 500)?;
    let pack_scan_snapshots = list_pack_scan_cache_timestamps(&conn).unwrap_or_default();
    let hidden_video_ids = list_hidden_video_ids(&conn).unwrap_or_default();

    Ok(ColdStartPayload {
        has_api_key,
        packs,
        quota,
        persisted_entries,
        bookmarked,
        watchlist,
        study_notes,
        creator_profiles,
        recent_lookups,
        swipe_atoms,
        pack_scan_snapshots,
        hidden_video_ids,
    })
}
