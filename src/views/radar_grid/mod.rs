mod banners_empty;
mod compact_table;
mod compare_bar;
mod filter_bar;
mod scope_bar;
mod shadowbox_bar;
mod watchlist_banner;
mod watchlist_roster;

pub use self::compact_table::TableLayoutMetrics;
pub use self::filter_bar::FilterOption;
pub use self::shadowbox_bar::compute_shadowbox_insert_indices;
pub use self::watchlist_roster::{WatchlistHealthFilter, WatchlistRosterSort};

use self::compact_table::CompactTableRenderProps;
use self::filter_bar::{
    build_lang_options, build_max_subs_options, build_min_mult_options, build_per_channel_options,
    build_sort_options, build_style_options, build_window_options,
};
use self::scope_bar::ScopeBarProps;
use self::shadowbox_bar::{GridSlot, GridSlotRenderCtx};
use self::watchlist_banner::WatchlistBannerProps;
use self::watchlist_roster::{
    WATCHLIST_ROSTER_NARROW_WIDTH, WATCHLIST_ROSTER_WIDTH, WatchlistRosterProps,
    WatchlistRosterState,
};
use crate::components::CardLayoutMetrics;
use crate::image_cache::{BoundedImageCache, BoundedImageCacheConfig};
use crate::states::{DirectInspectBanner, GlobalStore, NavTarget, PackScope, StoreEvent};
use crate::theme::{
    OutspikePalette, SIDEBAR_DEFAULT_WIDTH, card_radius, scaled_px, ui_scale_factor,
};
use gpui_kit::component::{
    IndexPath, VirtualListScrollHandle, h_flex,
    input::{InputEvent, InputState},
    select::SelectState,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render, SharedString, Size, Styled as _, Subscription, TestSupportExt as _, Window,
    point, px, size,
};
use outspike_core::models::{
    ContentStyle, FilterSpec, RadarMode, RadarViewMode, SortBy, StudyWorkflowStatus,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

const MIN_CARD_WIDTH: f32 = 252.0;
pub(super) const SHADOWBOX_180PX_CARD_WIDTH: f32 = 180.0;
pub(super) const GRID_GAP: Pixels = px(14.0);
const GRID_PAD_X: f32 = 32.0;

pub(super) type StudyBadgesMap = HashMap<String, (StudyWorkflowStatus, bool)>;
pub(super) type WatchedLookupPair = (Arc<HashSet<String>>, Arc<HashSet<String>>);

pub struct RadarGridView {
    scroll_handle: VirtualListScrollHandle,
    last_list_identity: (NavTarget, PackScope),
    thumb_cache: Entity<BoundedImageCache>,
    measured_viewport_width: Option<Pixels>,
    cached_shape: (usize, usize, i32, i32, i32, bool),
    cached_card_layout: CardLayoutMetrics,
    row_sizes: Rc<Vec<Size<Pixels>>>,
    cached_table_shape: (usize, i32, i32),
    cached_table_layout: TableLayoutMetrics,
    table_row_sizes: Rc<Vec<Size<Pixels>>>,
    cached_study_badges: Option<(u64, Arc<StudyBadgesMap>)>,
    cached_watched_sets: Option<WatchedLookupPair>,
    cached_plain_grid_slots: Option<(u64, Arc<Vec<GridSlot>>)>,
    max_subs_select: Entity<SelectState<Vec<FilterOption<u64>>>>,
    min_mult_select: Entity<SelectState<Vec<FilterOption<u32>>>>,
    lang_select: Entity<SelectState<Vec<FilterOption<SharedString>>>>,
    window_select: Entity<SelectState<Vec<FilterOption<u32>>>>,
    per_channel_select: Entity<SelectState<Vec<FilterOption<usize>>>>,
    style_select: Entity<SelectState<Vec<FilterOption<Option<ContentStyle>>>>>,
    sort_select: Entity<SelectState<Vec<FilterOption<SortBy>>>>,
    // Step 3.1: 180px Feed Shadow-Boxing (Cover x Title Blind-Test Sandbox)
    shadowbox_open: bool,
    shadowbox_180px_mode: bool,
    shadowbox_blind_mode: bool,
    shadowbox_shuffle_seed: u64,
    shadowbox_image_path: Option<PathBuf>,
    shadowbox_title_a: Entity<InputState>,
    shadowbox_title_b: Entity<InputState>,
    last_watchlist_scope: (Option<String>, Option<String>),
    wl_roster: WatchlistRosterState,
    _subscriptions: Vec<Subscription>,
}

impl RadarGridView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let (initial_locale, initial_identity, initial_wl_scope) = {
            let s = store_entity.read(cx);
            (
                s.locale,
                (s.effective_list_nav().clone(), s.active_scope().clone()),
                (
                    s.watchlist_group_filter.clone(),
                    s.watchlist_focused_channel_id.clone(),
                ),
            )
        };
        let thumb_cache = BoundedImageCache::new(BoundedImageCacheConfig::grid_thumbnails(), cx);

        let max_subs_select = cx.new(|cx| {
            SelectState::new(
                build_max_subs_options(),
                Some(IndexPath::default().row(3)), // Default: <= 50K
                window,
                cx,
            )
        });
        let min_mult_select = cx.new(|cx| {
            SelectState::new(
                build_min_mult_options(),
                Some(IndexPath::default().row(2)), // Default: >= 3.5x
                window,
                cx,
            )
        });
        let lang_select = cx.new(|cx| {
            SelectState::new(
                build_lang_options(),
                Some(IndexPath::default().row(0)), // Default: EN
                window,
                cx,
            )
        });
        let window_select = cx.new(|cx| {
            SelectState::new(
                build_window_options(),
                Some(IndexPath::default().row(2)), // Default: 180d
                window,
                cx,
            )
        });
        let per_channel_select = cx.new(|cx| {
            SelectState::new(
                build_per_channel_options(),
                Some(IndexPath::default().row(1)), // Default: Max 2
                window,
                cx,
            )
        });
        let style_select = cx.new(|cx| {
            SelectState::new(
                build_style_options(),
                Some(IndexPath::default().row(0)), // Default: All
                window,
                cx,
            )
        });
        let sort_select = cx.new(|cx| {
            SelectState::new(
                build_sort_options(),
                Some(IndexPath::default().row(0)), // Default: TeardownPriority
                window,
                cx,
            )
        });

        let shadowbox_title_a = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(Self::shadowbox_title_a_placeholder(initial_locale))
                .clean_on_escape()
        });
        let shadowbox_title_b = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(Self::shadowbox_title_b_placeholder(initial_locale))
                .clean_on_escape()
        });

        let mut subscriptions = Vec::with_capacity(12);
        let wl_roster = WatchlistRosterState::new(initial_locale, window, cx, &mut subscriptions);

        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| match event {
                StoreEvent::LocaleChanged(locale) => {
                    this.shadowbox_title_a.update(cx, |s, cx| {
                        s.set_placeholder(Self::shadowbox_title_a_placeholder(*locale), window, cx);
                    });
                    this.shadowbox_title_b.update(cx, |s, cx| {
                        s.set_placeholder(Self::shadowbox_title_b_placeholder(*locale), window, cx);
                    });
                    this.wl_roster.search_input.update(cx, |s, cx| {
                        s.set_placeholder(
                            outspike_core::i18n::tr::watchlist::roster_search_placeholder(*locale),
                            window,
                            cx,
                        );
                    });
                    cx.notify();
                }
                StoreEvent::FiltersSynced | StoreEvent::FiltersReset => {
                    let (filters, lang) = {
                        let s = cx.global::<GlobalStore>().read(cx);
                        (s.filters.clone(), s.search_lang.clone())
                    };
                    this.sync_selects_from_filter_spec(&filters, &lang, window, cx);
                    cx.notify();
                }
                StoreEvent::NavChanged(next_nav) => {
                    this.wl_roster.health_dirty = true;
                    if !matches!(next_nav, NavTarget::VideoDetail(_)) {
                        let next_identity = {
                            let s = cx.global::<GlobalStore>().read(cx);
                            (next_nav.clone(), s.active_scope().clone())
                        };
                        if next_identity != this.last_list_identity {
                            this.last_list_identity = next_identity;
                            this.measured_viewport_width = None;
                            this.scroll_handle.set_offset(point(px(0.0), px(0.0)));
                        }
                    }
                    cx.notify();
                }
                StoreEvent::ViewModeChanged(_) => {
                    this.scroll_handle.set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
                StoreEvent::CachesCleared => {
                    this.wl_roster.health_dirty = true;
                    this.cached_watched_sets = None;
                    this.cached_plain_grid_slots = None;
                    this.thumb_cache
                        .update(cx, |cache, cx| cache.clear(window, cx));
                    cx.notify();
                }
                StoreEvent::OutliersUpdated | StoreEvent::CreatorLabUpdated => {
                    this.wl_roster.health_dirty = true;
                    this.cached_watched_sets = None;
                    let next_wl_scope = {
                        let s = cx.global::<GlobalStore>().read(cx);
                        (
                            s.watchlist_group_filter.clone(),
                            s.watchlist_focused_channel_id.clone(),
                        )
                    };
                    if next_wl_scope != this.last_watchlist_scope {
                        this.last_watchlist_scope = next_wl_scope;
                        this.scroll_handle.set_offset(point(px(0.0), px(0.0)));
                    }
                    cx.notify();
                }
                StoreEvent::SettingsUpdated => {
                    this.measured_viewport_width = None;
                    cx.notify();
                }
                StoreEvent::PacksUpdated
                | StoreEvent::QuotaUpdated(_)
                | StoreEvent::VideoSelected(_)
                | StoreEvent::CompareSelectionChanged
                | StoreEvent::ThemeChanged(_)
                | StoreEvent::ScanStateChanged { .. } => {
                    cx.notify();
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &shadowbox_title_a,
            window,
            |_this, _state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &shadowbox_title_b,
            window,
            |_this, _state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        Self::attach_filter_select_subscriptions(
            &max_subs_select,
            &min_mult_select,
            &lang_select,
            &window_select,
            &per_channel_select,
            &style_select,
            &sort_select,
            window,
            cx,
            &mut subscriptions,
        );

        Self {
            scroll_handle: VirtualListScrollHandle::new(),
            last_list_identity: initial_identity,
            thumb_cache,
            measured_viewport_width: None,
            cached_shape: (0, 1, 0, 100, 10, false),
            cached_card_layout: CardLayoutMetrics::default(),
            row_sizes: Rc::new(Vec::new()),
            cached_table_shape: (0, 0, 100),
            cached_table_layout: TableLayoutMetrics::for_viewport_width(px(780.0), 1.0),
            table_row_sizes: Rc::new(Vec::new()),
            cached_study_badges: None,
            cached_watched_sets: None,
            cached_plain_grid_slots: None,
            max_subs_select,
            min_mult_select,
            lang_select,
            window_select,
            per_channel_select,
            style_select,
            sort_select,
            shadowbox_open: false,
            shadowbox_180px_mode: false,
            shadowbox_blind_mode: false,
            shadowbox_shuffle_seed: 1,
            shadowbox_image_path: None,
            shadowbox_title_a,
            shadowbox_title_b,
            last_watchlist_scope: initial_wl_scope,
            wl_roster,
            _subscriptions: subscriptions,
        }
    }

    pub const fn active_column_count(&self) -> usize {
        self.cached_shape.1
    }

    pub const fn active_card_layout(&self) -> CardLayoutMetrics {
        self.cached_card_layout
    }

    pub const fn thumb_cache(&self) -> &Entity<BoundedImageCache> {
        &self.thumb_cache
    }

    pub const fn scroll_handle(&self) -> &VirtualListScrollHandle {
        &self.scroll_handle
    }

    pub(super) fn mutate_filter_spec(cx: &mut Context<Self>, edit: impl FnOnce(&mut FilterSpec)) {
        let mut next = cx.global::<GlobalStore>().read(cx).filters.clone();
        edit(&mut next);
        GlobalStore::get(cx).update(cx, |store, cx| store.update_filters(next, cx));
    }

    fn sync_row_geometry(
        &mut self,
        total_items: usize,
        fallback_width: Pixels,
        ui_scale: f32,
        active_card_radius: Pixels,
        compact_180px: bool,
    ) -> (usize, CardLayoutMetrics) {
        let viewport_w = self
            .measured_viewport_width
            .filter(|w| *w > px(64.0))
            .unwrap_or(fallback_width);
        let (cols, card_layout) = if compact_180px {
            let usable = (viewport_w.as_f32() - GRID_PAD_X).max(SHADOWBOX_180PX_CARD_WIDTH);
            let c = ((usable + GRID_GAP.as_f32())
                / (SHADOWBOX_180PX_CARD_WIDTH + GRID_GAP.as_f32()))
            .floor()
            .max(1.0) as usize;
            (
                c,
                CardLayoutMetrics::compact_180px(ui_scale, active_card_radius),
            )
        } else {
            let usable = (viewport_w.as_f32() - GRID_PAD_X).max(MIN_CARD_WIDTH);
            let c = ((usable + GRID_GAP.as_f32()) / (MIN_CARD_WIDTH + GRID_GAP.as_f32()))
                .floor()
                .max(1.0) as usize;
            let total_gaps = GRID_GAP.as_f32() * (c.saturating_sub(1) as f32);
            let card_w = (usable - total_gaps) / (c as f32);
            (
                c,
                CardLayoutMetrics::from_card_width_and_scale(card_w, ui_scale, active_card_radius),
            )
        };
        let rows = total_items.div_ceil(cols);
        let width_bucket = viewport_w.as_f32().round() as i32;
        let scale_bucket = (ui_scale * 100.0).round() as i32;
        let radius_bucket = active_card_radius.as_f32().round() as i32;

        if self.cached_shape
            != (
                rows,
                cols,
                width_bucket,
                scale_bucket,
                radius_bucket,
                compact_180px,
            )
        {
            self.cached_shape = (
                rows,
                cols,
                width_bucket,
                scale_bucket,
                radius_bucket,
                compact_180px,
            );
            self.cached_card_layout = card_layout;
            self.row_sizes = Rc::new(vec![size(viewport_w, card_layout.row_height); rows]);
        }
        (cols, self.cached_card_layout)
    }
}

impl Render for RadarGridView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let (
            locale,
            radar_mode,
            radar_view_mode,
            scanning,
            scan_progress_label,
            packs,
            active_scope,
            mode_pool_count,
            discovery_context,
            include_long,
            max_age_days,
            active_sort_by,
            outliers_arc,
            visible_revision,
            selected_id,
            list_nav,
            watched_channels,
            watched_id_set,
            watched_handle_set,
            watchlist_health_map,
            watchlist_group_filter,
            watchlist_focused_channel_id,
            watchlist_focused_channel,
            watchlist_roster_collapsed,
            watchlist_named_groups,
            watchlist_ungrouped_count,
            watchlist_window_days,
            watchlist_sort,
            watchlist_duration_mode,
            watchlist_refreshing,
            watchlist_rss_refreshing,
            active_custom_query,
            active_direct_banner,
            direct_channel_watched,
            has_filter_overrides,
            saved_status_filter,
            saved_status_counts,
            study_badges,
            compare_selected_videos,
            compare_selected_set,
            visible_hidden_count,
            show_hidden_videos,
            sidebar_w,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let eff_nav = store.effective_list_nav().clone();
            let on_watchlist = matches!(eff_nav, NavTarget::ChannelWatchlist);
            let on_saved = matches!(eff_nav, NavTarget::SavedBookmarks);
            let sb_w = if store.settings.window.left_sidebar_collapsed {
                px(0.0)
            } else {
                SIDEBAR_DEFAULT_WIDTH
            };
            let direct_watched = match &store.active_direct_banner {
                Some(DirectInspectBanner::Channel { channel_id, .. }) => {
                    store.is_channel_watched(channel_id.as_ref())
                }
                _ => false,
            };
            let badges_arc = self.ensure_study_badges(store);
            let cmp_videos = store.compare_selected_videos();
            let cmp_set: HashSet<String> = store.compare_selected_ids.iter().cloned().collect();
            let (wl_named_groups, wl_ungrouped_cnt) = if on_watchlist {
                store.watchlist_groups_summary()
            } else {
                (Vec::new(), 0)
            };
            let (wl_id_set, wl_handle_set) = self.ensure_watched_sets(store);
            let wl_health_map = self.wl_roster.ensure_health_cache(store, on_watchlist);
            (
                store.locale,
                store.radar_mode,
                store.radar_view_mode,
                store.scanning,
                store.scan_progress_label.clone(),
                store.packs.clone(),
                store.active_scope().clone(),
                store.total_cached_count(),
                store.active_discovery_context(),
                store.filters.include_long,
                store.filters.max_age_days,
                store.filters.sort_by,
                Arc::clone(&store.visible_outliers_arc),
                store.visible_revision,
                store
                    .selected_video
                    .as_ref()
                    .map(|v| SharedString::from(v.video_id.clone())),
                eff_nav,
                if on_watchlist {
                    store.watched_channels.clone()
                } else {
                    Vec::new()
                },
                wl_id_set,
                wl_handle_set,
                wl_health_map,
                store.watchlist_group_filter.clone(),
                store.watchlist_focused_channel_id.clone(),
                if on_watchlist {
                    store.watchlist_focused_channel().cloned()
                } else {
                    None
                },
                store.is_watchlist_roster_collapsed(),
                wl_named_groups,
                wl_ungrouped_cnt,
                store.watchlist_window_days,
                store.watchlist_sort,
                store.watchlist_duration_mode,
                store.watchlist_refreshing,
                store.watchlist_rss_refreshing,
                store.active_custom_query.clone(),
                store.active_direct_banner.clone(),
                direct_watched,
                Self::has_non_default_filters(store.radar_mode, &store.filters),
                store.saved_status_filter,
                if on_saved {
                    store.saved_status_counts()
                } else {
                    (0, 0, 0, 0)
                },
                badges_arc,
                cmp_videos,
                Arc::new(cmp_set),
                store.visible_hidden_count(),
                store.show_hidden_videos,
                sb_w,
            )
        };
        let emphasize_vph = match list_nav {
            NavTarget::ChannelWatchlist => {
                matches!(
                    watchlist_sort,
                    SortBy::ViewsPerHour | SortBy::VelocityMultiplier
                ) || watchlist_window_days == Some(1)
            }
            _ => {
                radar_mode == RadarMode::FreshBreakout
                    || matches!(
                        active_sort_by,
                        SortBy::ViewsPerHour | SortBy::VelocityMultiplier
                    )
            }
        };

        let is_outlier_view = matches!(list_nav, NavTarget::OutlierScout);
        let is_fresh_view = matches!(list_nav, NavTarget::FreshBreakouts);
        let is_discovery_view = is_outlier_view || is_fresh_view;
        let show_watchlist_banner =
            matches!(list_nav, NavTarget::ChannelWatchlist) && !watched_channels.is_empty();
        let show_saved_toolbar = matches!(list_nav, NavTarget::SavedBookmarks)
            && (saved_status_counts.0 > 0 || visible_hidden_count > 0 || show_hidden_videos);
        let is_dark = cx.global::<GlobalStore>().read(cx).theme_mode.is_dark();

        let shadowbox_drafts = self.build_shadowbox_drafts(locale, cx);
        let compact_180px = self.shadowbox_open && self.shadowbox_180px_mode;
        let real_count = outliers_arc.len();
        let grid_slots =
            self.resolve_grid_slots(&outliers_arc, visible_revision, &shadowbox_drafts);

        let center_est_w = (window.viewport_size().width - sidebar_w).max(px(320.0));
        let scale_factor = ui_scale_factor(cx);
        let roster_w = scaled_px(
            if center_est_w < px(980.0) {
                WATCHLIST_ROSTER_NARROW_WIDTH
            } else {
                WATCHLIST_ROSTER_WIDTH
            },
            cx,
        );
        let active_roster_w = if show_watchlist_banner && !watchlist_roster_collapsed {
            roster_w
        } else {
            px(0.0)
        };
        let fallback_w = (center_est_w - active_roster_w).max(px(320.0));
        let (cols, card_layout) = self.sync_row_geometry(
            grid_slots.len(),
            fallback_w,
            scale_factor,
            card_radius(cx),
            compact_180px,
        );
        let (effective_viewport_w, table_layout) =
            self.sync_table_geometry(real_count, fallback_w, scale_factor);
        let is_table_view = radar_view_mode == RadarViewMode::CompactTable && !self.shadowbox_open;

        // Live zero-height layout width sensor mounted inside the active video feed viewport:
        // detects window resizes, splitter drags, and Watchlist roster toggles immediately during
        // prepaint so 2/3/4/5-column breakpoints and 16:9 card heights never lag behind.
        let entity_for_measure = cx.entity();
        let prev_width_bucket = self
            .measured_viewport_width
            .map_or(0, |w| w.as_f32().round() as i32);
        let width_sensor = gpui_kit::canvas(
            move |bounds, window, _cx| {
                let next_w = bounds.size.width;
                let next_bucket = next_w.as_f32().round() as i32;
                if next_w > px(64.0) && next_bucket != prev_width_bucket {
                    let entity_next = entity_for_measure.clone();
                    window.on_next_frame(move |_window, cx| {
                        entity_next.update(cx, |this, cx| {
                            let cur_bucket = this
                                .measured_viewport_width
                                .map_or(0, |w| w.as_f32().round() as i32);
                            if cur_bucket != next_bucket {
                                this.measured_viewport_width = Some(next_w);
                                cx.notify();
                            }
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .w_full()
        .h(px(0.0));

        let is_watchlist_view = matches!(list_nav, NavTarget::ChannelWatchlist);
        let effective_table_sort = if is_watchlist_view {
            watchlist_sort
        } else {
            active_sort_by
        };

        let video_feed_body =
            if (is_table_view && real_count == 0) || (!is_table_view && grid_slots.is_empty()) {
                Self::render_empty_state(&pal, cx).into_any_element()
            } else if is_table_view {
                let table_props = CompactTableRenderProps {
                    rows: outliers_arc,
                    selected_id,
                    compare_selected_set,
                    study_badges,
                    table_layout,
                    active_sort_by: effective_table_sort,
                    is_watchlist_view,
                    locale,
                    show_hidden_videos,
                };
                self.render_compact_table_view(table_props, &pal, cx)
            } else {
                let slot_ctx = GridSlotRenderCtx {
                    selected_id,
                    compare_selected_set,
                    watched_id_set,
                    watched_handle_set,
                    study_badges,
                    thumb_cache: self.thumb_cache.clone(),
                    card_layout,
                    locale,
                    emphasize_vph,
                    compact_180px,
                    show_hidden_videos,
                };
                self.render_virtual_grid_canvas(grid_slots, cols, slot_ctx, cx)
            };

        let video_viewport = v_flex()
            .id("radar-video-feed-viewport")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .child(width_sensor)
            .when(show_watchlist_banner, |el| {
                el.when_some(watchlist_focused_channel.as_ref(), |el, focused_ch| {
                    el.child(Self::render_watchlist_focus_strip(
                        focused_ch, real_count, locale, &pal, cx,
                    ))
                })
            })
            .when(show_hidden_videos, |el| {
                el.child(Self::render_hidden_videos_banner(
                    visible_hidden_count,
                    locale,
                    &pal,
                    cx,
                ))
            })
            .child(video_feed_body);

        v_flex()
            .id("center-radar-pane")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .bg(pal.bg_app)
            .when(is_discovery_view, |el| {
                let scope_props = ScopeBarProps {
                    packs: &packs,
                    active_scope: &active_scope,
                    radar_mode,
                    mode_pool_count,
                    discovery_context: discovery_context.as_ref(),
                    scanning,
                    progress_label: &scan_progress_label,
                    viewport_w: effective_viewport_w,
                    locale,
                };
                el.child(Self::render_scope_bar(&scope_props, &pal, cx))
            })
            .when(is_outlier_view, |el| {
                el.child(self.render_outlier_filter_bar(
                    radar_view_mode,
                    include_long,
                    (visible_hidden_count, show_hidden_videos),
                    locale,
                    has_filter_overrides,
                    &pal,
                    cx,
                ))
            })
            .when(is_fresh_view, |el| {
                el.child(self.render_fresh_filter_bar(
                    (max_age_days, include_long),
                    radar_view_mode,
                    (visible_hidden_count, show_hidden_videos),
                    locale,
                    has_filter_overrides,
                    &pal,
                    cx,
                ))
            })
            .when(is_outlier_view && self.shadowbox_open, |el| {
                el.child(self.render_shadowbox_bar(real_count, is_dark, locale, &pal, cx))
            })
            .when(!compare_selected_videos.is_empty(), |el| {
                el.child(Self::render_compare_action_bar(
                    &compare_selected_videos,
                    locale,
                    &pal,
                    cx,
                ))
            })
            .when(is_discovery_view, |el| {
                el.when_some(active_direct_banner.as_ref(), |el, banner| {
                    el.child(Self::render_direct_inspect_banner(
                        banner,
                        direct_channel_watched,
                        locale,
                        &pal,
                        cx,
                    ))
                })
                .when_some(active_custom_query.as_deref(), |el, kw| {
                    el.child(Self::render_custom_blitz_banner(kw, locale, &pal, cx))
                })
            })
            .when(show_watchlist_banner, |el| {
                let props = WatchlistBannerProps {
                    watched_all: &watched_channels,
                    group_filter: watchlist_group_filter.as_deref(),
                    named_groups: &watchlist_named_groups,
                    ungrouped_count: watchlist_ungrouped_count,
                    roster_collapsed: watchlist_roster_collapsed,
                    window_days: watchlist_window_days,
                    sort_by: watchlist_sort,
                    duration_mode: watchlist_duration_mode,
                    radar_view_mode,
                    hidden_in_view: visible_hidden_count,
                    show_hidden_videos,
                    refreshing: watchlist_refreshing,
                    rss_refreshing: watchlist_rss_refreshing,
                };
                el.child(Self::render_watchlist_banner(&props, locale, &pal, cx))
            })
            .when(show_saved_toolbar, |el| {
                el.child(self.render_saved_toolbar(
                    saved_status_filter,
                    saved_status_counts,
                    radar_view_mode,
                    (visible_hidden_count, show_hidden_videos),
                    locale,
                    &pal,
                    cx,
                ))
            })
            .child(if show_watchlist_banner {
                let roster_pane = (!watchlist_roster_collapsed).then(|| {
                    self.render_watchlist_roster_pane(
                        &WatchlistRosterProps {
                            watched_all: &watched_channels,
                            group_filter: watchlist_group_filter.as_deref(),
                            focused_channel_id: watchlist_focused_channel_id.as_deref(),
                            health_map: watchlist_health_map,
                            roster_w,
                            ui_scale: scale_factor,
                            locale,
                        },
                        &pal,
                        cx,
                    )
                });
                h_flex()
                    .id("watchlist-split-workspace")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .size_full()
                    .when_some(roster_pane, gpui_kit::ParentElement::child)
                    .child(video_viewport)
                    .into_any_element()
            } else {
                video_viewport.into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::compute_shadowbox_insert_indices;

    #[test]
    fn shadowbox_insert_indices_are_distinct_bounded_and_shuffle_cleanly() {
        assert_eq!(compute_shadowbox_insert_indices(8, 0, 1).len(), 0);

        let one = compute_shadowbox_insert_indices(8, 1, 1);
        assert_eq!(one.len(), 1);
        assert!(one[0] < 9);

        let two = compute_shadowbox_insert_indices(10, 2, 1);
        assert_eq!(two.len(), 2);
        assert!(two[0] < two[1]);
        assert!(two[1] < 12);

        // Changing seed produces distinct positions across repeated shuffles
        let mut seen = std::collections::HashSet::new();
        for seed in 1..=16 {
            seen.insert(compute_shadowbox_insert_indices(10, 2, seed));
        }
        assert!(
            seen.len() >= 4,
            "shuffling seeds must diversify blind-test positions (got {})",
            seen.len()
        );
    }
}
