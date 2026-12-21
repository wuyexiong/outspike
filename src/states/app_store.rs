use crate::theme::{apply_from_settings, theme_mode_from_pref};
use chrono::{Local, Utc};
use gpui_kit::component::{ThemeMode, notification::NotificationType};
use gpui_kit::{App, AppContext, Context, Entity, EventEmitter, Global, SharedString, Window};
use imbl::Vector;
use outspike_core::{
    CoreError,
    export::{ExportFormat, build_export_filename},
    i18n::{Locale, PRIMARY_MOD},
    models::{
        FilterSpec, HotComment, NichePack, QuotaStatus, ScanParams, StudyWorkflowStatus,
        TeardownMaterials, TranscriptSegment, VideoOutlier, VideoStudyNote, WatchedChannel,
    },
    niche_presets::{
        CURATED_PACK_ICONS, PACK_INDIE_SAAS, builtin_niche_packs, contains_forbidden_emoji,
        generate_custom_pack_id,
    },
    scoring::{apply_local_filters, sort_outliers},
    transcript::fetch_video_transcript,
    youtube_api::{
        ChannelLookupRef, ChannelScoutResult, NoopApiCache, QuickSearchTarget, ScanStage,
        YouTubeApiClient, build_proxied_agent, inspect_single_video, parse_quick_search_target,
        run_four_stage_funnel_with_progress, scout_channel_uploads,
    },
};
use outspike_storage::{
    StorageError,
    db::{
        CachedTeardownRecord, DEFAULT_CACHE_TTL_SECS, SqliteApiCache, clear_transient_scan_cache,
        commit_scan_results, delete_custom_niche_pack, list_all_cached_outliers,
        list_all_video_study_notes, list_bookmarked_outliers, list_niche_packs,
        list_watched_channels, load_cached_pack_outliers, load_cached_teardown_record, open_db,
        purge_expired_api_cache, read_today_pt_quota, record_quota_spend_at,
        remove_watched_channel, reset_builtin_niche_packs, save_hot_comments, save_transcript,
        set_outlier_bookmarked, upsert_custom_niche_pack, upsert_video_study_note,
        upsert_watched_channel,
    },
    exporter::{write_outlier_export_file, write_outlier_export_to_path},
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    settings::{AppSettings, ThemePreference, save_settings_to},
    thumb_cache::{
        clear_thumbnail_cache_dir, fetch_or_cache_thumbnail, hydrate_existing_local_thumbnails,
        populate_outlier_thumbnails,
    },
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavTarget {
    AllOutliers,
    SavedBookmarks,
    ChannelWatchlist,
    NichePack(SharedString),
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
    StudyNoteUpdated {
        video_id: SharedString,
    },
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

enum HotCommentsJobOutcome {
    Loaded {
        comments: Vec<HotComment>,
        quota: QuotaStatus,
        from_cache: bool,
    },
    DisabledByCreator,
    MissingApiKey,
}

enum TranscriptJobOutcome {
    Loaded {
        segments: Vec<TranscriptSegment>,
        from_cache: bool,
    },
    Unavailable(String),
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
    pub filters: FilterSpec,
    all_cached_outliers: Vec<Arc<VideoOutlier>>,
    current_pack_outliers: Vec<Arc<VideoOutlier>>,
    pub bookmarked_outliers: Vec<Arc<VideoOutlier>>,
    pub watched_channels: Vec<WatchedChannel>,
    pub study_notes: HashMap<String, VideoStudyNote>,
    pub saved_status_filter: Option<StudyWorkflowStatus>,
    pub study_notes_revision: u64,
    pub pack_hit_counts: HashMap<String, usize>,
    /// Filtered & sorted O(1)-cloneable snapshot read directly by 120Hz `RadarGridView::render()`.
    pub visible_outliers: Vector<Arc<VideoOutlier>>,
    pub visible_channel_count: usize,
    pub last_source_was_cache: bool,
    pub selected_video: Option<Arc<VideoOutlier>>,
    pub active_materials: Option<Arc<TeardownMaterials>>,
    pub comments_state: CommentsLoadState,
    pub transcript_state: TranscriptLoadState,
    pub materials_revision: u64,
    pub quota: QuotaStatus,
    pub last_export_path: Option<std::path::PathBuf>,
    pub scanning: bool,
    pub scan_progress_label: SharedString,
    /// Monotonic request token: discards stale background scan results when user switches packs quickly.
    scan_generation: u64,
    /// Monotonic request token: discards stale background comment/transcript fetches on rapid card clicks.
    materials_generation: u64,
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
            filters: FilterSpec::default(),
            all_cached_outliers: Vec::new(),
            current_pack_outliers: Vec::new(),
            bookmarked_outliers: Vec::new(),
            watched_channels: Vec::new(),
            study_notes: HashMap::new(),
            saved_status_filter: None,
            study_notes_revision: 0,
            pack_hit_counts: HashMap::new(),
            visible_outliers: Vector::new(),
            visible_channel_count: 0,
            last_source_was_cache: false,
            selected_video: None,
            active_materials: None,
            comments_state: CommentsLoadState::NotLoaded,
            transcript_state: TranscriptLoadState::NotLoaded,
            materials_revision: 0,
            quota: QuotaStatus::default(),
            last_export_path: None,
            scanning: false,
            scan_progress_label: SharedString::default(),
            scan_generation: 0,
            materials_generation: 0,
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
        self.watched_channels
            .iter()
            .any(|ch| ch.channel_id == channel_id)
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
        cx.emit(StoreEvent::MaterialsLoaded {
            video_id: video_id.to_owned().into(),
        });
        cx.notify();
    }

    pub fn is_auto_network_fetch_enabled(&self) -> bool {
        self.auto_network_fetch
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
                    if store.all_cached_outliers.is_empty() {
                        store.all_cached_outliers = payload.all_outliers;
                    }
                    if store.bookmarked_outliers.is_empty() {
                        store.bookmarked_outliers = payload.bookmarked;
                    }
                    if store.watched_channels.is_empty() {
                        store.watched_channels = payload.watchlist;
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
            if self.filters.max_subs != pack.default_max_subs {
                self.filters.max_subs = pack.default_max_subs;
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
        let clean_max_subs = draft.default_max_subs.max(1_000);

        draft = NichePack {
            id: pack_id.clone(),
            name_en,
            name_zh,
            icon: valid_icon,
            queries: clean_queries,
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
        self.filters.max_subs = clean_max_subs;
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

    /// Triggered by sidebar `Scout Active Pack` button or `Cmd+R` (`RefreshRadar`).
    pub fn scout_active_pack(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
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
            let should_force = force_refresh || !self.current_pack_outliers.is_empty();
            self.scan_generation = self.scan_generation.wrapping_add(1);
            let generation = self.scan_generation;
            self.spawn_scan_pipeline(pack, should_force, true, generation, cx);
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
                self.scout_channel_direct(ChannelLookupRef::Handle(handle), false, cx);
            }
            QuickSearchTarget::ChannelId(cid) => {
                self.scout_channel_direct(ChannelLookupRef::Id(cid), false, cx);
            }
            QuickSearchTarget::Keyword(clean) => {
                let clean_kw: SharedString = clean.into();
                self.scout_custom_keyword_inner(&clean_kw, false, cx);
            }
        }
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
        self.merge_scanned_outliers(std::slice::from_ref(&outlier));
        self.current_pack_outliers = vec![Arc::clone(&outlier)];
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        self.apply_selected_video(Some(outlier), cx);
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
        let max_subs = self.filters.max_subs;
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
                        max_subs,
                        force_refresh,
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
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store.merge_scanned_outliers(&outliers);
                        if is_custom_blitz || store.active_pack_id.as_ref() == scanned_pack_id {
                            store.current_pack_outliers = outliers;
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
        self.filters = next;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::CachesCleared);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Resets all local filter thresholds AND clears the topbar keyword filter (`StoreEvent::FiltersReset`).
    pub fn reset_all_filters(&mut self, cx: &mut Context<Self>) {
        self.filters = FilterSpec::default();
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
        self.selected_video.clone_from(&outlier);
        self.active_materials = None;
        self.comments_state = CommentsLoadState::NotLoaded;
        self.transcript_state = TranscriptLoadState::NotLoaded;
        self.materials_generation = self.materials_generation.wrapping_add(1);
        self.materials_revision = self.materials_revision.wrapping_add(1);
        let generation = self.materials_generation;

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

        cx.spawn(async move |this, cx| {
            let (cached_rec, hydrated_thumb) = cx
                .background_executor()
                .spawn(async move {
                    let rec = read_cached_teardown_record_blocking(&paths, &video_id)
                        .ok()
                        .flatten();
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
                    (rec, thumb)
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

                if let Some(local_path) = hydrated_thumb {
                    store.attach_hydrated_thumbnail(&current_vid, local_path, cx);
                }

                let mut comments = Vec::new();
                let mut transcript = Vec::new();
                let mut fetched_at_unix = Utc::now().timestamp();
                let mut has_cached_transcript = false;

                if let Some(rec) = cached_rec {
                    fetched_at_unix = rec.fetched_at_unix;
                    if let Some(cached_comments) = rec.comments {
                        comments = cached_comments;
                        store.comments_state = CommentsLoadState::Loaded { from_cache: true };
                    }
                    if let Some(cached_transcript) = rec.transcript
                        && !cached_transcript.is_empty()
                    {
                        transcript = cached_transcript;
                        has_cached_transcript = true;
                        store.transcript_state = TranscriptLoadState::Loaded { from_cache: true };
                    }
                }

                if matches!(store.comments_state, CommentsLoadState::Loaded { .. })
                    || has_cached_transcript
                {
                    store.active_materials = Some(Arc::new(TeardownMaterials {
                        video_id: current_vid.clone(),
                        comments,
                        transcript,
                        fetched_at_unix,
                    }));
                    store.materials_revision = store.materials_revision.wrapping_add(1);
                    cx.emit(StoreEvent::MaterialsLoaded {
                        video_id: current_vid.into(),
                    });
                }

                // Zero-quota background transcript extraction when not yet cached in SQLite
                if !has_cached_transcript && auto_fetch_network {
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
                            comments,
                            transcript: existing_transcript,
                            fetched_at_unix: Utc::now().timestamp(),
                        }));
                        store.materials_revision = store.materials_revision.wrapping_add(1);
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::MaterialsLoaded {
                            video_id: current_vid.into(),
                        });
                    }
                    Ok(HotCommentsJobOutcome::DisabledByCreator) => {
                        store.comments_state = CommentsLoadState::DisabledByCreator;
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

    /// Zero-quota background timeline transcript extraction (`00:00 - 00:45` Golden Hook auto-isolated)
    /// with SQLite `teardown_materials` caching and clean degradation when a video lacks open captions.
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
        let video_id = video.video_id.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let preferred_lang = self.search_lang.to_string();

        self.transcript_state = TranscriptLoadState::Extracting;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_transcript_job(
                        &paths,
                        &video_id,
                        &preferred_lang,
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
                    Ok(TranscriptJobOutcome::Loaded {
                        segments,
                        from_cache,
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
                            video_id: current_vid.into(),
                        });
                    }
                    Ok(TranscriptJobOutcome::Unavailable(reason)) => {
                        // Friendly silent degradation (no error toast; Prompt Studio still works cleanly)
                        store.transcript_state = TranscriptLoadState::Unavailable {
                            reason: reason.into(),
                        };
                    }
                    Err(err) => {
                        store.transcript_state = TranscriptLoadState::Unavailable {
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
        let entry = WatchedChannel {
            channel_id: video.channel_id.clone(),
            channel_title: video.channel_title.clone(),
            channel_handle: video.channel_handle.clone(),
            subs: video.subs,
            median_views: video.median_views,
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

        self.proxy_uri = clean.proxy_url.clone().into();
        self.locale = clean.locale;
        self.has_api_key = has_api_key;
        self.settings = clean;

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
        self.last_source_was_cache = false;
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

        let source_pool: Vec<Arc<VideoOutlier>> = match &self.active_nav {
            NavTarget::AllOutliers => {
                if self.active_custom_query.is_some() {
                    self.current_pack_outliers.clone()
                } else {
                    self.all_cached_outliers.clone()
                }
            }
            NavTarget::SavedBookmarks => unreachable!("handled above without discovery caps"),
            NavTarget::ChannelWatchlist => {
                let watched_ids: HashSet<&str> = self
                    .watched_channels
                    .iter()
                    .map(|c| c.channel_id.as_str())
                    .collect();
                self.all_cached_outliers
                    .iter()
                    .filter(|v| watched_ids.contains(v.channel_id.as_str()))
                    .cloned()
                    .collect()
            }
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

    Ok(ColdStartPayload {
        has_api_key,
        packs,
        quota,
        all_outliers,
        bookmarked,
        watchlist,
        study_notes,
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
    reason = "Background scan job explicitly captures isolated paths, pack config, proxy, and progress slot without borrowing AppStore."
)]
fn execute_scan_job(
    paths: &AppPaths,
    pack: &NichePack,
    proxy_uri: &str,
    search_lang: &str,
    max_subs_override: u64,
    force_refresh: bool,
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
    let cache_pack_key = if effective_lang.eq_ignore_ascii_case("en") {
        pack.id.clone()
    } else {
        format!("{}:{}", pack.id, effective_lang)
    };

    if !force_refresh && let Some(mut cached) = load_cached_pack_outliers(&conn, &cache_pack_key)? {
        hydrate_existing_local_thumbnails(&thumb_dir, &mut cached);
        let missing_thumbs = cached.iter().any(|v| v.local_thumb_path.is_none());
        if missing_thumbs && let Ok(agent) = build_proxied_agent(proxy_uri) {
            let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut cached);
        }
        let quota = read_today_pt_quota(&conn)?;
        return Ok(ScanOutcome::Loaded {
            outliers: cached,
            quota,
            from_cache: true,
        });
    }

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(ScanOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let mut params = if pack.id.starts_with("custom:") {
        ScanParams::for_custom_query(&effective_lang)
    } else {
        let mut p = ScanParams::for_pack(pack);
        p.lang.clone_from(&effective_lang);
        p.allow_non_en = !effective_lang.eq_ignore_ascii_case("en");
        p
    };
    params.max_subs = max_subs_override.max(pack.default_max_subs);

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh { 0 } else { 86_400 };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut outliers, spent_entries) = run_four_stage_funnel_with_progress(
        &agent,
        &api_key,
        pack,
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
    if let Some(mut synced) = load_cached_pack_outliers(&conn, &cache_pack_key)? {
        hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
        outliers = synced;
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(ScanOutcome::Loaded {
        outliers,
        quota,
        from_cache: false,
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
    Ok(outspike_storage::thumb_cache::measure_local_cache_bytes(
        &db_path, &thumb_dir,
    ))
}

fn read_cached_teardown_record_blocking(
    paths: &AppPaths,
    video_id: &str,
) -> anyhow::Result<Option<CachedTeardownRecord>> {
    let db_path = paths.sqlite_db_path();
    if !db_path.exists() {
        return Ok(None);
    }
    let conn = open_db(&db_path)?;
    Ok(load_cached_teardown_record(&conn, video_id)?)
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
    video_id: &str,
    preferred_lang: &str,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<TranscriptJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh
        && let Some(rec) = load_cached_teardown_record(&conn, video_id)?
        && let Some(cached_transcript) = rec.transcript
        && !cached_transcript.is_empty()
    {
        return Ok(TranscriptJobOutcome::Loaded {
            segments: cached_transcript,
            from_cache: true,
        });
    }

    let agent = build_proxied_agent(proxy_uri)?;
    match fetch_video_transcript(&agent, video_id, preferred_lang, proxy_uri, true) {
        Ok(segments) if !segments.is_empty() => {
            save_transcript(&conn, video_id, &segments)?;
            Ok(TranscriptJobOutcome::Loaded {
                segments,
                from_cache: false,
            })
        }
        Ok(_) => Ok(TranscriptJobOutcome::Unavailable(
            "Video caption track contained zero spoken lines.".to_owned(),
        )),
        Err(CoreError::TranscriptUnavailable(msg)) => Ok(TranscriptJobOutcome::Unavailable(msg)),
        Err(err) => Ok(TranscriptJobOutcome::Unavailable(err.to_string())),
    }
}
