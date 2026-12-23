mod row_focus;

use self::row_focus::RowVisualState;
use super::{FilterOption, RadarGridView};
use crate::states::{AppStore, GlobalStore};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, TOPBAR_CONTROL_HEIGHT, control_radius,
    fixed_height_input, fixed_select_box, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, IndexPath, StyledExt as _, Theme, VirtualListScrollHandle,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    select::{Select, SelectEvent, SelectState},
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, SharedString, Size, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, div, point, px, rgb, size,
};
use outspike_core::{
    i18n::{Locale, tr::watchlist},
    models::WatchedChannel,
    watchlist::{ChannelHealthReport, ChannelHealthSignal},
};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

pub(in crate::views::radar_grid) const WATCHLIST_ROSTER_WIDTH: Pixels = px(296.0);
pub(in crate::views::radar_grid) const WATCHLIST_ROSTER_NARROW_WIDTH: Pixels = px(248.0);
const ROSTER_ROW_HEIGHT: Pixels = px(56.0);
const ROSTER_ROW_GAP: Pixels = px(4.0);
pub(super) const SEVERE_DORMANT_THRESHOLD_DAYS: u32 = 180;

/// Local 0-quota channel ordering modes inside the left Watchlist Roster pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatchlistRosterSort {
    /// Recently active uploads first (`0d -> 90d -> >90d`, unsynced pending channels last).
    #[default]
    RecentActive,
    /// Longest dormant channels first (`>180d -> >90d -> recent`, unsynced pending channels last).
    LongestDormant,
    /// Highest 15-upload channel median baseline views first.
    MedianViewsDesc,
    /// Highest subscriber count first.
    SubscribersDesc,
    /// Alphabetical by channel title (`A-Z`).
    TitleAsc,
}

/// Local 0-quota SNR health segmented filter inside the left Watchlist Roster pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatchlistHealthFilter {
    #[default]
    All,
    Active,
    Dormant,
    LowSnr,
}

fn build_roster_sort_options() -> Vec<FilterOption<WatchlistRosterSort>> {
    vec![
        FilterOption::localized(
            watchlist::roster_sort_recent_active,
            WatchlistRosterSort::RecentActive,
        ),
        FilterOption::localized(
            watchlist::roster_sort_dormant_longest,
            WatchlistRosterSort::LongestDormant,
        ),
        FilterOption::localized(
            watchlist::roster_sort_median_views,
            WatchlistRosterSort::MedianViewsDesc,
        ),
        FilterOption::localized(
            watchlist::roster_sort_subscribers,
            WatchlistRosterSort::SubscribersDesc,
        ),
        FilterOption::localized(
            watchlist::roster_sort_title_az,
            WatchlistRosterSort::TitleAsc,
        ),
    ]
}

pub(in crate::views::radar_grid) struct WatchlistRosterState {
    pub scroll_handle: VirtualListScrollHandle,
    pub row_sizes: Rc<Vec<Size<Pixels>>>,
    pub cached_shape: (usize, i32, i32),
    pub search_input: Entity<InputState>,
    pub sort_select: Entity<SelectState<Vec<FilterOption<WatchlistRosterSort>>>>,
    pub sort: WatchlistRosterSort,
    pub health_filter: WatchlistHealthFilter,
    pub prune_mode: bool,
    pub prune_selected_ids: HashSet<String>,
    pub health_cache: Arc<HashMap<String, ChannelHealthReport>>,
    pub health_dirty: bool,
    pub health_cached_count: usize,
}

impl WatchlistRosterState {
    pub fn new(
        initial_locale: Locale,
        window: &mut Window,
        cx: &mut Context<RadarGridView>,
        subscriptions: &mut Vec<Subscription>,
    ) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(watchlist::roster_search_placeholder(initial_locale))
                .clean_on_escape()
        });
        let sort_select = cx.new(|cx| {
            SelectState::new(
                build_roster_sort_options(),
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });

        subscriptions.push(cx.subscribe_in(
            &search_input,
            window,
            |this, _state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.wl_roster
                        .scroll_handle
                        .set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &sort_select,
            window,
            |this, _, ev: &SelectEvent<Vec<FilterOption<WatchlistRosterSort>>>, _, cx| {
                if let SelectEvent::Confirm(Some(next_sort)) = ev
                    && this.wl_roster.sort != *next_sort
                {
                    this.wl_roster.sort = *next_sort;
                    this.wl_roster
                        .scroll_handle
                        .set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
            },
        ));

        Self {
            scroll_handle: VirtualListScrollHandle::new(),
            row_sizes: Rc::new(Vec::new()),
            cached_shape: (0, 0, 100),
            search_input,
            sort_select,
            sort: WatchlistRosterSort::RecentActive,
            health_filter: WatchlistHealthFilter::All,
            prune_mode: false,
            prune_selected_ids: HashSet::new(),
            health_cache: Arc::new(HashMap::new()),
            health_dirty: true,
            health_cached_count: 0,
        }
    }

    pub fn ensure_health_cache(
        &mut self,
        store: &AppStore,
        is_watchlist_view: bool,
    ) -> Arc<HashMap<String, ChannelHealthReport>> {
        if !is_watchlist_view || store.watched_channels.is_empty() {
            if !self.health_cache.is_empty() {
                self.health_cache = Arc::new(HashMap::new());
                self.health_cached_count = 0;
            }
            return Arc::clone(&self.health_cache);
        }
        if self.health_dirty || self.health_cached_count != store.watched_channels.len() {
            self.health_cache = Arc::new(store.watchlist_channel_health_map());
            self.health_cached_count = store.watched_channels.len();
            self.health_dirty = false;
        }
        Arc::clone(&self.health_cache)
    }

    pub fn sync_row_geometry(&mut self, row_count: usize, roster_w: Pixels, ui_scale: f32) {
        let width_bucket = roster_w.as_f32().round() as i32;
        let scale_bucket = (ui_scale * 100.0).round() as i32;
        if self.cached_shape != (row_count, width_bucket, scale_bucket) {
            self.cached_shape = (row_count, width_bucket, scale_bucket);
            let row_h = if (ui_scale - 1.0).abs() < 0.001 {
                ROSTER_ROW_HEIGHT
            } else {
                px((ROSTER_ROW_HEIGHT.as_f32() * ui_scale).round())
            };
            self.row_sizes = Rc::new(vec![size(roster_w, row_h); row_count]);
        }
    }
}

pub(super) fn report_dormant_days(rep: Option<&ChannelHealthReport>) -> Option<u32> {
    rep.and_then(|r| {
        r.signals.iter().find_map(|sig| match sig {
            ChannelHealthSignal::Dormant {
                days_since_last_upload,
            } => Some(*days_since_last_upload),
            _ => None,
        })
    })
}

pub(super) fn report_has_low_snr(rep: Option<&ChannelHealthReport>) -> bool {
    rep.is_some_and(|r| {
        r.signals.iter().any(|sig| {
            matches!(
                sig,
                ChannelHealthSignal::ShortsHeavy { .. }
                    | ChannelHealthSignal::LowOrganicEngagement { .. }
            )
        })
    })
}

pub(super) fn report_is_active_clean(rep: Option<&ChannelHealthReport>) -> bool {
    rep.is_some_and(|r| {
        r.sampled_upload_count > 0
            && report_dormant_days(Some(r)).is_none()
            && !report_has_low_snr(Some(r))
    })
}

fn compare_channels(
    a: &WatchedChannel,
    b: &WatchedChannel,
    health_map: &HashMap<String, ChannelHealthReport>,
    sort: WatchlistRosterSort,
) -> Ordering {
    let days_a = health_map
        .get(&a.channel_id)
        .and_then(|r| r.days_since_last_upload);
    let days_b = health_map
        .get(&b.channel_id)
        .and_then(|r| r.days_since_last_upload);

    let title_tie = || {
        a.channel_title
            .to_ascii_lowercase()
            .cmp(&b.channel_title.to_ascii_lowercase())
            .then_with(|| a.channel_title.cmp(&b.channel_title))
            .then_with(|| a.channel_id.cmp(&b.channel_id))
    };

    match sort {
        WatchlistRosterSort::RecentActive => match (days_a, days_b) {
            (Some(da), Some(db)) => da
                .cmp(&db)
                .then_with(|| b.added_at_unix.cmp(&a.added_at_unix))
                .then_with(title_tie),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => b.added_at_unix.cmp(&a.added_at_unix).then_with(title_tie),
        },
        WatchlistRosterSort::LongestDormant => match (days_a, days_b) {
            (Some(da), Some(db)) => db
                .cmp(&da)
                .then_with(|| a.subs.cmp(&b.subs))
                .then_with(title_tie),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => title_tie(),
        },
        WatchlistRosterSort::MedianViewsDesc => b
            .median_views
            .cmp(&a.median_views)
            .then_with(|| b.subs.cmp(&a.subs))
            .then_with(title_tie),
        WatchlistRosterSort::SubscribersDesc => b
            .subs
            .cmp(&a.subs)
            .then_with(|| b.median_views.cmp(&a.median_views))
            .then_with(title_tie),
        WatchlistRosterSort::TitleAsc => title_tie(),
    }
}

pub(in crate::views::radar_grid) struct WatchlistRosterProps<'a> {
    pub watched_all: &'a [WatchedChannel],
    pub group_filter: Option<&'a str>,
    pub focused_channel_id: Option<&'a str>,
    pub health_map: Arc<HashMap<String, ChannelHealthReport>>,
    pub roster_w: Pixels,
    pub ui_scale: f32,
    pub locale: Locale,
}

impl RadarGridView {
    pub const fn watchlist_roster_scroll_handle(&self) -> &VirtualListScrollHandle {
        &self.wl_roster.scroll_handle
    }

    pub const fn watchlist_roster_search_state(&self) -> &Entity<InputState> {
        &self.wl_roster.search_input
    }

    pub const fn watchlist_roster_sort_select_state(
        &self,
    ) -> &Entity<SelectState<Vec<FilterOption<WatchlistRosterSort>>>> {
        &self.wl_roster.sort_select
    }

    pub const fn watchlist_roster_sort(&self) -> WatchlistRosterSort {
        self.wl_roster.sort
    }

    pub const fn watchlist_health_filter(&self) -> WatchlistHealthFilter {
        self.wl_roster.health_filter
    }

    pub const fn is_watchlist_prune_mode(&self) -> bool {
        self.wl_roster.prune_mode
    }

    pub fn watchlist_prune_selected_count(&self) -> usize {
        self.wl_roster.prune_selected_ids.len()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Left Watchlist Roster pane coordinates 30px search+sort, 28px health tabs, dormant cleanup quick-bar, 120Hz virtual channel list, and sticky batch-prune footer."
    )]
    pub(in crate::views::radar_grid) fn render_watchlist_roster_pane(
        &mut self,
        props: &WatchlistRosterProps<'_>,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = props.locale;
        let roster_w = props.roster_w;
        let narrow_roster = roster_w < px(270.0);
        let top_h = scaled_px(TOPBAR_CONTROL_HEIGHT, cx);
        let filter_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_inner = pill_radius(4.0, cx);
        let fs_tab = scaled_f32(if narrow_roster { 10.6 } else { 11.2 }, cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();

        let group_scoped: Vec<WatchedChannel> = props
            .watched_all
            .iter()
            .filter(|ch| match props.group_filter {
                None => true,
                Some(target) => ch.normalized_group() == target.trim(),
            })
            .cloned()
            .collect();

        let valid_group_ids: HashSet<&str> =
            group_scoped.iter().map(|c| c.channel_id.as_str()).collect();
        self.wl_roster
            .prune_selected_ids
            .retain(|id| valid_group_ids.contains(id.as_str()));

        let mut active_cnt = 0usize;
        let mut dormant_ids = Vec::new();
        let mut severe_ids = Vec::new();
        let mut low_snr_ids = Vec::new();
        for ch in &group_scoped {
            let rep = props.health_map.get(&ch.channel_id);
            if let Some(days) = report_dormant_days(rep) {
                dormant_ids.push(ch.channel_id.clone());
                if days > SEVERE_DORMANT_THRESHOLD_DAYS {
                    severe_ids.push(ch.channel_id.clone());
                }
            }
            if report_has_low_snr(rep) {
                low_snr_ids.push(ch.channel_id.clone());
            }
            if report_is_active_clean(rep) {
                active_cnt += 1;
            }
        }
        let dormant_cnt = dormant_ids.len();
        let severe_cnt = severe_ids.len();
        let snr_cnt = low_snr_ids.len();

        let query = self
            .wl_roster
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let active_hf = self.wl_roster.health_filter;
        let mut filtered: Vec<WatchedChannel> = group_scoped
            .iter()
            .filter(|ch| {
                if !query.is_empty() {
                    let match_title = ch.channel_title.to_lowercase().contains(&query);
                    let match_handle = ch.channel_handle.to_lowercase().contains(&query);
                    let match_id = ch.channel_id.to_lowercase().contains(&query);
                    let match_grp = ch.group_name.to_lowercase().contains(&query);
                    if !(match_title || match_handle || match_id || match_grp) {
                        return false;
                    }
                }
                let rep = props.health_map.get(&ch.channel_id);
                match active_hf {
                    WatchlistHealthFilter::All => true,
                    WatchlistHealthFilter::Active => report_is_active_clean(rep),
                    WatchlistHealthFilter::Dormant => report_dormant_days(rep).is_some(),
                    WatchlistHealthFilter::LowSnr => report_has_low_snr(rep),
                }
            })
            .cloned()
            .collect();

        let active_sort = self.wl_roster.sort;
        filtered.sort_by(|a, b| compare_channels(a, b, &props.health_map, active_sort));

        self.wl_roster
            .sync_row_geometry(filtered.len(), roster_w, props.ui_scale);
        let row_h = self
            .wl_roster
            .row_sizes
            .first()
            .map_or(scaled_px(ROSTER_ROW_HEIGHT, cx), |s| s.height);

        let sort_w = if narrow_roster {
            scaled_px(px(94.0), cx)
        } else {
            scaled_px(px(108.0), cx)
        };

        let white: Hsla = rgb(0x00ff_ffff).into();
        let health_tabs: [(WatchlistHealthFilter, &'static str, String, Hsla, Hsla); 4] = [
            (
                WatchlistHealthFilter::All,
                "wl-health-tab-all",
                watchlist::health_tab_all(locale, group_scoped.len()),
                pal.accent,
                pal.accent_fg,
            ),
            (
                WatchlistHealthFilter::Active,
                "wl-health-tab-active",
                watchlist::health_tab_active(locale, active_cnt),
                pal.accent,
                pal.accent_fg,
            ),
            (
                WatchlistHealthFilter::Dormant,
                "wl-health-tab-dormant",
                watchlist::health_tab_dormant(locale, dormant_cnt),
                pal.streak_bg,
                pal.streak_fg,
            ),
            (
                WatchlistHealthFilter::LowSnr,
                "wl-health-tab-snr",
                watchlist::health_tab_low_snr(locale, snr_cnt),
                pal.mega_bg,
                white,
            ),
        ];

        let prune_mode = self.wl_roster.prune_mode;
        let selected_prune_cnt = self.wl_roster.prune_selected_ids.len();
        let prune_set_arc = Arc::new(self.wl_roster.prune_selected_ids.clone());
        let rows_arc = Arc::new(filtered);
        let health_arc = Arc::clone(&props.health_map);
        let focused_cid_owned = props.focused_channel_id.map(SharedString::from);
        let show_group_on_row = props.group_filter.is_none();

        let dormant_for_enter = dormant_ids.clone();
        let dormant_for_90 = dormant_ids;
        let severe_for_180 = severe_ids;
        let snr_for_add = low_snr_ids;

        v_flex()
            .id("watchlist-roster-pane")
            .test_support()
            .w(roster_w)
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .bg(pal.bg_panel)
            .border_r_1()
            .border_color(pal.border)
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .gap_2()
                    .p_2p5()
                    .border_b_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .id("wl-roster-search-box")
                                    .test_support()
                                    .flex_1()
                                    .min_w_0()
                                    .h(top_h)
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this
                                            .wl_roster
                                            .search_input
                                            .focus_handle(cx)
                                            .is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.wl_roster.search_input)
                                            .id("wl-roster-search-input")
                                            .prefix(
                                                Icon::new(IconName::Search)
                                                    .size(px(13.0))
                                                    .text_color(pal.text_muted),
                                            )
                                            .cleanable(true),
                                        top_h,
                                    )),
                            )
                            .child(fixed_select_box(
                                sort_w,
                                top_h,
                                Select::new(&self.wl_roster.sort_select)
                                    .id("wl-roster-sort-select")
                                    .w_full()
                                    .h(top_h)
                                    .menu_width(scaled_px(px(156.0), cx)),
                            )),
                    )
                    .child(
                        h_flex()
                            .id("wl-health-filter-track")
                            .test_support()
                            .w_full()
                            .h(filter_h)
                            .items_center()
                            .gap(px(2.0))
                            .p(px(2.0))
                            .rounded(r_ctrl)
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .children(health_tabs.into_iter().map(
                                |(hf, tab_id, label, active_fill, active_ink)| {
                                    let is_act = active_hf == hf;
                                    h_flex()
                                        .id(tab_id)
                                        .test_support()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .px(px(3.0))
                                        .items_center()
                                        .justify_center()
                                        .rounded(r_inner)
                                        .cursor_pointer()
                                        .text_size(fs_tab)
                                        .when(is_act, |el| {
                                            el.bg(active_fill).text_color(active_ink).font_bold()
                                        })
                                        .when(!is_act, |el| {
                                            el.text_color(pal.text_sec)
                                                .font_medium()
                                                .hover(|st| st.text_color(pal.text))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if this.wl_roster.health_filter != hf {
                                                this.wl_roster.health_filter = hf;
                                                this.wl_roster
                                                    .scroll_handle
                                                    .set_offset(point(px(0.0), px(0.0)));
                                                cx.notify();
                                            }
                                        }))
                                        .child(div().truncate().child(label))
                                },
                            )),
                    ),
            )
            .when(prune_mode, |el| {
                let quick_h = scaled_px(px(24.0), cx);
                el.child(
                    h_flex()
                        .id("wl-prune-quick-bar")
                        .test_support()
                        .w_full()
                        .flex_shrink_0()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .px_2p5()
                        .py(px(6.0))
                        .bg(pal.bg_elevated)
                        .border_b_1()
                        .border_color(pal.border)
                        .child(
                            h_flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .child(
                                    Button::new("btn-wl-prune-sel-90d")
                                        .outline()
                                        .h(quick_h)
                                        .px(px(7.0))
                                        .label(watchlist::btn_prune_select_90d(locale, dormant_cnt))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.wl_roster.prune_selected_ids =
                                                dormant_for_90.iter().cloned().collect();
                                            this.wl_roster.health_filter =
                                                WatchlistHealthFilter::Dormant;
                                            this.wl_roster
                                                .scroll_handle
                                                .set_offset(point(px(0.0), px(0.0)));
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("btn-wl-prune-sel-180d")
                                        .outline()
                                        .h(quick_h)
                                        .px(px(7.0))
                                        .label(watchlist::btn_prune_select_180d(locale, severe_cnt))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.wl_roster.prune_selected_ids =
                                                severe_for_180.iter().cloned().collect();
                                            this.wl_roster.health_filter =
                                                WatchlistHealthFilter::Dormant;
                                            this.wl_roster
                                                .scroll_handle
                                                .set_offset(point(px(0.0), px(0.0)));
                                            cx.notify();
                                        })),
                                )
                                .when(snr_cnt > 0, |bar| {
                                    bar.child(
                                        Button::new("btn-wl-prune-add-snr")
                                            .outline()
                                            .h(quick_h)
                                            .px(px(7.0))
                                            .label(watchlist::btn_prune_add_low_snr(
                                                locale, snr_cnt,
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                for cid in &snr_for_add {
                                                    this.wl_roster
                                                        .prune_selected_ids
                                                        .insert(cid.clone());
                                                }
                                                this.wl_roster.health_filter =
                                                    WatchlistHealthFilter::All;
                                                this.wl_roster
                                                    .scroll_handle
                                                    .set_offset(point(px(0.0), px(0.0)));
                                                cx.notify();
                                            })),
                                    )
                                }),
                        )
                        .child(
                            Button::new("btn-wl-exit-prune")
                                .ghost()
                                .h(quick_h)
                                .px(px(6.5))
                                .label(watchlist::btn_exit_prune(locale))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.wl_roster.prune_mode = false;
                                    this.wl_roster.prune_selected_ids.clear();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(!prune_mode && dormant_cnt > 0, |el| {
                let callout_btn_h = scaled_px(px(24.0), cx);
                el.child(
                    h_flex()
                        .id("wl-prune-callout")
                        .test_support()
                        .mx_2()
                        .mt_2()
                        .px_2p5()
                        .py(px(6.5))
                        .rounded(r_ctrl)
                        .bg(pal.streak_bg.opacity(0.15))
                        .border_1()
                        .border_color(pal.streak_bg.opacity(0.42))
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .min_w_0()
                                .flex_1()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    Icon::new(IconName::Clock)
                                        .size(px(12.5))
                                        .text_color(pal.text),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(scaled_f32(11.2, cx))
                                        .font_semibold()
                                        .text_color(pal.text)
                                        .child(watchlist::prune_callout_detected(
                                            locale,
                                            dormant_cnt,
                                        )),
                                ),
                        )
                        .child(
                            Button::new("btn-wl-enter-prune")
                                .outline()
                                .h(callout_btn_h)
                                .px(px(8.0))
                                .icon(IconName::Trash)
                                .label(watchlist::btn_enter_prune(locale))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.wl_roster.prune_mode = true;
                                    this.wl_roster.health_filter = WatchlistHealthFilter::Dormant;
                                    this.wl_roster.sort = WatchlistRosterSort::LongestDormant;
                                    this.wl_roster.sort_select.update(cx, |sel, cx| {
                                        sel.set_selected_value(
                                            &WatchlistRosterSort::LongestDormant,
                                            window,
                                            cx,
                                        );
                                    });
                                    this.wl_roster.prune_selected_ids =
                                        dormant_for_enter.iter().cloned().collect();
                                    this.wl_roster
                                        .scroll_handle
                                        .set_offset(point(px(0.0), px(0.0)));
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(if rows_arc.is_empty() {
                v_flex()
                    .id("watchlist-roster-empty")
                    .test_support()
                    .flex_1()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .text_size(scaled_f32(11.8, cx))
                    .text_color(pal.text_muted)
                    .text_center()
                    .child(watchlist::roster_empty_filtered(locale))
                    .into_any_element()
            } else {
                let entity_for_rows = cx.entity();
                div()
                    .id("watchlist-roster-scroll-box")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .child(
                        v_virtual_list(
                            cx.entity(),
                            "watchlist-roster-list",
                            self.wl_roster.row_sizes.clone(),
                            move |_view, visible_rows, _window, cx| {
                                let row_pal = OutspikePalette::current(cx);
                                let entity_cl = entity_for_rows.clone();
                                let rows_cl = Arc::clone(&rows_arc);
                                let health_cl = Arc::clone(&health_arc);
                                let focused_cl = focused_cid_owned.clone();
                                let prune_cl = Arc::clone(&prune_set_arc);
                                let mono_cl = mono_font.clone();
                                visible_rows
                                    .filter_map(move |row_ix| {
                                        let ch = rows_cl.get(row_ix)?;
                                        let rep = health_cl.get(&ch.channel_id);
                                        let is_focused =
                                            focused_cl.as_deref() == Some(ch.channel_id.as_str());
                                        let is_marked = prune_cl.contains(&ch.channel_id);
                                        Some(Self::render_watchlist_roster_row(
                                            &entity_cl,
                                            ch,
                                            rep,
                                            RowVisualState {
                                                row_h,
                                                narrow_roster,
                                                is_focused,
                                                prune_mode,
                                                is_marked,
                                                show_group_on_row,
                                                locale,
                                            },
                                            mono_cl.clone(),
                                            &row_pal,
                                            cx,
                                        ))
                                    })
                                    .collect()
                            },
                        )
                        .track_scroll(&self.wl_roster.scroll_handle)
                        .px(px(8.0))
                        .py(px(6.0))
                        .gap(ROSTER_ROW_GAP),
                    )
                    .scrollbar(&self.wl_roster.scroll_handle, ScrollbarAxis::Vertical)
                    .into_any_element()
            })
            .when(prune_mode, |el| {
                el.child(
                    h_flex()
                        .id("wl-prune-footer")
                        .test_support()
                        .w_full()
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2p5()
                        .py(px(8.0))
                        .bg(pal.bg_sidebar)
                        .border_t_1()
                        .border_color(pal.hot.opacity(0.45))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_size(scaled_f32(11.2, cx))
                                .font_semibold()
                                .text_color(pal.text_sec)
                                .child(watchlist::prune_footer_summary(locale, selected_prune_cnt)),
                        )
                        .child(
                            Button::new("btn-wl-confirm-prune")
                                .danger()
                                .h(filter_h)
                                .px(px(10.0))
                                .icon(IconName::Trash)
                                .disabled(selected_prune_cnt == 0)
                                .label(watchlist::btn_confirm_batch_prune(
                                    locale,
                                    selected_prune_cnt,
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let ids: Vec<String> =
                                        this.wl_roster.prune_selected_ids.drain().collect();
                                    this.wl_roster.prune_mode = false;
                                    this.wl_roster.health_filter = WatchlistHealthFilter::All;
                                    if !ids.is_empty() {
                                        this.wl_roster.health_dirty = true;
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            let _ = store.remove_watched_channels_batch(&ids, cx);
                                        });
                                    }
                                    cx.notify();
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}
