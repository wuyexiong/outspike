use crate::actions::{ExportCsv, ExportJson};
use crate::assets::parse_pack_icon;
use crate::components::{CardLayoutMetrics, OutlierCard, ShadowBoxDraft, ShadowBoxDraftCard};
use crate::dialogs::{
    open_settings_dialog, open_watchlist_batch_assign_dialog, open_watchlist_group_dialog,
    open_watchlist_import_dialog, watched_channels_from_videos,
};
use crate::image_cache::{BoundedImageCache, BoundedImageCacheConfig};
use crate::states::{
    DirectInspectBanner, DiscoveryModeContext, GlobalStore, NavTarget, PoolSourceKind, StoreEvent,
};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, INSPECTOR_DEFAULT_WIDTH, OutspikePalette, SIDEBAR_DEFAULT_WIDTH,
    card_radius, control_radius, fixed_height_input, fixed_select_box, pill_radius, scaled_f32,
    scaled_px, ui_scale_factor,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, IndexPath, Sizable as _, StyledExt as _, Theme,
    VirtualListScrollHandle, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    notification::NotificationType,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    select::{Select, SelectEvent, SelectItem, SelectState},
    tooltip::Tooltip,
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, MouseButton, ObjectFit, ParentElement as _, PathPromptOptions, Pixels, Render,
    Resource, SharedString, Size, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    Subscription, TestSupportExt as _, Window, div, img, point, px, size,
};
use outspike_core::{
    briefing::{MAX_COMPARE_VIDEOS, MIN_COMPARE_VIDEOS},
    export::ExportFormat,
    i18n::{Locale, PRIMARY_MOD, os_credential_vault_name},
    models::{
        ContentStyle, FilterSpec, RadarMode, RadarViewMode, SortBy, StudyWorkflowStatus,
        UNLIMITED_MAX_SUBS, VideoOutlier, WatchedChannel, WatchlistDurationMode,
    },
    scoring::format_compact_views,
    watchlist::{ChannelHealthReport, ChannelHealthSignal},
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

const MIN_CARD_WIDTH: f32 = 252.0;
const SHADOWBOX_180PX_CARD_WIDTH: f32 = 180.0;
const GRID_GAP: Pixels = px(14.0);
const GRID_PAD_X: f32 = 32.0;
const TABLE_ROW_GAP: Pixels = px(2.0);

/// Responsive column geometry for the Step 5.3 120Hz Compact Leaderboard Table (`RadarViewMode::CompactTable`).
///
/// Guarantees 15--20 rows visible on a single desktop screen (`40px` row height + `2px` gap) while
/// fitting cleanly inside `464px` (`1120px` minimum window width with both left sidebar and right
/// inspector open) with zero horizontal overflow or column overlap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableLayoutMetrics {
    pub compact_narrow: bool,
    pub show_rank_and_subline: bool,
    pub row_height: Pixels,
    pub outer_pad_x: Pixels,
    pub row_pad_x: Pixels,
    pub col_gap: Pixels,
    pub actions_w: Pixels,
    pub action_box: Pixels,
    pub rank_w: Pixels,
    pub thumb_w: Pixels,
    pub thumb_h: Pixels,
    pub vph_w: Pixels,
    pub vel_mult_w: Pixels,
    pub ch_mult_w: Pixels,
    pub views_w: Pixels,
    pub subs_w: Pixels,
    pub age_w: Pixels,
}

impl TableLayoutMetrics {
    pub fn for_viewport_width(viewport_w: Pixels, ui_scale: f32) -> Self {
        let factor = ui_scale.clamp(0.90, 1.25);
        let w = viewport_w.as_f32();
        let compact_narrow = w < 640.0;
        if compact_narrow {
            // 464px narrow split-pane fit: fixed columns + padding + gaps = 358px, leaving >= 98px for title.
            Self {
                compact_narrow: true,
                show_rank_and_subline: false,
                row_height: px((38.0 * factor).round().clamp(34.0, 48.0)),
                outer_pad_x: px(6.0),
                row_pad_x: px(6.0),
                col_gap: px(4.0),
                actions_w: px(34.0),
                action_box: px(16.0),
                rank_w: px(0.0),
                thumb_w: px(44.0),
                thumb_h: px(25.0),
                vph_w: px(46.0),
                vel_mult_w: px(38.0),
                ch_mult_w: px(38.0),
                views_w: px(40.0),
                subs_w: px(38.0),
                age_w: px(32.0),
            }
        } else {
            Self {
                compact_narrow: false,
                show_rank_and_subline: true,
                row_height: px((40.0 * factor).round().clamp(36.0, 50.0)),
                outer_pad_x: px(14.0),
                row_pad_x: px(10.0),
                col_gap: px(8.0),
                actions_w: px(42.0),
                action_box: px(19.0),
                rank_w: px(22.0),
                thumb_w: px(56.0),
                thumb_h: px(32.0),
                vph_w: px(66.0),
                vel_mult_w: px(54.0),
                ch_mult_w: px(54.0),
                views_w: px(56.0),
                subs_w: px(54.0),
                age_w: px(46.0),
            }
        }
    }
}

fn format_publish_hours_compact(age_hours: f64, locale: Locale) -> SharedString {
    let clamped = age_hours.max(0.0);
    if clamped <= 0.0 {
        return "--".into();
    }
    if clamped < 1.0 {
        let mins = (clamped * 60.0).round().max(1.0) as u32;
        return match locale {
            Locale::En => format!("{mins}m").into(),
            Locale::ZhCn => format!("{mins}分").into(),
        };
    }
    if clamped < 1_000.0 {
        let hrs = clamped.round().max(1.0) as u32;
        return format!("{hrs}h").into();
    }
    let days = (clamped / 24.0).round().max(1.0) as u32;
    format!("{days}d").into()
}

#[derive(Clone)]
enum GridSlot {
    Real(Arc<VideoOutlier>),
    Draft(ShadowBoxDraft),
}

struct WatchlistBannerProps<'a> {
    watched_all: &'a [WatchedChannel],
    health_by_channel: &'a HashMap<String, ChannelHealthReport>,
    group_filter: Option<&'a str>,
    named_groups: &'a [(String, usize)],
    ungrouped_count: usize,
    window_days: Option<u32>,
    sort_by: SortBy,
    duration_mode: WatchlistDurationMode,
    refreshing: bool,
    rss_refreshing: bool,
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Computes deterministic, distinct insertion indices inside the top fold of the live grid
/// (`0..min(real_count + draft_count, 12)`) for Step 3.1 Feed Shadow-Boxing blind tests.
pub fn compute_shadowbox_insert_indices(
    real_count: usize,
    draft_count: usize,
    seed: u64,
) -> Vec<usize> {
    if draft_count == 0 {
        return Vec::new();
    }
    let total = real_count.saturating_add(draft_count);
    let fold_cap = total.min(12).max(draft_count);
    let mut pool: Vec<usize> = (0..fold_cap).collect();
    let mut state = splitmix64(seed.wrapping_add(0x517c_c1b7_2722_0a95));
    let mut chosen = Vec::with_capacity(draft_count);

    for _ in 0..draft_count {
        if pool.is_empty() {
            break;
        }
        state = splitmix64(state);
        let pick_ix = usize::try_from(state % (pool.len() as u64)).unwrap_or(0);
        chosen.push(pool.remove(pick_ix));
    }
    chosen.sort_unstable();
    chosen
}

fn mix_shadowbox_slots(
    outliers: &[Arc<VideoOutlier>],
    drafts: &[ShadowBoxDraft],
    seed: u64,
) -> Vec<GridSlot> {
    if drafts.is_empty() {
        return outliers.iter().cloned().map(GridSlot::Real).collect();
    }
    let insert_positions = compute_shadowbox_insert_indices(outliers.len(), drafts.len(), seed);
    let total = outliers.len() + drafts.len();
    let mut mixed = Vec::with_capacity(total);
    let mut real_iter = outliers.iter().cloned();
    let mut draft_iter = drafts.iter().cloned();
    let mut pos_cursor = 0usize;

    for slot_ix in 0..total {
        if pos_cursor < insert_positions.len() && insert_positions[pos_cursor] == slot_ix {
            pos_cursor += 1;
            if let Some(mut d) = draft_iter.next() {
                d.feed_position_one_based = slot_ix + 1;
                mixed.push(GridSlot::Draft(d));
                continue;
            }
        }
        if let Some(real) = real_iter.next() {
            mixed.push(GridSlot::Real(real));
        } else if let Some(mut d) = draft_iter.next() {
            d.feed_position_one_based = slot_ix + 1;
            mixed.push(GridSlot::Draft(d));
        }
    }
    mixed
}

fn is_supported_draft_image(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "webp"
                )
            })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterOption<V: Clone + PartialEq + 'static> {
    pub label: SharedString,
    pub value: V,
}

impl<V: Clone + PartialEq + 'static> SelectItem for FilterOption<V> {
    type Value = V;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

fn build_max_subs_options(locale: Locale) -> Vec<FilterOption<u64>> {
    vec![
        FilterOption {
            label: "<= 5K".into(),
            value: 5_000,
        },
        FilterOption {
            label: "<= 15K".into(),
            value: 15_000,
        },
        FilterOption {
            label: "<= 30K".into(),
            value: 30_000,
        },
        FilterOption {
            label: "<= 50K".into(),
            value: 50_000,
        },
        FilterOption {
            label: "<= 100K".into(),
            value: 100_000,
        },
        FilterOption {
            label: locale.strings().filter_unlimited.into(),
            value: UNLIMITED_MAX_SUBS,
        },
    ]
}

/// Uses tenths (`0` -> Unlimited, `15` -> `1.5x`, `35` -> `3.5x`, `100` -> `10.0x`, `500` -> `50.0x`) for exact `Eq` value matching.
fn build_min_mult_options(locale: Locale) -> Vec<FilterOption<u32>> {
    vec![
        FilterOption {
            label: locale.strings().filter_unlimited.into(),
            value: 0,
        },
        FilterOption {
            label: ">= 1.5x".into(),
            value: 15,
        },
        FilterOption {
            label: ">= 3.5x".into(),
            value: 35,
        },
        FilterOption {
            label: ">= 10x".into(),
            value: 100,
        },
        FilterOption {
            label: ">= 50x".into(),
            value: 500,
        },
    ]
}

fn min_mult_tenths_from_f64(mult: f64) -> u32 {
    if mult <= 0.05 {
        0
    } else if mult < 2.5 {
        15
    } else if mult < 6.5 {
        35
    } else if mult < 25.0 {
        100
    } else {
        500
    }
}

fn build_lang_options(locale: Locale) -> Vec<FilterOption<SharedString>> {
    vec![
        FilterOption {
            label: "EN".into(),
            value: SharedString::new_static("en"),
        },
        FilterOption {
            label: "ZH".into(),
            value: SharedString::new_static("zh"),
        },
        FilterOption {
            label: "JA".into(),
            value: SharedString::new_static("ja"),
        },
        FilterOption {
            label: "ES".into(),
            value: SharedString::new_static("es"),
        },
        FilterOption {
            label: "KO".into(),
            value: SharedString::new_static("ko"),
        },
        FilterOption {
            label: locale.pick("Any", "全语种").into(),
            value: SharedString::new_static("any"),
        },
    ]
}

fn build_window_options(locale: Locale) -> Vec<FilterOption<u32>> {
    vec![
        FilterOption {
            label: locale.pick("24h", "24小时").into(),
            value: 1,
        },
        FilterOption {
            label: locale.pick("5d", "5天").into(),
            value: 5,
        },
        FilterOption {
            label: locale.pick("7d", "7天").into(),
            value: 7,
        },
        FilterOption {
            label: locale.pick("14d", "14天").into(),
            value: 14,
        },
        FilterOption {
            label: locale.pick("30d", "30天").into(),
            value: 30,
        },
        FilterOption {
            label: locale.pick("90d", "90天").into(),
            value: 90,
        },
        FilterOption {
            label: locale.pick("180d", "180天").into(),
            value: 180,
        },
        FilterOption {
            label: locale.pick("365d", "365天").into(),
            value: 365,
        },
    ]
}

fn build_per_channel_options(locale: Locale) -> Vec<FilterOption<usize>> {
    vec![
        FilterOption {
            label: locale.pick("Max 1", "最多 1 条").into(),
            value: 1,
        },
        FilterOption {
            label: locale.pick("Max 2", "最多 2 条").into(),
            value: 2,
        },
        FilterOption {
            label: locale.strings().filter_all.into(),
            value: 0,
        },
    ]
}

fn build_style_options(locale: Locale) -> Vec<FilterOption<Option<ContentStyle>>> {
    let s = locale.strings();
    vec![
        FilterOption {
            label: s.filter_all.into(),
            value: None,
        },
        FilterOption {
            label: s.style_teardown.into(),
            value: Some(ContentStyle::Teardown),
        },
        FilterOption {
            label: s.style_vlog.into(),
            value: Some(ContentStyle::Vlog),
        },
    ]
}

fn build_sort_options(locale: Locale) -> Vec<FilterOption<SortBy>> {
    SortBy::ALL
        .into_iter()
        .map(|sort| FilterOption {
            label: sort.label(locale).into(),
            value: sort,
        })
        .collect()
}

pub struct RadarGridView {
    scroll_handle: VirtualListScrollHandle,
    thumb_cache: Entity<BoundedImageCache>,
    measured_viewport_width: Option<Pixels>,
    cached_shape: (usize, usize, i32, i32, i32, bool),
    cached_card_layout: CardLayoutMetrics,
    row_sizes: Rc<Vec<Size<Pixels>>>,
    cached_table_shape: (usize, i32, i32),
    cached_table_layout: TableLayoutMetrics,
    table_row_sizes: Rc<Vec<Size<Pixels>>>,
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
    _subscriptions: Vec<Subscription>,
}

impl RadarGridView {
    fn shadowbox_title_a_placeholder(locale: Locale) -> &'static str {
        locale.pick(
            "Candidate Title A (e.g., I Tested 7 AI Workflows So You Don't Have To)",
            "候选标题 A（例如：我实测了 7 套 AI 工作流，结果完全出乎意料）",
        )
    }

    fn shadowbox_title_b_placeholder(locale: Locale) -> &'static str {
        locale.pick(
            "Optional Title B for A/B blind test in the same feed...",
            "可选候选标题 B（同屏混排做 A/B 盲测对比）...",
        )
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let initial_locale = store_entity.read(cx).locale;
        let thumb_cache = BoundedImageCache::new(BoundedImageCacheConfig::grid_thumbnails(), cx);

        let max_subs_select = cx.new(|cx| {
            SelectState::new(
                build_max_subs_options(initial_locale),
                Some(IndexPath::default().row(3)), // Default: <= 50K
                window,
                cx,
            )
        });
        let min_mult_select = cx.new(|cx| {
            SelectState::new(
                build_min_mult_options(initial_locale),
                Some(IndexPath::default().row(2)), // Default: >= 3.5x
                window,
                cx,
            )
        });
        let lang_select = cx.new(|cx| {
            SelectState::new(
                build_lang_options(initial_locale),
                Some(IndexPath::default().row(0)), // Default: EN
                window,
                cx,
            )
        });
        let window_select = cx.new(|cx| {
            SelectState::new(
                build_window_options(initial_locale),
                Some(IndexPath::default().row(6)), // Default: 180d
                window,
                cx,
            )
        });
        let per_channel_select = cx.new(|cx| {
            SelectState::new(
                build_per_channel_options(initial_locale),
                Some(IndexPath::default().row(1)), // Default: Max 2
                window,
                cx,
            )
        });
        let style_select = cx.new(|cx| {
            SelectState::new(
                build_style_options(initial_locale),
                Some(IndexPath::default().row(0)), // Default: All
                window,
                cx,
            )
        });
        let sort_select = cx.new(|cx| {
            SelectState::new(
                build_sort_options(initial_locale),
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

        let mut subscriptions = Vec::with_capacity(10);

        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| match event {
                StoreEvent::LocaleChanged(locale) => {
                    this.refresh_localized_selects(*locale, window, cx);
                    this.shadowbox_title_a.update(cx, |s, cx| {
                        s.set_placeholder(Self::shadowbox_title_a_placeholder(*locale), window, cx);
                    });
                    this.shadowbox_title_b.update(cx, |s, cx| {
                        s.set_placeholder(Self::shadowbox_title_b_placeholder(*locale), window, cx);
                    });
                    cx.notify();
                }
                StoreEvent::FiltersSynced => {
                    let (filters, lang) = {
                        let s = cx.global::<GlobalStore>().read(cx);
                        (s.filters.clone(), s.search_lang.clone())
                    };
                    this.sync_selects_from_filter_spec(&filters, &lang, window, cx);
                    cx.notify();
                }
                StoreEvent::NavChanged(_) | StoreEvent::ViewModeChanged(_) => {
                    this.scroll_handle.set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
                StoreEvent::CachesCleared => {
                    this.thumb_cache
                        .update(cx, |cache, cx| cache.clear(window, cx));
                    cx.notify();
                }
                StoreEvent::OutliersUpdated
                | StoreEvent::PacksUpdated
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
            &max_subs_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<u64>>>, _, cx| {
                if let SelectEvent::Confirm(Some(max_subs)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.max_subs = *max_subs);
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &min_mult_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<u32>>>, _, cx| {
                if let SelectEvent::Confirm(Some(tenths)) = ev {
                    let mult = f64::from(*tenths) / 10.0;
                    Self::mutate_filter_spec(cx, |spec| {
                        spec.min_multiplier = mult;
                        spec.min_views_to_subs = if mult <= 0.0 {
                            0.0
                        } else if (mult - 3.5).abs() < 0.05 {
                            3.0
                        } else {
                            mult
                        };
                    });
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &lang_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<SharedString>>>, _, cx| {
                if let SelectEvent::Confirm(Some(lang)) = ev {
                    GlobalStore::get(cx)
                        .update(cx, |store, cx| store.set_search_language(lang.clone(), cx));
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &window_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<u32>>>, _, cx| {
                if let SelectEvent::Confirm(Some(days)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.max_age_days = *days);
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &per_channel_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<usize>>>, _, cx| {
                if let SelectEvent::Confirm(Some(cap)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.max_per_channel = *cap);
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &style_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<Option<ContentStyle>>>>, _, cx| {
                if let SelectEvent::Confirm(Some(style)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.style = *style);
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &sort_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<SortBy>>>, _, cx| {
                if let SelectEvent::Confirm(Some(sort_by)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.sort_by = *sort_by);
                }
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

        Self {
            scroll_handle: VirtualListScrollHandle::new(),
            thumb_cache,
            measured_viewport_width: None,
            cached_shape: (0, 1, 0, 100, 10, false),
            cached_card_layout: CardLayoutMetrics::default(),
            row_sizes: Rc::new(Vec::new()),
            cached_table_shape: (0, 0, 100),
            cached_table_layout: TableLayoutMetrics::for_viewport_width(px(780.0), 1.0),
            table_row_sizes: Rc::new(Vec::new()),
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

    pub const fn is_shadowbox_open(&self) -> bool {
        self.shadowbox_open
    }

    pub const fn is_shadowbox_180px_mode(&self) -> bool {
        self.shadowbox_180px_mode
    }

    pub const fn is_shadowbox_blind_mode(&self) -> bool {
        self.shadowbox_blind_mode
    }

    pub const fn shadowbox_shuffle_seed(&self) -> u64 {
        self.shadowbox_shuffle_seed
    }

    pub const fn shadowbox_title_a_state(&self) -> &Entity<InputState> {
        &self.shadowbox_title_a
    }

    pub const fn shadowbox_title_b_state(&self) -> &Entity<InputState> {
        &self.shadowbox_title_b
    }

    pub fn set_shadowbox_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.shadowbox_open == open {
            return;
        }
        self.shadowbox_open = open;
        if open {
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.set_radar_view_mode(RadarViewMode::Grid, cx);
            });
        } else {
            self.shadowbox_180px_mode = false;
        }
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    pub fn set_shadowbox_180px_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.shadowbox_180px_mode == enabled {
            return;
        }
        self.shadowbox_180px_mode = enabled;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    pub fn set_shadowbox_blind_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.shadowbox_blind_mode == enabled {
            return;
        }
        self.shadowbox_blind_mode = enabled;
        cx.notify();
    }

    pub fn set_shadowbox_draft_image(
        &mut self,
        next_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(prev) = self.shadowbox_image_path.take()
            && next_path.as_ref() != Some(&prev)
        {
            let resource = Resource::Path(Arc::from(prev));
            self.thumb_cache
                .update(cx, |cache, cx| cache.remove(&resource, window, cx));
        }
        self.shadowbox_image_path = next_path;
        cx.notify();
    }

    pub fn shuffle_shadowbox(&mut self, real_count: usize, cx: &mut Context<Self>) {
        let draft_count = self.active_shadowbox_draft_count(cx);
        let prev_positions =
            compute_shadowbox_insert_indices(real_count, draft_count, self.shadowbox_shuffle_seed);
        let mut next_seed = self.shadowbox_shuffle_seed.wrapping_add(1);
        if real_count > 0 && draft_count > 0 {
            for _ in 0..8 {
                let candidate =
                    compute_shadowbox_insert_indices(real_count, draft_count, next_seed);
                if candidate != prev_positions {
                    break;
                }
                next_seed = next_seed.wrapping_add(1);
            }
        }
        self.shadowbox_shuffle_seed = next_seed;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn active_shadowbox_draft_count(&self, cx: &App) -> usize {
        if !self.shadowbox_open {
            return 0;
        }
        let has_b = !self.shadowbox_title_b.read(cx).value().trim().is_empty();
        if has_b { 2 } else { 1 }
    }

    pub fn shadowbox_draft_positions(&self, real_count: usize, cx: &App) -> Vec<usize> {
        let draft_count = self.active_shadowbox_draft_count(cx);
        compute_shadowbox_insert_indices(real_count, draft_count, self.shadowbox_shuffle_seed)
    }

    fn build_shadowbox_drafts(&self, locale: Locale, cx: &App) -> Vec<ShadowBoxDraft> {
        if !self.shadowbox_open {
            return Vec::new();
        }
        let (channel_title, subs) = {
            let store = cx.global::<GlobalStore>().read(cx);
            if let Some(self_id) = store.self_channel_id.as_deref()
                && let Some(profile) = store.channel_dna_profiles.get(self_id)
            {
                (
                    SharedString::from(profile.channel_title.clone()),
                    profile.subs.max(1_000),
                )
            } else {
                (
                    SharedString::from(locale.pick("Your Channel", "你的频道")),
                    12_400,
                )
            }
        };

        let raw_a = self.shadowbox_title_a.read(cx).value();
        let title_a: SharedString = if raw_a.trim().is_empty() {
            locale
                .pick(
                    "Your Next Outlier Title (Type in Draft A above)",
                    "你的下一期爆款候选标题（在上方输入草稿 A）",
                )
                .into()
        } else {
            raw_a.trim().to_owned().into()
        };

        let mut drafts = vec![ShadowBoxDraft {
            slot_key: "a",
            variant_label: locale.pick("DRAFT A", "草稿 A").into(),
            title: title_a,
            channel_title: channel_title.clone(),
            subs,
            image_path: self.shadowbox_image_path.clone(),
            blind_mode: self.shadowbox_blind_mode,
            feed_position_one_based: 1,
        }];

        let raw_b = self.shadowbox_title_b.read(cx).value();
        if !raw_b.trim().is_empty() {
            drafts.push(ShadowBoxDraft {
                slot_key: "b",
                variant_label: locale.pick("DRAFT B", "草稿 B").into(),
                title: raw_b.trim().to_owned().into(),
                channel_title,
                subs,
                image_path: self.shadowbox_image_path.clone(),
                blind_mode: self.shadowbox_blind_mode,
                feed_position_one_based: 2,
            });
        }
        drafts
    }

    fn pick_shadowbox_image(locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        let prompt_title: SharedString = locale
            .pick(
                "Select Local Cover Draft (PNG / JPG / WebP)",
                "选择本地封面草图（PNG / JPG / WebP）",
            )
            .into();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt_title),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(chosen) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |view, window, cx| {
                if is_supported_draft_image(&chosen) {
                    view.set_shadowbox_draft_image(Some(chosen), window, cx);
                } else {
                    window.push_notification(
                        (
                            NotificationType::Warning,
                            locale.pick(
                                "Please pick a PNG, JPG, or WebP image file.",
                                "请选择 PNG、JPG 或 WebP 格式的本地封面图片。",
                            ),
                        ),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn mutate_filter_spec(cx: &mut Context<Self>, edit: impl FnOnce(&mut FilterSpec)) {
        let mut next = cx.global::<GlobalStore>().read(cx).filters.clone();
        edit(&mut next);
        GlobalStore::get(cx).update(cx, |store, cx| store.update_filters(next, cx));
    }

    fn sync_selects_from_filter_spec(
        &mut self,
        spec: &FilterSpec,
        lang: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mult_tenths = min_mult_tenths_from_f64(spec.min_multiplier);
        self.max_subs_select.update(cx, |s, cx| {
            s.set_selected_value(&spec.max_subs, window, cx);
        });
        self.min_mult_select.update(cx, |s, cx| {
            s.set_selected_value(&mult_tenths, window, cx);
        });
        self.lang_select.update(cx, |s, cx| {
            s.set_selected_value(lang, window, cx);
        });
        self.window_select.update(cx, |s, cx| {
            s.set_selected_value(&spec.max_age_days, window, cx);
        });
        self.per_channel_select.update(cx, |s, cx| {
            s.set_selected_value(&spec.max_per_channel, window, cx);
        });
        self.style_select.update(cx, |s, cx| {
            s.set_selected_value(&spec.style, window, cx);
        });
        self.sort_select.update(cx, |s, cx| {
            s.set_selected_value(&spec.sort_by, window, cx);
        });
    }

    fn reset_all_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (defaults, lang) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.radar_mode.default_filter_spec(),
                store.search_lang.clone(),
            )
        };
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.sync_selects_from_filter_spec(&defaults, &lang, window, cx);
        GlobalStore::get(cx).update(cx, crate::states::AppStore::reset_all_filters);
    }

    fn refresh_localized_selects(
        &mut self,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.max_subs_select.update(cx, |s, cx| {
            let cur = s.selected_value().copied();
            s.set_items(build_max_subs_options(locale), window, cx);
            if let Some(val) = cur {
                s.set_selected_value(&val, window, cx);
            }
        });
        self.min_mult_select.update(cx, |s, cx| {
            let cur = s.selected_value().copied();
            s.set_items(build_min_mult_options(locale), window, cx);
            if let Some(val) = cur {
                s.set_selected_value(&val, window, cx);
            }
        });
        self.lang_select.update(cx, |s, cx| {
            let cur = s.selected_value().cloned();
            s.set_items(build_lang_options(locale), window, cx);
            if let Some(val) = cur {
                s.set_selected_value(&val, window, cx);
            }
        });
        self.window_select.update(cx, |s, cx| {
            let cur = s.selected_value().copied();
            s.set_items(build_window_options(locale), window, cx);
            if let Some(val) = cur {
                s.set_selected_value(&val, window, cx);
            }
        });
        self.per_channel_select.update(cx, |s, cx| {
            let cur = s.selected_value().copied();
            s.set_items(build_per_channel_options(locale), window, cx);
            if let Some(val) = cur {
                s.set_selected_value(&val, window, cx);
            }
        });
        self.style_select.update(cx, |s, cx| {
            let cur = s.selected_value().copied();
            s.set_items(build_style_options(locale), window, cx);
            if let Some(val) = cur {
                s.set_selected_value(&val, window, cx);
            }
        });
        self.sort_select.update(cx, |s, cx| {
            let cur = s.selected_value().copied();
            s.set_items(build_sort_options(locale), window, cx);
            if let Some(val) = cur {
                s.set_selected_value(&val, window, cx);
            }
        });
    }

    fn sync_row_geometry(
        &mut self,
        total_items: usize,
        fallback_width: Pixels,
        ui_scale: f32,
        active_card_radius: Pixels,
        compact_180px: bool,
    ) -> (usize, CardLayoutMetrics) {
        let scroll_w = self.scroll_handle.bounds().size.width;
        let viewport_w = self
            .measured_viewport_width
            .filter(|w| *w > px(64.0))
            .unwrap_or(if scroll_w > px(64.0) {
                scroll_w
            } else {
                fallback_width
            });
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

    fn sync_table_geometry(
        &mut self,
        total_items: usize,
        fallback_width: Pixels,
        ui_scale: f32,
    ) -> (Pixels, TableLayoutMetrics) {
        let scroll_w = self.scroll_handle.bounds().size.width;
        let viewport_w = self
            .measured_viewport_width
            .filter(|w| *w > px(64.0))
            .unwrap_or(if scroll_w > px(64.0) {
                scroll_w
            } else {
                fallback_width
            });
        let width_bucket = viewport_w.as_f32().round() as i32;
        let scale_bucket = (ui_scale * 100.0).round() as i32;
        if self.cached_table_shape != (total_items, width_bucket, scale_bucket) {
            let layout = TableLayoutMetrics::for_viewport_width(viewport_w, ui_scale);
            self.cached_table_shape = (total_items, width_bucket, scale_bucket);
            self.cached_table_layout = layout;
            self.table_row_sizes = Rc::new(vec![size(viewport_w, layout.row_height); total_items]);
        }
        (viewport_w, self.cached_table_layout)
    }

    pub const fn active_table_layout(&self) -> TableLayoutMetrics {
        self.cached_table_layout
    }

    fn has_non_default_filters(mode: RadarMode, filters: &FilterSpec) -> bool {
        let defaults = mode.default_filter_spec();
        !filters.keyword.trim().is_empty()
            || filters.max_subs != defaults.max_subs
            || (filters.min_multiplier - defaults.min_multiplier).abs() > 0.05
            || filters.max_age_days != defaults.max_age_days
            || filters.max_per_channel != defaults.max_per_channel
            || filters.style != defaults.style
            || filters.include_long != defaults.include_long
            || filters.sort_by != defaults.sort_by
    }

    fn render_mode_switcher(
        radar_mode: RadarMode,
        locale: Locale,
        ctrl_h: Pixels,
        pal: &OutspikePalette,
        cx: &App,
    ) -> impl IntoElement {
        let s = locale.strings();
        let r_ctrl = control_radius(cx);
        let r_inner = pill_radius(4.0, cx);
        let fs_mode = scaled_f32(11.2, cx);
        let icon_sz = scaled_f32(11.5, cx);
        let is_outlier = radar_mode == RadarMode::Outlier;
        let is_fresh = radar_mode == RadarMode::FreshBreakout;

        h_flex()
            .id("radar-mode-switcher")
            .test_support()
            .flex_shrink_0()
            .h(ctrl_h)
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(r_ctrl)
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .id("btn-mode-outlier")
                    .test_support()
                    .h_full()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(7.0))
                    .rounded(r_inner)
                    .cursor_pointer()
                    .text_size(fs_mode)
                    .when(is_outlier, |el| {
                        el.bg(pal.accent).text_color(pal.accent_fg).font_bold()
                    })
                    .when(!is_outlier, |el| {
                        el.text_color(pal.text_sec)
                            .hover(|st| st.text_color(pal.text))
                    })
                    .on_click(|_, _, cx| {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.set_radar_mode(RadarMode::Outlier, cx);
                        });
                    })
                    .child(Icon::new(IconName::Crosshair).size(icon_sz))
                    .child(s.mode_outlier),
            )
            .child(
                h_flex()
                    .id("btn-mode-fresh")
                    .test_support()
                    .h_full()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(7.0))
                    .rounded(r_inner)
                    .cursor_pointer()
                    .text_size(fs_mode)
                    .when(is_fresh, |el| {
                        el.bg(pal.mega_bg)
                            .text_color(gpui_kit::rgb(0x00ff_ffff))
                            .font_bold()
                    })
                    .when(!is_fresh, |el| {
                        el.text_color(pal.text_sec)
                            .hover(|st| st.text_color(pal.text))
                    })
                    .on_click(|_, _, cx| {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.set_radar_mode(RadarMode::FreshBreakout, cx);
                        });
                    })
                    .child(Icon::new(IconName::Flame).size(icon_sz))
                    .child(s.mode_fresh_breakout),
            )
    }

    fn render_view_mode_switcher(
        radar_view_mode: RadarViewMode,
        locale: Locale,
        ctrl_h: Pixels,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let r_ctrl = control_radius(cx);
        let r_inner = pill_radius(4.0, cx);
        let icon_sz = scaled_f32(12.5, cx);
        let is_grid = radar_view_mode == RadarViewMode::Grid;
        let is_table = radar_view_mode == RadarViewMode::CompactTable;
        let grid_tip: SharedString = locale
            .pick(
                "Cover Wall Grid (16:9 thumbnails)",
                "封面墙网格（16:9 比例大图）",
            )
            .into();
        let table_tip: SharedString = locale
            .pick(
                "Compact Leaderboard Table (15-20 rows/screen)",
                "紧凑热榜视图（120Hz 同屏速扫 15-20 条）",
            )
            .into();

        h_flex()
            .id("radar-view-switcher")
            .test_support()
            .flex_shrink_0()
            .h(ctrl_h)
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(r_ctrl)
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .id("btn-view-grid")
                    .test_support()
                    .h_full()
                    .w(scaled_px(px(24.0), cx))
                    .items_center()
                    .justify_center()
                    .rounded(r_inner)
                    .cursor_pointer()
                    .when(is_grid, |el| el.bg(pal.accent).text_color(pal.accent_fg))
                    .when(!is_grid, |el| {
                        el.text_color(pal.text_sec)
                            .hover(|st| st.text_color(pal.text))
                    })
                    .tooltip(move |window, cx| Tooltip::new(grid_tip.clone()).build(window, cx))
                    .on_click(|_, _, cx| {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.set_radar_view_mode(RadarViewMode::Grid, cx);
                        });
                    })
                    .child(Icon::new(IconName::LayoutGrid).size(icon_sz)),
            )
            .child(
                h_flex()
                    .id("btn-view-table")
                    .test_support()
                    .h_full()
                    .w(scaled_px(px(24.0), cx))
                    .items_center()
                    .justify_center()
                    .rounded(r_inner)
                    .cursor_pointer()
                    .when(is_table, |el| el.bg(pal.accent).text_color(pal.accent_fg))
                    .when(!is_table, |el| {
                        el.text_color(pal.text_sec)
                            .hover(|st| st.text_color(pal.text))
                    })
                    .tooltip(move |window, cx| Tooltip::new(table_tip.clone()).build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.shadowbox_open {
                            this.shadowbox_open = false;
                            this.shadowbox_180px_mode = false;
                        }
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.set_radar_view_mode(RadarViewMode::CompactTable, cx);
                        });
                    }))
                    .child(Icon::new(IconName::List).size(icon_sz)),
            )
    }

    fn render_filter_bar(
        &self,
        modes: (RadarMode, RadarViewMode),
        include_long: bool,
        locale: Locale,
        has_filter_overrides: bool,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (radar_mode, radar_view_mode) = modes;
        let s = locale.strings();
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let sw = |w: f32| scaled_px(px(w), cx);
        let (subs_w, mult_w, lang_w, win_w, cap_w, style_w, sort_w) = match locale {
            Locale::En => (
                sw(108.0),
                sw(108.0),
                sw(90.0),
                sw(102.0),
                sw(106.0),
                sw(132.0),
                sw(152.0),
            ),
            Locale::ZhCn => (
                sw(112.0),
                sw(112.0),
                sw(100.0),
                sw(108.0),
                sw(112.0),
                sw(138.0),
                sw(158.0),
            ),
        };

        h_flex()
            .id("radar-filter-bar")
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .px_4()
            .py(px(8.0))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(Self::render_mode_switcher(
                radar_mode, locale, ctrl_h, pal, cx,
            ))
            .child(fixed_select_box(
                subs_w,
                ctrl_h,
                Select::new(&self.max_subs_select)
                    .id("filter-select-max-subs")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(144.0))
                    .title_prefix(format!("{}: ", s.filter_max_subs)),
            ))
            .child(fixed_select_box(
                mult_w,
                ctrl_h,
                Select::new(&self.min_mult_select)
                    .id("filter-select-min-mult")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(144.0))
                    .title_prefix(format!("{}: ", s.filter_min_multiplier)),
            ))
            .child(fixed_select_box(
                lang_w,
                ctrl_h,
                Select::new(&self.lang_select)
                    .id("filter-select-lang")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(132.0))
                    .title_prefix(format!("{}: ", s.filter_language)),
            ))
            .child(fixed_select_box(
                win_w,
                ctrl_h,
                Select::new(&self.window_select)
                    .id("filter-select-window")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(136.0))
                    .title_prefix(format!("{}: ", s.filter_time_window)),
            ))
            .child(fixed_select_box(
                cap_w,
                ctrl_h,
                Select::new(&self.per_channel_select)
                    .id("filter-select-per-channel")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(152.0))
                    .title_prefix(format!("{}: ", s.filter_per_channel_cap)),
            ))
            .child(fixed_select_box(
                style_w,
                ctrl_h,
                Select::new(&self.style_select)
                    .id("filter-select-style")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(176.0))
                    .title_prefix(format!("{}: ", s.filter_style)),
            ))
            .child(
                Button::new("btn-filter-include-long")
                    .h(ctrl_h)
                    .px(px(8.0))
                    .when(include_long, Button::primary)
                    .when(!include_long, Button::outline)
                    .icon(IconName::Clock)
                    .label(s.filter_include_long)
                    .tooltip(locale.pick(
                        "Include >20min deep long-form videos when scanning YouTube (queries both 4-20m and >20m)",
                        "扫描时额外包含 >20 分钟深度长片（同时检索 4-20 分钟与 >20 分钟长视频）",
                    ))
                    .on_click(|_, _, cx| {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.set_include_long(!store.filters.include_long, cx);
                        });
                    }),
            )
            .child(
                h_flex()
                    .ml_auto()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
                    .when(has_filter_overrides, |el| {
                        el.child(
                            Button::new("filter-bar-reset")
                                .ghost()
                                .h(ctrl_h)
                                .px(px(8.0))
                                .icon(IconName::RotateCw)
                                .label(locale.pick("Reset", "重置"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.reset_all_filters(window, cx);
                                })),
                        )
                    })
                    .child(fixed_select_box(
                        sort_w,
                        ctrl_h,
                        Select::new(&self.sort_select)
                            .id("filter-select-sort")
                            .w_full()
                            .h(ctrl_h)
                            .menu_width(sw(210.0))
                            .title_prefix(format!("{}: ", s.filter_sort_by)),
                    ))
                    .child(Self::render_view_mode_switcher(
                        radar_view_mode,
                        locale,
                        ctrl_h,
                        pal,
                        cx,
                    ))
                    .child(
                        Button::new("btn-shadowbox-toggle")
                            .h(ctrl_h)
                            .px(px(8.5))
                            .when(self.shadowbox_open, Button::primary)
                            .when(!self.shadowbox_open, Button::outline)
                            .icon(IconName::Image)
                            .label(locale.pick("Test My Draft", "盲测草稿"))
                            .tooltip(locale.pick(
                                "180px Feed Shadow-Boxing: mix your local cover draft & title into real outliers",
                                "180px 信息流封面 x 标题盲测沙盒：将本地草图混排进真实爆款网格",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_shadowbox_open(!this.shadowbox_open, cx);
                            })),
                    )
                    .child(
                        Button::new("btn-export-outliers")
                            .outline()
                            .h(ctrl_h)
                            .px(px(8.5))
                            .icon(IconName::Download)
                            .label(locale.pick("Export", "导出"))
                            .dropdown_menu_with_anchor(
                                gpui_kit::Anchor::TopRight,
                                move |menu, _window, _cx| {
                                    menu.item(
                                        PopupMenuItem::new(
                                            locale.pick("Export JSON (.json)", "导出 JSON (.json)"),
                                        )
                                        .icon(IconName::Code)
                                        .action(Box::new(ExportJson))
                                        .on_click(
                                            |_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.export_visible_outliers(
                                                        ExportFormat::Json,
                                                        cx,
                                                    );
                                                });
                                            },
                                        ),
                                    )
                                    .item(
                                        PopupMenuItem::new(
                                            locale.pick("Export CSV (.csv)", "导出 CSV (.csv)"),
                                        )
                                        .icon(IconName::FileText)
                                        .action(Box::new(ExportCsv))
                                        .on_click(
                                            |_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.export_visible_outliers(
                                                        ExportFormat::Csv,
                                                        cx,
                                                    );
                                                });
                                            },
                                        ),
                                    )
                                },
                            ),
                    ),
            )
    }

    fn render_watchlist_banner(
        props: &WatchlistBannerProps<'_>,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let watched_all = props.watched_all;
        let health_by_channel = props.health_by_channel;
        let group_filter = props.group_filter;
        let named_groups = props.named_groups;
        let ungrouped_count = props.ungrouped_count;
        let window_days = props.window_days;
        let sort_by = props.sort_by;
        let duration_mode = props.duration_mode;
        let refreshing = props.refreshing;
        let rss_refreshing = props.rss_refreshing;
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let fs_hdr = scaled_f32(11.5, cx);
        let fs_label = scaled_f32(10.6, cx);
        let fs_title = scaled_f32(12.0, cx);
        let fs_sub = scaled_f32(10.5, cx);

        let visible_watched: Vec<&WatchedChannel> = watched_all
            .iter()
            .filter(|ch| match group_filter {
                None => true,
                Some(target) => ch.normalized_group() == target.trim(),
            })
            .collect();

        let default_import_group = group_filter
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .unwrap_or("")
            .to_owned();

        let window_opts: [(Option<u32>, &'static str, &'static str); 5] = [
            (
                Some(1),
                "wl-win-1d",
                locale.pick("Today (24h)", "今日(24h)"),
            ),
            (Some(5), "wl-win-5d", locale.pick("5d", "5日")),
            (Some(7), "wl-win-7d", locale.pick("7d", "7日")),
            (Some(30), "wl-win-30d", locale.pick("30d", "30日")),
            (None, "wl-win-all", locale.pick("All", "全部")),
        ];

        let sort_opts: [(SortBy, &'static str, &'static str); 4] = [
            (
                SortBy::ViewsPerHour,
                "wl-sort-vph",
                locale.pick("VPH Surge", "VPH 小时飙升"),
            ),
            (
                SortBy::ViewsPerDay,
                "wl-sort-velocity",
                locale.pick("Daily Velocity", "日均流速"),
            ),
            (
                SortBy::OutlierMultiplier,
                "wl-sort-mult",
                locale.pick("Multiplier", "频道倍数"),
            ),
            (
                SortBy::TotalViews,
                "wl-sort-views",
                locale.pick("Total Views", "总播放量"),
            ),
        ];

        let duration_opts: [(WatchlistDurationMode, &'static str); 3] = [
            (WatchlistDurationMode::LongformOnly, "wl-dur-longform"),
            (WatchlistDurationMode::IncludeShortClips, "wl-dur-clips"),
            (WatchlistDurationMode::All, "wl-dur-all"),
        ];

        let any_syncing = refreshing || rss_refreshing;
        let show_ungrouped_pill = ungrouped_count > 0 && !named_groups.is_empty();

        v_flex()
            .id("watchlist-header-banner")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py_3()
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            // Row 1: Header + Group/Import management + Dual Refresh Triggers (RSS 0-Quota vs Deep 50/ch)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .text_size(fs_hdr)
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::Eye).size(px(13.0)))
                            .child(if visible_watched.len() == watched_all.len() {
                                format!(
                                    "{} ({}) · {}",
                                    locale.pick("TRACKED BENCHMARK CHANNELS", "分组垂直频道热点雷达"),
                                    watched_all.len(),
                                    locale.pick(
                                        "Click any creator for Creator Lab",
                                        "点击任意作者进入 Creator Lab"
                                    )
                                )
                            } else {
                                format!(
                                    "{} ({}/{})",
                                    locale.pick("TRACKED BENCHMARK CHANNELS", "分组垂直频道热点雷达"),
                                    visible_watched.len(),
                                    watched_all.len()
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-watchlist-manage-groups")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Tag)
                                    .label(locale.pick("Edit Groups", "编辑分组"))
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_watchlist_group_dialog(None, window, cx);
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-watchlist-import-export")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::FolderOpen)
                                    .label(locale.pick("Import / Export", "批量导入"))
                                    .on_click(move |_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_watchlist_import_dialog(
                                                default_import_group.clone(),
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-watchlist-rss-fast")
                                    .primary()
                                    .xsmall()
                                    .icon(IconName::Zap)
                                    .loading(rss_refreshing)
                                    .disabled(any_syncing && !rss_refreshing)
                                    .label(locale.pick(
                                        "RSS Fast Scan (Low Quota)",
                                        "RSS 今日快扫（极省配额）",
                                    ))
                                    .tooltip(locale.pick(
                                        "Probes official YouTube channel RSS feeds at 0 quota, then batch-fetches live views & VPH via videos.list (1 unit / 50 videos).",
                                        "0 配额探测 YouTube 官方频道 RSS 最新视频，再批量查询实时播放量与 VPH（50 条仅 1 点配额）。",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.fast_scan_watchlist_rss_now(cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-refresh-watchlist")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::RefreshCw)
                                    .loading(refreshing)
                                    .disabled(any_syncing && !refreshing)
                                    .label(locale.pick("Deep Refresh", "深度强刷"))
                                    .tooltip(locale.pick(
                                        "Pulls up to 50 uploads per channel via playlistItems.list (1 unit/ch) and refreshes live subscriber & median baselines.",
                                        "绕过 24h 缓存，单频道深度拉取最新 50 期视频（仍仅 1 点/频道）并刷新订阅与中位数基线。",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.refresh_watchlist_now(true, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            // Row 2: Channel Group Filter Pills
            .child(
                h_flex()
                    .id("watchlist-group-pills")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(fs_label)
                            .font_semibold()
                            .text_color(pal.text_muted)
                            .child(locale.pick("Group:", "分组：")),
                    )
                    .child(
                        Button::new("wl-group-all")
                            .xsmall()
                            .when(group_filter.is_none(), Button::primary)
                            .when(group_filter.is_some(), Button::outline)
                            .label(format!(
                                "{} ({})",
                                locale.pick("All Groups", "全部频道"),
                                watched_all.len()
                            ))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_watchlist_group_filter(None, cx);
                                });
                            }),
                    )
                    .children(named_groups.iter().enumerate().map(|(idx, (name, cnt))| {
                        let active = group_filter == Some(name.as_str());
                        let target_group = name.clone();
                        Button::new(SharedString::from(format!("wl-group-item-{idx}")))
                            .xsmall()
                            .when(active, Button::primary)
                            .when(!active, Button::outline)
                            .label(format!("{name} ({cnt})"))
                            .on_click(move |_, _, cx| {
                                let g = target_group.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_watchlist_group_filter(Some(g), cx);
                                });
                            })
                    }))
                    .when(show_ungrouped_pill, |el| {
                        let active = group_filter == Some("");
                        el.child(
                            Button::new("wl-group-ungrouped")
                                .xsmall()
                                .when(active, Button::primary)
                                .when(!active, Button::outline)
                                .label(format!(
                                    "{} ({ungrouped_count})",
                                    locale.pick("Ungrouped", "未分组")
                                ))
                                .on_click(|_, _, cx| {
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.set_watchlist_group_filter(Some(String::new()), cx);
                                    });
                                }),
                        )
                    }),
            )
            // Row 3: Recency Window (Today 24h / 5d / 7d / 30d / All) + Sort (VPH / Velocity / Mult / Views) + Duration Mode
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(fs_label)
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .mr_0p5()
                                    .child(locale.pick("Window:", "窗口：")),
                            )
                            .children(window_opts.into_iter().map(|(win_opt, btn_id, label)| {
                                let active = window_days == win_opt;
                                Button::new(btn_id)
                                    .xsmall()
                                    .when(active, Button::primary)
                                    .when(!active, Button::outline)
                                    .label(label)
                                    .on_click(move |_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.set_watchlist_window(win_opt, cx);
                                        });
                                    })
                            })),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(fs_label)
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .mr_0p5()
                                    .child(locale.pick("Sort:", "排序：")),
                            )
                            .children(sort_opts.into_iter().map(|(sort_opt, btn_id, label)| {
                                let active = sort_by == sort_opt;
                                Button::new(btn_id)
                                    .xsmall()
                                    .when(active, Button::primary)
                                    .when(!active, Button::outline)
                                    .label(label)
                                    .on_click(move |_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.set_watchlist_sort(sort_opt, cx);
                                        });
                                    })
                            })),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(fs_label)
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .mr_0p5()
                                    .child(locale.pick("Length:", "时长：")),
                            )
                            .children(duration_opts.into_iter().map(|(dur_opt, btn_id)| {
                                let active = duration_mode == dur_opt;
                                Button::new(btn_id)
                                    .xsmall()
                                    .when(active, Button::primary)
                                    .when(!active, Button::outline)
                                    .label(dur_opt.label(locale))
                                    .on_click(move |_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.set_watchlist_duration_mode(dur_opt, cx);
                                        });
                                    })
                            })),
                    ),
            )
            // Row 4: Tracked Channel Chips (filtered by active group)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .children(visible_watched.into_iter().map(|ch| {
                        let cid_lab = ch.channel_id.clone();
                        let cid_group = ch.channel_id.clone();
                        let cid_remove = ch.channel_id.clone();
                        let group_badge = ch.normalized_group().to_owned();
                        let health_report = health_by_channel
                            .get(&ch.channel_id)
                            .filter(|rep| rep.has_warnings());
                        let channel_url = if ch.channel_handle.starts_with('@') {
                            format!("https://www.youtube.com/{}", ch.channel_handle)
                        } else if ch.is_handle_stub() {
                            format!("https://www.youtube.com/{}", ch.channel_id)
                        } else {
                            format!("https://www.youtube.com/channel/{}", ch.channel_id)
                        };
                        h_flex()
                            .id(ElementId::Name(
                                format!("watch-card-{}", ch.channel_id).into(),
                            ))
                            .test_support()
                            .items_center()
                            .gap_1p5()
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(r_ctrl)
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .cursor_pointer()
                            .hover(|s| s.border_color(pal.accent))
                            .on_click(move |_, _, cx| {
                                let target = cid_lab.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.open_creator_lab_for_channel_id(&target, false, cx);
                                });
                            })
                            .child(
                                v_flex()
                                    .gap(px(2.0))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .flex_wrap()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .text_size(fs_title)
                                                    .font_bold()
                                                    .text_color(pal.text)
                                                    .child(ch.channel_title.clone()),
                                            )
                                            .when(!group_badge.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .px(px(5.0))
                                                        .py(px(1.0))
                                                        .rounded(r_pill)
                                                        .bg(pal.accent_soft)
                                                        .text_size(scaled_f32(9.6, cx))
                                                        .font_semibold()
                                                        .text_color(pal.accent)
                                                        .child(group_badge),
                                                )
                                            })
                                            .when_some(health_report, |el, rep| {
                                                let cid_key = ch.channel_id.clone();
                                                el.child(
                                                    h_flex()
                                                        .id(ElementId::Name(
                                                            format!("watch-health-{cid_key}").into(),
                                                        ))
                                                        .test_support()
                                                        .items_center()
                                                        .gap_1()
                                                        .children(rep.signals.iter().map(|sig| {
                                                            let (bg_col, fg_col, icon_name) =
                                                                match sig {
                                                                    ChannelHealthSignal::Dormant {
                                                                        ..
                                                                    } => (
                                                                        pal.streak_bg,
                                                                        pal.streak_fg,
                                                                        IconName::Clock,
                                                                    ),
                                                                    ChannelHealthSignal::ShortsHeavy {
                                                                        ..
                                                                    } => (
                                                                        pal.accent_soft,
                                                                        pal.cyan,
                                                                        IconName::Smartphone,
                                                                    ),
                                                                    ChannelHealthSignal::LowOrganicEngagement {
                                                                        ..
                                                                    } => (
                                                                        pal.hot.opacity(0.15),
                                                                        pal.hot,
                                                                        IconName::TriangleAlert,
                                                                    ),
                                                                };
                                                            let tip_text: SharedString =
                                                                sig.tooltip_detail(locale).into();
                                                            let pill_id = ElementId::Name(
                                                                format!(
                                                                    "watch-health-{cid_key}-{}",
                                                                    sig.code()
                                                                )
                                                                .into(),
                                                            );
                                                            h_flex()
                                                                .id(pill_id)
                                                                .test_support()
                                                                .items_center()
                                                                .gap(px(2.5))
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(r_pill)
                                                                .bg(bg_col)
                                                                .text_size(scaled_f32(9.4, cx))
                                                                .font_bold()
                                                                .text_color(fg_col)
                                                                .tooltip(move |window, cx| {
                                                                    Tooltip::new(tip_text.clone())
                                                                        .build(window, cx)
                                                                })
                                                                .child(
                                                                    Icon::new(icon_name)
                                                                        .size(px(9.5))
                                                                        .text_color(fg_col),
                                                                )
                                                                .child(sig.badge_label(locale))
                                                        })),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .text_size(scaled_f32(9.8, cx))
                                                    .font_semibold()
                                                    .text_color(pal.accent)
                                                    .child(locale.pick("Lab ->", "档案 ->")),
                                            ),
                                    )
                                    .child(
                                        div().text_size(fs_sub).text_color(pal.text_muted).child(
                                            format!(
                                                "{} {} · {} {}",
                                                format_compact_views(ch.subs),
                                                locale.strings().metric_subs,
                                                locale.strings().metric_channel_median,
                                                format_compact_views(ch.median_views)
                                            ),
                                        ),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "edit-group-watch-{}",
                                    ch.channel_id
                                )))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Tag)
                                .tooltip(locale.pick("Edit channel group", "编辑频道分组"))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    if !window.has_active_dialog(cx) {
                                        open_watchlist_group_dialog(
                                            Some(cid_group.as_str()),
                                            window,
                                            cx,
                                        );
                                    }
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "open-watch-{}",
                                    ch.channel_id
                                )))
                                .ghost()
                                .xsmall()
                                .icon(IconName::ExternalLink)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.open_url(&channel_url);
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "rm-watch-{}",
                                    ch.channel_id
                                )))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Trash)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.stop_propagation();
                                        let target = cid_remove.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.remove_watched_channel_by_id(&target, cx);
                                        });
                                    },
                                )),
                            )
                    })),
            )
    }

    fn render_saved_workflow_banner(
        active_filter: Option<StudyWorkflowStatus>,
        counts: (usize, usize, usize, usize),
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (total, to_study, adaptable, produced) = counts;
        let fs_hdr = scaled_f32(11.2, cx);
        let options: [(Option<StudyWorkflowStatus>, &'static str, String); 4] = [
            (
                None,
                "saved-status-filter-all",
                format!("{} ({total})", locale.pick("All", "全部")),
            ),
            (
                Some(StudyWorkflowStatus::ToStudy),
                "saved-status-filter-to-study",
                format!(
                    "{} ({to_study})",
                    StudyWorkflowStatus::ToStudy.label(locale)
                ),
            ),
            (
                Some(StudyWorkflowStatus::Adaptable),
                "saved-status-filter-adaptable",
                format!(
                    "{} ({adaptable})",
                    StudyWorkflowStatus::Adaptable.label(locale)
                ),
            ),
            (
                Some(StudyWorkflowStatus::Produced),
                "saved-status-filter-produced",
                format!(
                    "{} ({produced})",
                    StudyWorkflowStatus::Produced.label(locale)
                ),
            ),
        ];

        h_flex()
            .id("saved-workflow-filter-banner")
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .py(px(7.0))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(fs_hdr)
                    .font_bold()
                    .text_color(pal.text_sec)
                    .child(Icon::new(IconName::BookmarkCheck).size(px(13.0)))
                    .child(locale.pick("STUDY PIPELINE STATUS", "选题复盘推进状态")),
            )
            .child(
                h_flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1p5()
                    .children(options.into_iter().map(|(status_opt, btn_id, label)| {
                        let is_active = active_filter == status_opt;
                        Button::new(btn_id)
                            .xsmall()
                            .when(is_active, Button::primary)
                            .when(!is_active, Button::outline)
                            .label(label)
                            .on_click(move |_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_saved_status_filter(status_opt, cx);
                                });
                            })
                    })),
            )
    }

    fn render_shadowbox_bar(
        &self,
        real_count: usize,
        is_dark: bool,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let fs_hdr = scaled_f32(11.5, cx);
        let fs_meta = scaled_f32(10.8, cx);

        let image_name: Option<String> = self
            .shadowbox_image_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|name| {
                let mut chars = name.chars();
                let head: String = chars.by_ref().take(24).collect();
                if chars.next().is_some() {
                    format!("{head}...")
                } else {
                    head
                }
            });

        v_flex()
            .id("shadowbox-workbench-bar")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py(px(9.0))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.accent)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(7.0))
                                    .py(px(2.5))
                                    .rounded(r_pill)
                                    .bg(pal.accent)
                                    .text_color(pal.accent_fg)
                                    .text_size(fs_hdr)
                                    .font_bold()
                                    .child(Icon::new(IconName::Image).size(px(12.0)))
                                    .child(locale.pick("Feed Shadow-Boxing", "信息流草稿盲测")),
                            )
                            .child(
                                Button::new("btn-shadowbox-pick-image")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .icon(IconName::FolderOpen)
                                    .label(image_name.clone().unwrap_or_else(|| {
                                        locale
                                            .pick("Pick Cover (PNG/JPG)", "选择本地封面图")
                                            .to_owned()
                                    }))
                                    .on_click(cx.listener(move |_this, _, window, cx| {
                                        Self::pick_shadowbox_image(locale, window, cx);
                                    })),
                            )
                            .when(image_name.is_some(), |el| {
                                el.child(
                                    Button::new("btn-shadowbox-clear-image")
                                        .ghost()
                                        .h(ctrl_h)
                                        .icon(IconName::Trash)
                                        .tooltip(locale.pick("Clear cover image", "清除封面草图"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_shadowbox_draft_image(None, window, cx);
                                        })),
                                )
                            })
                            .when(real_count == 0, |el| {
                                el.child(
                                    div()
                                        .text_size(fs_meta)
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "Tip: scout a pack to surround your draft with real outliers.",
                                            "提示：先扫描任一赛道，即可把草稿混排进真实爆款堆中盲测。",
                                        )),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-shadowbox-shuffle")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .icon(IconName::Shuffle)
                                    .label(locale.pick("Shuffle", "洗牌换位"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.shuffle_shadowbox(real_count, cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-shadowbox-180px")
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .when(self.shadowbox_180px_mode, Button::primary)
                                    .when(!self.shadowbox_180px_mode, Button::outline)
                                    .icon(IconName::Smartphone)
                                    .label(locale.pick("180px Feed", "180px 小图"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_shadowbox_180px_mode(
                                            !this.shadowbox_180px_mode,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("btn-shadowbox-blind-mask")
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .when(self.shadowbox_blind_mode, Button::primary)
                                    .when(!self.shadowbox_blind_mode, Button::outline)
                                    .icon(if self.shadowbox_blind_mode {
                                        IconName::EyeOff
                                    } else {
                                        IconName::Eye
                                    })
                                    .label(if self.shadowbox_blind_mode {
                                        locale.pick("Blind Mask: ON", "盲测伪装: 开")
                                    } else {
                                        locale.pick("Blind Mask", "盲测伪装")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_shadowbox_blind_mode(
                                            !this.shadowbox_blind_mode,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("btn-shadowbox-theme")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .icon(if is_dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    })
                                    .label(if is_dark {
                                        locale.pick("Light", "切浅色")
                                    } else {
                                        locale.pick("Dark", "切深色")
                                    })
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx)
                                            .update(cx, crate::states::AppStore::toggle_theme);
                                    }),
                            )
                            .child(
                                Button::new("btn-shadowbox-close")
                                    .ghost()
                                    .h(ctrl_h)
                                    .icon(IconName::X)
                                    .tooltip(locale.pick("Close Shadow-Boxing", "关闭盲测沙盒"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_shadowbox_open(false, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_size(fs_meta)
                                    .font_bold()
                                    .text_color(pal.accent)
                                    .child("A"),
                            )
                            .child(
                                div()
                                    .id("shadowbox-title-a-box")
                                    .flex_1()
                                    .min_w_0()
                                    .h(ctrl_h)
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this.shadowbox_title_a.focus_handle(cx).is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.shadowbox_title_a)
                                            .id("shadowbox-title-a")
                                            .cleanable(true),
                                        ctrl_h,
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_size(fs_meta)
                                    .font_bold()
                                    .text_color(pal.cyan)
                                    .child("B"),
                            )
                            .child(
                                div()
                                    .id("shadowbox-title-b-box")
                                    .flex_1()
                                    .min_w_0()
                                    .h(ctrl_h)
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this.shadowbox_title_b.focus_handle(cx).is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.shadowbox_title_b)
                                            .id("shadowbox-title-b")
                                            .cleanable(true),
                                        ctrl_h,
                                    )),
                            ),
                    ),
            )
    }

    fn render_compare_action_bar(
        selected_videos: &[Arc<VideoOutlier>],
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let count = selected_videos.len();
        let ready = (MIN_COMPARE_VIDEOS..=MAX_COMPARE_VIDEOS).contains(&count);
        let batch_channels = watched_channels_from_videos(selected_videos);
        let unique_ch_cnt = batch_channels.len();
        let r_ctrl = control_radius(cx);
        let fs_hdr = scaled_f32(11.5, cx);
        let fs_chip = scaled_f32(10.8, cx);

        let status_copy = if ready {
            locale.pick(
                "Topic Compare Ready · 0 extra quota (reuses local SQLite cache)",
                "横向对比就绪 · 0 额外配额（复用本地 SQLite 缓存字幕/热评/留存波峰）",
            )
        } else {
            locale.pick(
                "Select 1 more video (2--5) to unlock Topic Compare Brief & AI Differentiation Prompt",
                "再勾选 1 条同主题视频（2--5 条）即可生成横向对比简报与 AI 差异化定题指令",
            )
        };

        v_flex()
            .id("compare-action-bar")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .gap_1p5()
            .px_4()
            .py(px(8.0))
            .bg(pal.accent_soft)
            .border_b_1()
            .border_color(pal.accent)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.accent)
                                    .text_color(pal.accent_fg)
                                    .text_size(fs_hdr)
                                    .font_bold()
                                    .child(Icon::new(IconName::Layers).size(px(12.0)))
                                    .child(format!("{count}/{MAX_COMPARE_VIDEOS}")),
                            )
                            .child(
                                div()
                                    .text_size(fs_hdr)
                                    .font_semibold()
                                    .text_color(pal.text)
                                    .child(status_copy),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-compare-copy-ai")
                                    .xsmall()
                                    .when(ready, Button::primary)
                                    .when(!ready, Button::outline)
                                    .disabled(!ready)
                                    .icon(IconName::Sparkles)
                                    .label(
                                        locale.pick("Copy AI Topic Prompt", "复制 AI 差异化定题"),
                                    )
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_compare_ai_prompt(None, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-copy-md")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::Copy)
                                    .label(locale.pick("Copy Brief (.md)", "复制对比简报"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_compare_brief_markdown(cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-export-md")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::FileText)
                                    .label(locale.pick("Export .md", "导出 .md"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_compare_brief(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-export-json")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::Code)
                                    .label(locale.pick("Export .json", "导出 .json"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_compare_brief(true, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-add-watchlist")
                                    .outline()
                                    .xsmall()
                                    .disabled(unique_ch_cnt == 0)
                                    .icon(IconName::UserPlus)
                                    .label(match locale {
                                        Locale::En => {
                                            format!("Add to Watchlist ({unique_ch_cnt})")
                                        }
                                        Locale::ZhCn => {
                                            format!("加入观察分组 ({unique_ch_cnt})")
                                        }
                                    })
                                    .tooltip(locale.pick(
                                        "Batch-add selected videos' channels into an existing or new Watchlist group (auto-deduplicated)",
                                        "将已勾选视频所属频道自动去重并批量归入已有或新建观察分组",
                                    ))
                                    .on_click(move |_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_watchlist_batch_assign_dialog(
                                                &batch_channels,
                                                count,
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-clear")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Trash)
                                    .label(locale.pick("Clear", "清空"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.clear_compare_selection(cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                // Tool-Agnostic Cross-Source Dossier 1-Click Copy / Export Row (Step 4.3, 0 Extra Quota)
                h_flex()
                    .id("compare-dossier-row")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .pt(px(4.0))
                    .border_t_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .text_size(fs_chip)
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::Database).size(px(11.5)))
                            .child(locale.pick(
                                "Cross-Source Dossier (Tool-Agnostic Facts)",
                                "跨源原始素材档案（工具无关事实包）",
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-compare-dossier-copy-md")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::Copy)
                                    .label(locale.pick("Copy Dossier .md", "复制素材档案 MD"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_compare_source_dossier(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-dossier-copy-json")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::Code)
                                    .label(locale.pick("Copy Dossier .json", "复制素材档案 JSON"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_compare_source_dossier(true, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-dossier-export-md")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::Download)
                                    .label(locale.pick("Export Dossier .md", "导出素材档案 .md"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_compare_source_dossier(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-dossier-export-json")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::FileText)
                                    .label(
                                        locale.pick("Export Dossier .json", "导出素材档案 .json"),
                                    )
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_compare_source_dossier(true, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .children(selected_videos.iter().enumerate().map(|(idx, v)| {
                        let vid_remove = v.video_id.clone();
                        let short_title: String = {
                            let mut chars = v.title.chars();
                            let head: String = chars.by_ref().take(28).collect();
                            if chars.next().is_some() {
                                format!("{head}...")
                            } else {
                                head
                            }
                        };
                        h_flex()
                            .id(ElementId::Name(
                                format!("compare-chip-{}", v.video_id).into(),
                            ))
                            .test_support()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(r_ctrl)
                            .bg(pal.bg_card)
                            .border_1()
                            .border_color(pal.border)
                            .text_size(fs_chip)
                            .text_color(pal.text)
                            .cursor_pointer()
                            .hover(|s| s.border_color(pal.accent))
                            .on_click(move |_, _, cx| {
                                let target = vid_remove.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.toggle_compare_video(&target, cx);
                                });
                            })
                            .child(
                                div()
                                    .font_bold()
                                    .text_color(pal.accent)
                                    .child(format!("#{}", idx + 1)),
                            )
                            .child(div().child(short_title))
                            .child(
                                div()
                                    .text_color(pal.text_muted)
                                    .child(format!("{:.1}x", v.outlier_multiplier)),
                            )
                    })),
            )
    }

    fn render_mode_context_bar(
        ctx_info: &DiscoveryModeContext,
        scanning: bool,
        viewport_w: Pixels,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &App,
    ) -> impl IntoElement {
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let now_unix = chrono::Utc::now().timestamp();
        let compact_ctx = viewport_w < px(600.0);
        let r_pill = pill_radius(4.0, cx);
        let fs_badge = scaled_f32(10.2, cx);
        let fs_meta = scaled_f32(10.8, cx);
        let btn_h = scaled_px(px(21.0), cx);

        let (badge_surface, badge_border, badge_ink, badge_icon) = match ctx_info.pool_source {
            PoolSourceKind::ExactModeScan {
                mode: RadarMode::FreshBreakout,
                ..
            } => (pal.mega_bg.opacity(0.16), pal.hot, pal.hot, IconName::Flame),
            PoolSourceKind::ExactModeScan {
                mode: RadarMode::Outlier,
                ..
            } => (pal.accent_soft, pal.accent, pal.accent, IconName::Crosshair),
            PoolSourceKind::MergedOrMismatchedPool { .. } => (
                pal.streak_bg.opacity(0.14),
                pal.streak_bg,
                pal.text,
                IconName::Database,
            ),
            PoolSourceKind::EmptyNotScanned => {
                (pal.bg_elevated, pal.border, pal.text_sec, IconName::Radar)
            }
        };

        let source_badge_text: SharedString = ctx_info.source_badge_label(locale).into();
        let pack_title = ctx_info.target_pack.display_name(locale);
        let freshness_text: SharedString = format!(
            "{pack_title} · {}",
            ctx_info.freshness_summary(now_unix, locale)
        )
        .into();

        let est = &ctx_info.quota_estimate;
        let quota_pill_text: SharedString = if compact_ctx {
            est.format_compact_cost(locale).into()
        } else {
            est.format_with_remaining(locale).into()
        };
        let quota_tip: SharedString = if ctx_info.is_exact_mode_loaded() {
            format!(
                "{} | {}",
                est.format_tooltip_breakdown(locale),
                ctx_info.force_rescan_estimate.format_compact_cost(locale)
            )
            .into()
        } else {
            est.format_tooltip_breakdown(locale).into()
        };
        let quota_fg = if est.exceeds_remaining_quota {
            pal.hot
        } else if est.cache_hit {
            pal.cyan
        } else {
            pal.text_sec
        };
        let quota_border = if est.exceeds_remaining_quota {
            pal.hot
        } else if est.cache_hit {
            pal.cyan
        } else {
            pal.border
        };

        let force_on_click = ctx_info.is_exact_mode_loaded();
        let cta_label: SharedString = ctx_info.action_button_label(compact_ctx, locale).into();
        let cta_disabled = scanning || est.enabled_seed_count == 0;
        let cta_tip = quota_tip.clone();

        h_flex()
            .id("radar-mode-context-bar")
            .test_support()
            .w_full()
            .h(scaled_px(px(26.0), cx))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .bg(pal.bg_sidebar)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1p5()
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .id("radar-context-pool-badge")
                            .test_support()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1()
                            .px(px(6.5))
                            .py(px(1.5))
                            .rounded(r_pill)
                            .bg(badge_surface)
                            .border_1()
                            .border_color(badge_border)
                            .text_size(fs_badge)
                            .font_bold()
                            .text_color(badge_ink)
                            .child(Icon::new(badge_icon).size(px(10.5)).text_color(badge_ink))
                            .child(source_badge_text),
                    )
                    .child(
                        div()
                            .id("radar-context-freshness")
                            .test_support()
                            .min_w_0()
                            .truncate()
                            .text_size(fs_meta)
                            .text_color(pal.text_sec)
                            .tooltip({
                                let full_freshness = freshness_text.clone();
                                move |window, cx| {
                                    Tooltip::new(full_freshness.clone()).build(window, cx)
                                }
                            })
                            .child(freshness_text),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .id("radar-context-quota-pill")
                            .test_support()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1()
                            .px(px(6.5))
                            .py(px(1.5))
                            .rounded(r_pill)
                            .bg(pal.bg_panel)
                            .border_1()
                            .border_color(quota_border)
                            .font_family(mono_font)
                            .text_size(fs_badge)
                            .font_semibold()
                            .text_color(quota_fg)
                            .tooltip(move |window, cx| {
                                Tooltip::new(quota_tip.clone()).build(window, cx)
                            })
                            .child(Icon::new(IconName::Zap).size(px(10.0)).text_color(quota_fg))
                            .child(quota_pill_text),
                    )
                    .child(
                        Button::new("btn-context-scan-mode")
                            .h(btn_h)
                            .px(px(8.0))
                            .xsmall()
                            .when(!force_on_click, Button::primary)
                            .when(force_on_click, Button::outline)
                            .loading(scanning)
                            .disabled(cta_disabled)
                            .icon(if force_on_click {
                                IconName::RefreshCw
                            } else {
                                IconName::Radar
                            })
                            .label(cta_label)
                            .tooltip(cta_tip)
                            .on_click(move |_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.scout_active_pack(force_on_click, cx);
                                });
                            }),
                    ),
            )
    }

    fn render_compact_table_header(
        table_layout: TableLayoutMetrics,
        active_sort_by: SortBy,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let fs_th = scaled_f32(10.2, cx);
        let sort_col = |id: &'static str,
                        label: &'static str,
                        width: Pixels,
                        target_sort: SortBy,
                        cx: &mut Context<Self>| {
            let is_active = active_sort_by == target_sort;
            h_flex()
                .id(id)
                .test_support()
                .w(width)
                .flex_shrink_0()
                .items_center()
                .justify_end()
                .gap(px(2.0))
                .cursor_pointer()
                .text_size(fs_th)
                .font_bold()
                .text_color(if is_active {
                    pal.accent
                } else {
                    pal.text_muted
                })
                .hover(|s| s.text_color(pal.text))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.sort_select.update(cx, |sel, cx| {
                        sel.set_selected_value(&target_sort, window, cx);
                    });
                    Self::mutate_filter_spec(cx, |spec| spec.sort_by = target_sort);
                }))
                .child(div().truncate().child(label))
        };

        h_flex()
            .id("radar-table-header")
            .test_support()
            .w_full()
            .h(scaled_px(px(27.0), cx))
            .flex_shrink_0()
            .items_center()
            .px(table_layout.outer_pad_x)
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(table_layout.col_gap)
                    .px(table_layout.row_pad_x)
                    .child(
                        div()
                            .w(table_layout.actions_w)
                            .flex_shrink_0()
                            .text_size(fs_th)
                            .font_bold()
                            .text_color(pal.text_muted)
                            .child(locale.pick("ACT", "操作")),
                    )
                    .when(table_layout.show_rank_and_subline, |el| {
                        el.child(
                            div()
                                .w(table_layout.rank_w)
                                .flex_shrink_0()
                                .text_size(fs_th)
                                .font_bold()
                                .text_color(pal.text_muted)
                                .child("#"),
                        )
                    })
                    .child(
                        div()
                            .w(table_layout.thumb_w)
                            .flex_shrink_0()
                            .text_size(fs_th)
                            .font_bold()
                            .text_color(pal.text_muted)
                            .child(locale.pick("COVER", "封面")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(fs_th)
                            .font_bold()
                            .text_color(pal.text_muted)
                            .truncate()
                            .child(locale.pick("TITLE / CHANNEL", "标题 / 频道")),
                    )
                    .child(sort_col(
                        "radar-th-vph",
                        "VPH",
                        table_layout.vph_w,
                        SortBy::ViewsPerHour,
                        cx,
                    ))
                    .child(sort_col(
                        "radar-th-vel-mult",
                        locale.pick("VEL x", "流速倍"),
                        table_layout.vel_mult_w,
                        SortBy::VelocityMultiplier,
                        cx,
                    ))
                    .child(sort_col(
                        "radar-th-mult",
                        locale.pick("CH x", "频道倍"),
                        table_layout.ch_mult_w,
                        SortBy::OutlierMultiplier,
                        cx,
                    ))
                    .child(sort_col(
                        "radar-th-views",
                        locale.pick("VIEWS", "总播放"),
                        table_layout.views_w,
                        SortBy::TotalViews,
                        cx,
                    ))
                    .child(sort_col(
                        "radar-th-subs",
                        locale.pick("SUBS", "订阅"),
                        table_layout.subs_w,
                        SortBy::LowestSubs,
                        cx,
                    ))
                    .child(sort_col(
                        "radar-th-age",
                        locale.pick("AGE(H)", "发布h"),
                        table_layout.age_w,
                        SortBy::Newest,
                        cx,
                    )),
            )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "120Hz virtualized table row builder takes pre-resolved immutable row state without re-borrowing GlobalStore."
    )]
    fn render_compact_table_row(
        rank_one_based: usize,
        item: &Arc<VideoOutlier>,
        selected: bool,
        compare_selected: bool,
        study_badge: Option<(StudyWorkflowStatus, bool)>,
        table_layout: TableLayoutMetrics,
        thumb_cache: &Entity<BoundedImageCache>,
        locale: Locale,
        mono_font: SharedString,
        pal: &OutspikePalette,
        cx: &App,
    ) -> gpui_kit::AnyElement {
        let row_id = ElementId::Name(format!("table-row-{}", item.video_id).into());
        let cmp_id = ElementId::Name(format!("table-cmp-{}", item.video_id).into());
        let bm_id = ElementId::Name(format!("table-bm-{}", item.video_id).into());
        let thumb_id = ElementId::Name(format!("table-thumb-img-{}", item.video_id).into());

        let r_row = pill_radius(5.0, cx);
        let r_thumb = pill_radius(3.5, cx);
        let r_act = pill_radius(3.5, cx);
        let fs_title = scaled_f32(
            if table_layout.compact_narrow {
                11.4
            } else {
                12.0
            },
            cx,
        );
        let fs_sub = scaled_f32(10.0, cx);
        let fs_num = scaled_f32(
            if table_layout.compact_narrow {
                10.6
            } else {
                11.3
            },
            cx,
        );
        let icon_sz = if table_layout.compact_narrow {
            px(9.5)
        } else {
            px(11.0)
        };

        let border_col = if selected {
            pal.accent
        } else if compare_selected {
            pal.cyan
        } else {
            pal.border
        };
        let row_bg = if selected {
            pal.accent_soft
        } else {
            pal.bg_card
        };

        let placeholder_surface = pal.bg_elevated;
        let placeholder_ink = pal.text_muted;
        let thumb_el = match item.local_thumb_path.clone() {
            Some(local_path) => img(local_path)
                // Strictly bind BoundedImageCache & apply .rounded(...) on img element (BC-09).
                .image_cache(thumb_cache)
                .id(thumb_id)
                .w(table_layout.thumb_w)
                .h(table_layout.thumb_h)
                .aspect_ratio(16.0 / 9.0)
                .rounded(r_thumb)
                .object_fit(ObjectFit::Cover)
                .with_fallback(move || {
                    h_flex()
                        .w(table_layout.thumb_w)
                        .h(table_layout.thumb_h)
                        .rounded(r_thumb)
                        .bg(placeholder_surface)
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Video)
                                .size(px(12.0))
                                .text_color(placeholder_ink),
                        )
                        .into_any_element()
                })
                .test_support()
                .into_any_element(),
            None => h_flex()
                .id(thumb_id)
                .test_support()
                .w(table_layout.thumb_w)
                .h(table_layout.thumb_h)
                .rounded(r_thumb)
                .bg(placeholder_surface)
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Video)
                        .size(px(12.0))
                        .text_color(placeholder_ink),
                )
                .into_any_element(),
        };

        let vph = item.effective_views_per_hour();
        let vel_mult = item.effective_velocity_multiplier();
        let ch_mult = item.outlier_multiplier;
        let age_h = item.effective_age_hours();
        let is_fresh_hot = item.is_fresh_hot_video();

        let vph_text = format!("{}/h", format_compact_views(vph));
        let vph_col = if is_fresh_hot && vph > 0 {
            pal.hot
        } else if vph >= 500 {
            pal.cyan
        } else {
            pal.text
        };

        let vel_mult_text = if vel_mult >= 100.0 {
            format!("{vel_mult:.0}x")
        } else {
            format!("{vel_mult:.1}x")
        };
        let vel_mult_col = if is_fresh_hot && vel_mult >= 3.0 {
            pal.hot
        } else if vel_mult >= 2.0 {
            pal.cyan
        } else {
            pal.text_sec
        };

        let ch_mult_text = if ch_mult >= 100.0 {
            format!("{ch_mult:.0}x")
        } else {
            format!("{ch_mult:.1}x")
        };
        let ch_mult_col = if ch_mult >= 10.0 {
            pal.hot
        } else if ch_mult >= 3.5 {
            pal.accent
        } else {
            pal.text_sec
        };

        let views_text = format_compact_views(item.views);
        let subs_text = format_compact_views(item.subs);
        let age_text = format_publish_hours_compact(age_h, locale);

        let item_for_select = Arc::clone(item);
        let vid_for_compare = item.video_id.clone();
        let item_for_bookmark = Arc::clone(item);
        let is_bookmarked = item.is_bookmarked;

        h_flex()
            .id(row_id)
            .test_support()
            .w_full()
            .h(table_layout.row_height)
            .items_center()
            .gap(table_layout.col_gap)
            .px(table_layout.row_pad_x)
            .rounded(r_row)
            .bg(row_bg)
            .border_1()
            .border_color(border_col)
            .cursor_pointer()
            .when(!selected, |el| el.hover(|s| s.border_color(pal.text_muted)))
            .on_click(move |_, _window, cx| {
                let chosen = Arc::clone(&item_for_select);
                GlobalStore::get(cx).update(cx, |store, cx| store.select_video(Some(chosen), cx));
            })
            .child(
                // Compare checkbox + Bookmark action pair
                h_flex()
                    .w(table_layout.actions_w)
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        h_flex()
                            .id(cmp_id)
                            .test_support()
                            .size(table_layout.action_box)
                            .rounded(r_act)
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(if compare_selected {
                                pal.accent
                            } else {
                                pal.border
                            })
                            .bg(if compare_selected {
                                pal.accent
                            } else {
                                pal.bg_elevated
                            })
                            .text_color(if compare_selected {
                                pal.accent_fg
                            } else {
                                pal.text_sec
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, _window, cx| {
                                cx.stop_propagation();
                                let vid = vid_for_compare.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.toggle_compare_video(&vid, cx);
                                });
                            })
                            .child(
                                Icon::new(if compare_selected {
                                    IconName::Check
                                } else {
                                    IconName::Plus
                                })
                                .size(icon_sz),
                            ),
                    )
                    .child(
                        h_flex()
                            .id(bm_id)
                            .test_support()
                            .size(table_layout.action_box)
                            .rounded(r_act)
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(if is_bookmarked {
                                pal.spike_badge_bg
                            } else {
                                pal.border
                            })
                            .bg(if is_bookmarked {
                                pal.spike_badge_bg
                            } else {
                                pal.bg_elevated
                            })
                            .text_color(if is_bookmarked {
                                pal.spike_badge_fg
                            } else {
                                pal.text_sec
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, _window, cx| {
                                cx.stop_propagation();
                                let target = Arc::clone(&item_for_bookmark);
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.toggle_bookmark(&target, cx);
                                });
                            })
                            .child(
                                Icon::new(if is_bookmarked {
                                    IconName::BookmarkCheck
                                } else {
                                    IconName::Bookmark
                                })
                                .size(icon_sz),
                            ),
                    ),
            )
            .when(table_layout.show_rank_and_subline, |el| {
                el.child(
                    div()
                        .w(table_layout.rank_w)
                        .flex_shrink_0()
                        .font_family(mono_font.clone())
                        .text_size(fs_sub)
                        .text_color(pal.text_muted)
                        .child(format!("{rank_one_based}")),
                )
            })
            .child(
                div()
                    .w(table_layout.thumb_w)
                    .h(table_layout.thumb_h)
                    .flex_shrink_0()
                    .overflow_hidden()
                    .rounded(r_thumb)
                    .child(thumb_el),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(px(1.0))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(fs_title)
                            .font_semibold()
                            .text_color(pal.text)
                            .child(item.title.clone()),
                    )
                    .when(table_layout.show_rank_and_subline, |el| {
                        let mut sub_line = item.channel_title.clone();
                        if !item.duration_fmt.is_empty() {
                            sub_line.push_str(" · ");
                            sub_line.push_str(&item.duration_fmt);
                        }
                        if let Some((status, _)) = study_badge {
                            sub_line.push_str(" · ");
                            sub_line.push_str(status.label(locale));
                        }
                        el.child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(fs_sub)
                                .text_color(pal.text_muted)
                                .child(sub_line),
                        )
                    }),
            )
            .child(
                div()
                    .w(table_layout.vph_w)
                    .flex_shrink_0()
                    .text_right()
                    .font_family(mono_font.clone())
                    .text_size(fs_num)
                    .font_bold()
                    .text_color(vph_col)
                    .truncate()
                    .child(vph_text),
            )
            .child(
                div()
                    .w(table_layout.vel_mult_w)
                    .flex_shrink_0()
                    .text_right()
                    .font_family(mono_font.clone())
                    .text_size(fs_num)
                    .font_bold()
                    .text_color(vel_mult_col)
                    .truncate()
                    .child(vel_mult_text),
            )
            .child(
                div()
                    .w(table_layout.ch_mult_w)
                    .flex_shrink_0()
                    .text_right()
                    .font_family(mono_font.clone())
                    .text_size(fs_num)
                    .font_bold()
                    .text_color(ch_mult_col)
                    .truncate()
                    .child(ch_mult_text),
            )
            .child(
                div()
                    .w(table_layout.views_w)
                    .flex_shrink_0()
                    .text_right()
                    .font_family(mono_font.clone())
                    .text_size(fs_num)
                    .text_color(pal.text)
                    .truncate()
                    .child(views_text),
            )
            .child(
                div()
                    .w(table_layout.subs_w)
                    .flex_shrink_0()
                    .text_right()
                    .font_family(mono_font.clone())
                    .text_size(fs_num)
                    .text_color(pal.text_sec)
                    .truncate()
                    .child(subs_text),
            )
            .child(
                div()
                    .w(table_layout.age_w)
                    .flex_shrink_0()
                    .text_right()
                    .font_family(mono_font)
                    .text_size(fs_num)
                    .text_color(if is_fresh_hot {
                        pal.cyan
                    } else {
                        pal.text_muted
                    })
                    .truncate()
                    .child(age_text),
            )
            .into_any_element()
    }

    fn render_empty_state(pal: &OutspikePalette, cx: &mut Context<Self>) -> impl IntoElement {
        let (
            locale,
            has_api_key,
            total_cached,
            active_nav,
            active_pack_info,
            active_pack_cached,
            scanning,
            progress_label,
            saved_status_filter,
            saved_total,
            watchlist_total,
            watchlist_window_days,
            watchlist_has_group_filter,
            watchlist_duration_mode,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let (pack_info, pack_cached) = match &store.active_nav {
                NavTarget::NichePack(pid) => (
                    store.packs.iter().find(|p| p.id == pid.as_ref()).cloned(),
                    store.pack_hit_count(pid.as_ref()),
                ),
                _ => (None, store.total_cached_count()),
            };
            (
                store.locale,
                store.has_api_key,
                store.total_cached_count(),
                store.active_nav.clone(),
                pack_info,
                pack_cached,
                store.scanning,
                store.scan_progress_label.clone(),
                store.saved_status_filter,
                store.saved_bookmarks_count(),
                store.watchlist_count(),
                store.watchlist_window_days,
                store.watchlist_group_filter.is_some(),
                store.watchlist_duration_mode,
            )
        };

        let scoped_cached_count = if matches!(active_nav, NavTarget::NichePack(_)) {
            active_pack_cached
        } else {
            total_cached
        };

        let (icon, headline, subtitle) = if scanning {
            (
                IconName::Radar,
                locale
                    .pick(
                        "Scouting YouTube Outliers...",
                        "正在穿透检索 YouTube 黑马爆款...",
                    )
                    .to_owned(),
                if progress_label.is_empty() {
                    locale.strings().status_scanning.to_owned()
                } else {
                    progress_label.to_string()
                },
            )
        } else if matches!(active_nav, NavTarget::SavedBookmarks)
            && saved_status_filter.is_some()
            && saved_total > 0
        {
            (
                IconName::BookmarkCheck,
                locale
                    .pick(
                        "No Saved Videos in This Workflow Status",
                        "当前选题推进状态下暂无收藏视频",
                    )
                    .to_owned(),
                locale
                    .pick(
                        "Switch back to All Saved or update any video's study status in the right Teardown Inspector.",
                        "可切回「全部」查看全部收藏，或在右侧拆解工作台切换任意视频的复盘推进状态。",
                    )
                    .to_owned(),
            )
        } else if matches!(active_nav, NavTarget::SavedBookmarks) {
            (
                IconName::Bookmark,
                locale
                    .pick("No Saved Bookmarks Yet", "暂无已收藏的样板视频")
                    .to_owned(),
                locale
                    .pick(
                        "Click the bookmark icon on any outlier card to build your forensic swipe file.",
                        "点击任意爆款卡片左下角书签按钮，即可沉淀你的高点击选题样板库。",
                    )
                    .to_owned(),
            )
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) && watchlist_total > 0 {
            (
                IconName::RefreshCw,
                locale
                    .pick(
                        "No Uploads in This Recency Window Yet",
                        "该时间窗口下暂无关注作者新片缓存",
                    )
                    .to_owned(),
                locale
                    .pick(
                        "Click Refresh Watchlist to pull fresh uploads from tracked creators, or click any creator chip above to open their Creator Lab.",
                        "点击上方「刷新关注作者」主动拉取最新长片周报，或直接点击任一关注作者进入其 Creator Lab 专属频道页。",
                    )
                    .to_owned(),
            )
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) {
            (
                IconName::Eye,
                locale
                    .pick("No Tracked Channels Yet", "暂无追踪中的黑马频道")
                    .to_owned(),
                locale
                    .pick(
                        "Select an outlier card and click +Watch in the right inspector, or paste any @handle in Cmd+K to study and watch creators.",
                        "选中任意异常爆款点击 +关注号，或在顶部 Cmd+K 直接粘贴 @handle 进入作者实验室后一键关注。",
                    )
                    .to_owned(),
            )
        } else if !has_api_key && scoped_cached_count == 0 {
            let vault_name = os_credential_vault_name(locale);
            (
                IconName::KeyRound,
                locale
                    .pick(
                        "Configure YouTube Data API v3 Key to Start Scouting",
                        "配置免费 YouTube Data API v3 密钥即可开始挖掘",
                    )
                    .to_owned(),
                match locale {
                    Locale::En => format!(
                        "Paste your free BYOK API Key in Settings ({PRIMARY_MOD}+,) (encrypted in {vault_name}), verify proxy, and click Scout Active Pack."
                    ),
                    Locale::ZhCn => format!(
                        "按 {PRIMARY_MOD}+, 打开系统设置填入免费申请的 YouTube API 密钥（加密存入{vault_name}），点击下方按钮按需扫描当前赛道。"
                    ),
                },
            )
        } else if let Some(ref pack) = active_pack_info
            && scoped_cached_count == 0
        {
            let pack_title = pack.display_name(locale);
            let seed_cnt = pack.enabled_query_count();
            let total_seed_cnt = pack.queries.len();
            let subs_cap = format_compact_views(pack.default_max_subs);
            (
                parse_pack_icon(&pack.icon),
                match locale {
                    Locale::En => format!("\"{pack_title}\" Has Not Been Scanned Yet"),
                    Locale::ZhCn => format!("「{pack_title}」尚未扫描"),
                },
                match locale {
                    Locale::En => format!(
                        "Selecting an empty Niche Pack never spends API quota automatically. Ready with {seed_cnt}/{total_seed_cnt} active seed hooks (default <= {subs_cap} subs) — click Scout below when you want to scan."
                    ),
                    Locale::ZhCn => format!(
                        "切换至空赛道包不会自动消耗 API 配额。当前赛道启用 {seed_cnt}/{total_seed_cnt} 条高意图种子句式（默认订阅上限 <= {subs_cap}），点击下方按钮即可按需发起扫描。"
                    ),
                },
            )
        } else if scoped_cached_count == 0 {
            (
                IconName::Radar,
                locale
                    .pick(
                        "Ready to Hunt Low-Sub Outliers",
                        "就绪：一键启动低粉异常爆款扫描",
                    )
                    .to_owned(),
                match locale {
                    Locale::En => format!(
                        "Pick any Niche Pack in the left sidebar and click Scout Active Pack, or press {PRIMARY_MOD}+K to scout an ad-hoc topic."
                    ),
                    Locale::ZhCn => format!(
                        "在左侧选择任一精选赛道包并点击「一键扫描当前赛道」，或按 {PRIMARY_MOD}+K 输入任意灵感关键词突击扫描。"
                    ),
                },
            )
        } else {
            (
                IconName::SlidersHorizontal,
                locale
                    .pick(
                        "No Outliers Match Current Filters",
                        "当前筛选阈值下暂无命中结果",
                    )
                    .to_owned(),
                locale.strings().empty_no_outliers.to_owned(),
            )
        };

        let show_saved_all_cta = !scanning
            && matches!(active_nav, NavTarget::SavedBookmarks)
            && saved_status_filter.is_some()
            && saved_total > 0;
        let show_wl_all_cta = !scanning
            && matches!(active_nav, NavTarget::ChannelWatchlist)
            && watchlist_total > 0
            && (watchlist_window_days.is_some()
                || watchlist_has_group_filter
                || watchlist_duration_mode != WatchlistDurationMode::All);
        let show_wl_refresh_cta =
            !scanning && matches!(active_nav, NavTarget::ChannelWatchlist) && watchlist_total > 0;
        let show_wl_import_cta =
            !scanning && matches!(active_nav, NavTarget::ChannelWatchlist) && watchlist_total == 0;
        let show_settings_cta = !scanning && !has_api_key && scoped_cached_count == 0;
        let show_scout_cta = !scanning
            && has_api_key
            && !matches!(
                active_nav,
                NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist
            );
        let show_reset_cta = !scanning
            && scoped_cached_count > 0
            && !matches!(
                active_nav,
                NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist
            );

        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let cta_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let fs_headline = scaled_f32(14.5, cx);
        let fs_sub = scaled_f32(12.2, cx);

        v_flex()
            .flex_1()
            .size_full()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                v_flex()
                    .max_w(px(460.0))
                    .items_center()
                    .gap_3()
                    .p_6()
                    .rounded(r_card)
                    .bg(pal.bg_panel)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        div()
                            .size(px(42.0))
                            .rounded(r_ctrl)
                            .bg(pal.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size(px(20.0)).text_color(pal.text)),
                    )
                    .child(
                        div()
                            .text_size(fs_headline)
                            .font_bold()
                            .text_color(pal.text)
                            .child(headline),
                    )
                    .child(
                        div()
                            .text_size(fs_sub)
                            .text_color(pal.text_sec)
                            .text_center()
                            .child(subtitle),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .mt_1()
                            .when(show_saved_all_cta, |el| {
                                el.child(
                                    Button::new("empty-saved-show-all")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::BookmarkCheck)
                                        .label(locale.pick("Show All Saved", "查看全部收藏"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.set_saved_status_filter(None, cx);
                                            });
                                        }),
                                )
                            })
                            .when(show_wl_import_cta, |el| {
                                el.child(
                                    Button::new("empty-wl-import")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::FolderOpen)
                                        .label(locale.pick(
                                            "Batch Import Channels (TXT / JSON)",
                                            "批量导入频道清单（TXT / JSON）",
                                        ))
                                        .on_click(|_, window, cx| {
                                            if !window.has_active_dialog(cx) {
                                                open_watchlist_import_dialog(
                                                    String::new(),
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }),
                                )
                            })
                            .when(show_wl_refresh_cta, |el| {
                                el.child(
                                    Button::new("empty-wl-rss-fast")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::Zap)
                                        .label(locale.pick("RSS Fast Scan", "RSS 今日快扫"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.fast_scan_watchlist_rss_now(cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("empty-wl-refresh")
                                        .outline()
                                        .h(cta_h)
                                        .icon(IconName::RefreshCw)
                                        .label(locale.pick("Deep Refresh", "深度强刷"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.refresh_watchlist_now(true, cx);
                                            });
                                        }),
                                )
                            })
                            .when(show_wl_all_cta, |el| {
                                el.child(
                                    Button::new("empty-wl-show-all")
                                        .outline()
                                        .h(cta_h)
                                        .label(locale.pick("Show All Tracked", "查看全部缓存"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.set_watchlist_window(None, cx);
                                                store.set_watchlist_group_filter(None, cx);
                                                store.set_watchlist_duration_mode(
                                                    WatchlistDurationMode::All,
                                                    cx,
                                                );
                                            });
                                        }),
                                )
                            })
                            .when(show_settings_cta, |el| {
                                el.child(
                                    Button::new("empty-open-settings")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::Settings)
                                        .label(format!(
                                            "{} ({PRIMARY_MOD}+,)",
                                            locale.pick("Open Settings", "打开设置")
                                        ))
                                        .on_click(|_, window, cx| {
                                            if !window.has_active_dialog(cx) {
                                                open_settings_dialog(window, cx);
                                            }
                                        }),
                                )
                            })
                            .when(show_scout_cta, |el| {
                                el.child(
                                    Button::new("empty-scout-active")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::Radar)
                                        .label(locale.pick("Scout Active Pack", "一键扫描当前赛道"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.scout_active_pack(false, cx);
                                            });
                                        }),
                                )
                            })
                            .when(show_reset_cta, |el| {
                                el.child(
                                    Button::new("empty-reset-filters")
                                        .outline()
                                        .h(cta_h)
                                        .icon(IconName::RotateCw)
                                        .label(locale.pick("Reset Filters", "重置筛选条件"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.reset_all_filters(window, cx);
                                        })),
                                )
                            }),
                    ),
            )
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
            discovery_context,
            include_long,
            active_sort_by,
            outliers,
            selected_id,
            active_nav,
            watched_channels,
            watched_id_set,
            watched_handle_set,
            watchlist_health_map,
            watchlist_group_filter,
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
            sidebar_w,
            inspector_w,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let sb_w = if store.settings.window.left_sidebar_collapsed {
                px(0.0)
            } else {
                SIDEBAR_DEFAULT_WIDTH
            };
            let insp_w = if store.settings.window.right_inspector_open {
                INSPECTOR_DEFAULT_WIDTH
            } else {
                px(0.0)
            };
            let direct_watched = match &store.active_direct_banner {
                Some(DirectInspectBanner::Channel { channel_id, .. }) => {
                    store.is_channel_watched(channel_id.as_ref())
                }
                _ => false,
            };
            let badges: HashMap<String, (StudyWorkflowStatus, bool)> = store
                .study_notes
                .iter()
                .map(|(vid, note)| {
                    (
                        vid.clone(),
                        (note.workflow_status, !note.takeaway_note.trim().is_empty()),
                    )
                })
                .collect();
            let cmp_videos = store.compare_selected_videos();
            let cmp_set: HashSet<String> = store.compare_selected_ids.iter().cloned().collect();
            let (wl_named_groups, wl_ungrouped_cnt) = store.watchlist_groups_summary();
            let mut wl_id_set: HashSet<String> = HashSet::new();
            let mut wl_handle_set: HashSet<String> = HashSet::new();
            for ch in &store.watched_channels {
                if !ch.is_handle_stub() && !ch.channel_id.trim().is_empty() {
                    wl_id_set.insert(ch.channel_id.clone());
                }
                if ch.channel_handle.trim().starts_with('@') {
                    wl_handle_set.insert(ch.channel_handle.trim().to_ascii_lowercase());
                } else if ch.is_handle_stub() {
                    wl_handle_set.insert(ch.channel_id.trim().to_ascii_lowercase());
                }
            }
            let wl_health_map = if matches!(store.active_nav, NavTarget::ChannelWatchlist)
                && !store.watched_channels.is_empty()
            {
                store.watchlist_channel_health_map()
            } else {
                HashMap::new()
            };
            (
                store.locale,
                store.radar_mode,
                store.radar_view_mode,
                store.scanning,
                store.active_discovery_context(),
                store.filters.include_long,
                store.filters.sort_by,
                store.visible_outliers.clone(), // O(1) imbl::Vector snapshot clone
                store
                    .selected_video
                    .as_ref()
                    .map(|v| SharedString::from(v.video_id.clone())),
                store.active_nav.clone(),
                store.watched_channels.clone(),
                Arc::new(wl_id_set),
                Arc::new(wl_handle_set),
                wl_health_map,
                store.watchlist_group_filter.clone(),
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
                store.saved_status_counts(),
                Arc::new(badges),
                cmp_videos,
                Arc::new(cmp_set),
                sb_w,
                insp_w,
            )
        };
        let emphasize_vph = match active_nav {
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

        let show_watchlist_banner =
            matches!(active_nav, NavTarget::ChannelWatchlist) && !watched_channels.is_empty();
        let show_saved_banner =
            matches!(active_nav, NavTarget::SavedBookmarks) && saved_status_counts.0 > 0;
        let is_dark = cx.global::<GlobalStore>().read(cx).theme_mode.is_dark();

        let shadowbox_drafts = self.build_shadowbox_drafts(locale, cx);
        let compact_180px = self.shadowbox_open && self.shadowbox_180px_mode;
        let real_outliers_vec: Vec<Arc<VideoOutlier>> = outliers.iter().cloned().collect();
        let grid_slots: Arc<Vec<GridSlot>> = Arc::new(mix_shadowbox_slots(
            &real_outliers_vec,
            &shadowbox_drafts,
            self.shadowbox_shuffle_seed,
        ));
        let real_count = real_outliers_vec.len();

        let fallback_w = (window.viewport_size().width - sidebar_w - inspector_w).max(px(320.0));
        let scale_factor = ui_scale_factor(cx);
        let (cols, card_layout) = self.sync_row_geometry(
            grid_slots.len(),
            fallback_w,
            scale_factor,
            card_radius(cx),
            compact_180px,
        );
        let (effective_viewport_w, table_layout) =
            self.sync_table_geometry(real_count, fallback_w, scale_factor);
        let row_height = card_layout.row_height;
        let is_table_view = radar_view_mode == RadarViewMode::CompactTable && !self.shadowbox_open;

        // Live zero-height layout width sensor: detects window resizes, splitter drags, and panel toggles
        // immediately during prepaint so 2/3/4/5-column breakpoints and 16:9 card heights never lag behind.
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

        v_flex()
            .id("center-radar-pane")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .bg(pal.bg_app)
            .child(width_sensor)
            .child(self.render_filter_bar(
                (radar_mode, radar_view_mode),
                include_long,
                locale,
                has_filter_overrides,
                &pal,
                cx,
            ))
            .when_some(discovery_context.as_ref(), |el, ctx_info| {
                el.child(Self::render_mode_context_bar(
                    ctx_info,
                    scanning,
                    effective_viewport_w,
                    locale,
                    &pal,
                    cx,
                ))
            })
            .when(self.shadowbox_open, |el| {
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
            .when_some(active_direct_banner, |el, banner| {
                let s = locale.strings();
                match banner {
                    DirectInspectBanner::Video { title, .. } => el.child(
                        h_flex()
                            .id("direct-video-banner")
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_4()
                            .py(px(6.0))
                            .bg(pal.accent_soft)
                            .border_b_1()
                            .border_color(pal.border)
                            .text_size(scaled_f32(11.5, cx))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .flex_1()
                                    .child(Icon::new(IconName::Play).size(px(13.0)))
                                    .child(div().min_w_0().truncate().child(format!(
                                        "{}: \"{}\" ({})",
                                        locale.pick("Direct Video Inspect", "链接直达拆解"),
                                        title,
                                        locale.pick(
                                            "15-upload baseline ready · Discovery caps bypassed",
                                            "已核算近15期基线 · 豁免赛道筛选上限"
                                        )
                                    ))),
                            )
                            .child(
                                Button::new("clear-direct-inspect")
                                    .ghost()
                                    .xsmall()
                                    .label(locale.pick("Back to All Cached", "返回全部缓存"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.select_discover_nav(NavTarget::AllOutliers, cx);
                                        });
                                    }),
                            ),
                    ),
                    DirectInspectBanner::Channel {
                        channel_id,
                        channel_title,
                        channel_handle,
                        channel_url,
                        subs,
                        median_views,
                        upload_count,
                    } => {
                        let watch_entry = WatchedChannel {
                            channel_id: channel_id.to_string(),
                            channel_title: channel_title.to_string(),
                            channel_handle: channel_handle.to_string(),
                            subs,
                            median_views,
                            group_name: String::new(),
                            added_at_unix: chrono::Utc::now().timestamp(),
                        };
                        let open_url = channel_url.to_string();
                        el.child(
                            h_flex()
                                .id("direct-channel-banner")
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_4()
                                .py(px(6.0))
                                .bg(pal.accent_soft)
                                .border_b_1()
                                .border_color(pal.border)
                                .text_size(scaled_f32(11.5, cx))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .min_w_0()
                                        .flex_1()
                                        .child(Icon::new(IconName::Radar).size(px(13.0)))
                                        .child(div().min_w_0().truncate().child(format!(
                                            "{}: {} ({}) · {} {} · {} {} · {} {}",
                                            locale.pick("Channel Scout", "频道直达扫描"),
                                            channel_title,
                                            channel_handle,
                                            format_compact_views(subs),
                                            s.metric_subs,
                                            s.metric_channel_median,
                                            format_compact_views(median_views),
                                            upload_count,
                                            locale.pick("uploads", "期长片")
                                        ))),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1p5()
                                        .flex_shrink_0()
                                        .child({
                                            let lab_cid = channel_id.to_string();
                                            Button::new("btn-direct-open-creator-lab")
                                                .primary()
                                                .xsmall()
                                                .icon(IconName::ChartColumn)
                                                .label(locale.pick("Creator Lab", "作者实验室"))
                                                .on_click(move |_, _, cx| {
                                                    let cid = lab_cid.clone();
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store.open_creator_lab_for_channel_id(
                                                            &cid, false, cx,
                                                        );
                                                    });
                                                })
                                        })
                                        .child(
                                            Button::new("open-direct-channel-yt")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::ExternalLink)
                                                .on_click(move |_, _, cx| {
                                                    cx.open_url(&open_url);
                                                }),
                                        )
                                        .child(
                                            Button::new("toggle-watch-direct-channel")
                                                .outline()
                                                .xsmall()
                                                .icon(if direct_channel_watched {
                                                    IconName::UserCheck
                                                } else {
                                                    IconName::UserPlus
                                                })
                                                .label(if direct_channel_watched {
                                                    s.action_watching_channel
                                                } else {
                                                    s.action_watch_channel
                                                })
                                                .on_click(move |_, _, cx| {
                                                    let entry = watch_entry.clone();
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store.toggle_watch_channel_entry(entry, cx);
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new("clear-direct-inspect")
                                                .ghost()
                                                .xsmall()
                                                .label(
                                                    locale
                                                        .pick("Back to All Cached", "返回全部缓存"),
                                                )
                                                .on_click(|_, _, cx| {
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store.select_discover_nav(
                                                            NavTarget::AllOutliers,
                                                            cx,
                                                        );
                                                    });
                                                }),
                                        ),
                                ),
                        )
                    }
                }
            })
            .when_some(active_custom_query, |el, kw| {
                el.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py(px(6.0))
                        .bg(pal.accent_soft)
                        .border_b_1()
                        .border_color(pal.border)
                        .text_size(scaled_f32(11.5, cx))
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Globe).size(px(13.0)))
                                .child(format!(
                                    "{}: \"{}\" ({})",
                                    locale.pick("Universal Keyword Blitz", "全领域突击检索"),
                                    kw,
                                    locale.pick(
                                        "Domain anchor unlocked · Organic & Shorts guards active",
                                        "已解锁全品类 · 投流假爆款与短视频守卫开启"
                                    )
                                )),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .flex_shrink_0()
                                .child(
                                    Button::new("btn-save-blitz-as-pack")
                                        .primary()
                                        .xsmall()
                                        .icon(IconName::Plus)
                                        .label(locale.pick("+ Save as Pack", "+ 存为赛道包"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                let _ = store
                                                    .promote_custom_query_to_niche_pack(None, cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("clear-custom-blitz")
                                        .ghost()
                                        .xsmall()
                                        .label(locale.pick("Back to All Cached", "返回全部缓存"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.select_discover_nav(
                                                    NavTarget::AllOutliers,
                                                    cx,
                                                );
                                            });
                                        }),
                                ),
                        ),
                )
            })
            .when(show_watchlist_banner, |el| {
                let props = WatchlistBannerProps {
                    watched_all: &watched_channels,
                    health_by_channel: &watchlist_health_map,
                    group_filter: watchlist_group_filter.as_deref(),
                    named_groups: &watchlist_named_groups,
                    ungrouped_count: watchlist_ungrouped_count,
                    window_days: watchlist_window_days,
                    sort_by: watchlist_sort,
                    duration_mode: watchlist_duration_mode,
                    refreshing: watchlist_refreshing,
                    rss_refreshing: watchlist_rss_refreshing,
                };
                el.child(Self::render_watchlist_banner(&props, locale, &pal, cx))
            })
            .when(show_saved_banner, |el| {
                el.child(Self::render_saved_workflow_banner(
                    saved_status_filter,
                    saved_status_counts,
                    locale,
                    &pal,
                    cx,
                ))
            })
            .child(
                if (is_table_view && real_count == 0) || (!is_table_view && grid_slots.is_empty()) {
                    Self::render_empty_state(&pal, cx).into_any_element()
                } else if is_table_view {
                    let table_thumb_cache = self.thumb_cache.clone();
                    let rows_for_table = Arc::new(real_outliers_vec);
                    let mono_font = Theme::global(cx).mono_font_family.clone();
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .size_full()
                        .child(Self::render_compact_table_header(
                            table_layout,
                            active_sort_by,
                            locale,
                            &pal,
                            cx,
                        ))
                        .child(
                            div()
                                .image_cache(self.thumb_cache.clone())
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .size_full()
                                .child(
                                    v_virtual_list(
                                        cx.entity(),
                                        "outlier-radar-table",
                                        self.table_row_sizes.clone(),
                                        move |_view, visible_rows, _window, cx| {
                                            let row_pal = OutspikePalette::current(cx);
                                            visible_rows
                                                .filter_map(|row_ix| {
                                                    let item = rows_for_table.get(row_ix)?;
                                                    let is_sel = selected_id.as_deref()
                                                        == Some(item.video_id.as_str());
                                                    let is_cmp = compare_selected_set
                                                        .contains(&item.video_id);
                                                    let badge =
                                                        study_badges.get(&item.video_id).copied();
                                                    Some(Self::render_compact_table_row(
                                                        row_ix + 1,
                                                        item,
                                                        is_sel,
                                                        is_cmp,
                                                        badge,
                                                        table_layout,
                                                        &table_thumb_cache,
                                                        locale,
                                                        mono_font.clone(),
                                                        &row_pal,
                                                        cx,
                                                    ))
                                                })
                                                .collect()
                                        },
                                    )
                                    .track_scroll(&self.scroll_handle)
                                    .px(table_layout.outer_pad_x)
                                    .py(px(6.0))
                                    .gap(TABLE_ROW_GAP),
                                )
                                .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical),
                        )
                        .into_any_element()
                } else {
                    let grid_thumb_cache = self.thumb_cache.clone();
                    let slots_for_list = Arc::clone(&grid_slots);
                    div()
                        .image_cache(self.thumb_cache.clone())
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .size_full()
                        .child(
                            v_virtual_list(
                                cx.entity(),
                                "outlier-radar-grid",
                                self.row_sizes.clone(),
                                move |_view, visible_rows, _window, _cx| {
                                    visible_rows
                                        .map(|row_ix| {
                                            let start = row_ix * cols;
                                            h_flex().w_full().h(row_height).gap(GRID_GAP).children(
                                                (0..cols).map(|col_ix| {
                                                    match slots_for_list.get(start + col_ix) {
                                                        Some(GridSlot::Real(item)) => {
                                                            let is_sel = selected_id.as_deref()
                                                                == Some(item.video_id.as_str());
                                                            let is_cmp = compare_selected_set
                                                                .contains(&item.video_id);
                                                            let is_ch_watched = watched_id_set
                                                                .contains(&item.channel_id)
                                                                || (item
                                                                    .channel_handle
                                                                    .trim()
                                                                    .starts_with('@')
                                                                    && watched_handle_set
                                                                        .contains(
                                                                            &item
                                                                                .channel_handle
                                                                                .trim()
                                                                                .to_ascii_lowercase(
                                                                                ),
                                                                        ));
                                                            let badge = study_badges
                                                                .get(&item.video_id)
                                                                .copied();
                                                            let card = OutlierCard::new(
                                                                Arc::clone(item),
                                                                is_sel,
                                                                locale,
                                                            )
                                                            .with_compare_selected(is_cmp)
                                                            .with_channel_watched(is_ch_watched)
                                                            .with_emphasize_vph(emphasize_vph)
                                                            .with_layout(card_layout)
                                                            .with_image_cache(
                                                                grid_thumb_cache.clone(),
                                                            )
                                                            .with_study_badge(badge);
                                                            if compact_180px {
                                                                div()
                                                                    .w(px(
                                                                        SHADOWBOX_180PX_CARD_WIDTH,
                                                                    ))
                                                                    .h_full()
                                                                    .flex_shrink_0()
                                                                    .child(card)
                                                                    .into_any_element()
                                                            } else {
                                                                card.into_any_element()
                                                            }
                                                        }
                                                        Some(GridSlot::Draft(draft)) => {
                                                            let card = ShadowBoxDraftCard::new(
                                                                draft.clone(),
                                                                locale,
                                                            )
                                                            .with_layout(card_layout)
                                                            .with_image_cache(
                                                                grid_thumb_cache.clone(),
                                                            );
                                                            if compact_180px {
                                                                div()
                                                                    .w(px(
                                                                        SHADOWBOX_180PX_CARD_WIDTH,
                                                                    ))
                                                                    .h_full()
                                                                    .flex_shrink_0()
                                                                    .child(card)
                                                                    .into_any_element()
                                                            } else {
                                                                card.into_any_element()
                                                            }
                                                        }
                                                        None => {
                                                            if compact_180px {
                                                                div()
                                                                    .w(px(
                                                                        SHADOWBOX_180PX_CARD_WIDTH,
                                                                    ))
                                                                    .flex_shrink_0()
                                                                    .into_any_element()
                                                            } else {
                                                                // Empty flex_1 slot keeps last partial row aligned to columns
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .into_any_element()
                                                            }
                                                        }
                                                    }
                                                }),
                                            )
                                        })
                                        .collect()
                                },
                            )
                            .track_scroll(&self.scroll_handle)
                            .px(px(16.0))
                            .py(px(14.0))
                            .gap(GRID_GAP),
                        )
                        .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical)
                        .into_any_element()
                },
            )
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
