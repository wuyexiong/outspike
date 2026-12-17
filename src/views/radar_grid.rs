use crate::components::OutlierCard;
use crate::dialogs::open_settings_dialog;
use crate::states::{GlobalStore, NavTarget, StoreEvent};
use crate::theme::OutscoutPalette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, IndexPath, Sizable as _, StyledExt as _, VirtualListScrollHandle, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    select::{Select, SelectEvent, SelectItem, SelectState},
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render, SharedString, Size, Styled as _, Subscription, Window, div, px, size,
};
use outscout_core::{
    export::ExportFormat,
    i18n::Locale,
    models::{ContentStyle, FilterSpec, SortBy, WatchedChannel},
    scoring::format_compact_views,
};
use std::rc::Rc;
use std::sync::Arc;

const MIN_CARD_WIDTH: f32 = 274.0;
const CARD_ROW_HEIGHT: Pixels = px(286.0);
const GRID_GAP: Pixels = px(14.0);
const GRID_PAD_X: f32 = 32.0;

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

fn build_max_subs_options() -> Vec<FilterOption<u64>> {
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
    ]
}

/// Uses tenths (`35` -> `3.5x`, `100` -> `10.0x`, `500` -> `50.0x`) for exact `Eq` value matching.
fn build_min_mult_options() -> Vec<FilterOption<u32>> {
    vec![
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
    cached_shape: (usize, usize, i32),
    row_sizes: Rc<Vec<Size<Pixels>>>,
    max_subs_select: Entity<SelectState<Vec<FilterOption<u64>>>>,
    min_mult_select: Entity<SelectState<Vec<FilterOption<u32>>>>,
    lang_select: Entity<SelectState<Vec<FilterOption<SharedString>>>>,
    window_select: Entity<SelectState<Vec<FilterOption<u32>>>>,
    per_channel_select: Entity<SelectState<Vec<FilterOption<usize>>>>,
    style_select: Entity<SelectState<Vec<FilterOption<Option<ContentStyle>>>>>,
    sort_select: Entity<SelectState<Vec<FilterOption<SortBy>>>>,
    _subscriptions: Vec<Subscription>,
}

impl RadarGridView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let initial_locale = store_entity.read(cx).locale;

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
                Some(IndexPath::default().row(0)), // Default: >= 3.5x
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
                Some(IndexPath::default().row(2)), // Default: 180d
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

        let mut subscriptions = Vec::with_capacity(8);

        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| match event {
                StoreEvent::LocaleChanged(locale) => {
                    this.refresh_localized_selects(*locale, window, cx);
                    cx.notify();
                }
                StoreEvent::FiltersSynced => {
                    let (max_subs, lang) = {
                        let s = cx.global::<GlobalStore>().read(cx);
                        (s.filters.max_subs, s.search_lang.clone())
                    };
                    this.max_subs_select.update(cx, |sel, cx| {
                        sel.set_selected_value(&max_subs, window, cx);
                    });
                    this.lang_select.update(cx, |sel, cx| {
                        sel.set_selected_value(&lang, window, cx);
                    });
                    cx.notify();
                }
                StoreEvent::OutliersUpdated
                | StoreEvent::NavChanged(_)
                | StoreEvent::VideoSelected(_)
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
                        spec.min_views_to_subs = if mult <= 3.5 { 3.0 } else { mult };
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

        Self {
            scroll_handle: VirtualListScrollHandle::new(),
            cached_shape: (0, 1, 0),
            row_sizes: Rc::new(Vec::new()),
            max_subs_select,
            min_mult_select,
            lang_select,
            window_select,
            per_channel_select,
            style_select,
            sort_select,
            _subscriptions: subscriptions,
        }
    }

    fn mutate_filter_spec(cx: &mut Context<Self>, edit: impl FnOnce(&mut FilterSpec)) {
        let mut next = cx.global::<GlobalStore>().read(cx).filters.clone();
        edit(&mut next);
        GlobalStore::get(cx).update(cx, |store, cx| store.update_filters(next, cx));
    }

    fn reset_all_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = FilterSpec::default();
        self.max_subs_select.update(cx, |s, cx| {
            s.set_selected_value(&defaults.max_subs, window, cx);
        });
        self.min_mult_select
            .update(cx, |s, cx| s.set_selected_value(&35_u32, window, cx));
        self.window_select.update(cx, |s, cx| {
            s.set_selected_value(&defaults.max_age_days, window, cx);
        });
        self.per_channel_select.update(cx, |s, cx| {
            s.set_selected_value(&defaults.max_per_channel, window, cx);
        });
        self.style_select
            .update(cx, |s, cx| s.set_selected_value(&None, window, cx));
        self.sort_select.update(cx, |s, cx| {
            s.set_selected_value(&defaults.sort_by, window, cx);
        });
        GlobalStore::get(cx).update(cx, |store, cx| store.update_filters(defaults, cx));
    }

    fn refresh_localized_selects(
        &mut self,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    fn sync_row_geometry(&mut self, total_items: usize, fallback_width: Pixels) -> usize {
        let measured = self.scroll_handle.bounds().size.width;
        let viewport_w = if measured > px(64.0) {
            measured
        } else {
            fallback_width
        };
        let usable = (viewport_w.as_f32() - GRID_PAD_X).max(MIN_CARD_WIDTH);
        let cols = ((usable + GRID_GAP.as_f32()) / (MIN_CARD_WIDTH + GRID_GAP.as_f32()))
            .floor()
            .max(1.0) as usize;
        let rows = total_items.div_ceil(cols);
        let width_bucket = viewport_w.as_f32().round() as i32;

        if self.cached_shape != (rows, cols, width_bucket) {
            self.cached_shape = (rows, cols, width_bucket);
            self.row_sizes = Rc::new(vec![size(viewport_w, CARD_ROW_HEIGHT); rows]);
        }
        cols
    }

    fn render_filter_bar(&self, locale: Locale, pal: &OutscoutPalette) -> impl IntoElement {
        let s = locale.strings();

        h_flex()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_4()
            .py(px(9.0))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                Select::new(&self.max_subs_select)
                    .small()
                    .w(px(124.0))
                    .title_prefix(format!("{}: ", s.filter_max_subs)),
            )
            .child(
                Select::new(&self.min_mult_select)
                    .small()
                    .w(px(124.0))
                    .title_prefix(format!("{}: ", s.filter_min_multiplier)),
            )
            .child(
                Select::new(&self.lang_select)
                    .small()
                    .w(px(108.0))
                    .title_prefix(format!("{}: ", s.filter_language)),
            )
            .child(
                Select::new(&self.window_select)
                    .small()
                    .w(px(118.0))
                    .title_prefix(format!("{}: ", s.filter_time_window)),
            )
            .child(
                Select::new(&self.per_channel_select)
                    .small()
                    .w(px(126.0))
                    .title_prefix(format!("{}: ", s.filter_per_channel_cap)),
            )
            .child(
                Select::new(&self.style_select)
                    .small()
                    .w(px(154.0))
                    .title_prefix(format!("{}: ", s.filter_style)),
            )
            .child(
                h_flex()
                    .ml_auto()
                    .items_center()
                    .gap_2()
                    .child(
                        Select::new(&self.sort_select)
                            .small()
                            .w(px(184.0))
                            .title_prefix(format!("{}: ", s.filter_sort_by)),
                    )
                    .child(
                        Button::new("btn-export-outliers")
                            .outline()
                            .small()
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
        watched: &[WatchedChannel],
        locale: Locale,
        pal: &OutscoutPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py_3()
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(11.5))
                    .font_bold()
                    .text_color(pal.text_sec)
                    .child(Icon::new(IconName::Eye).size(px(13.0)))
                    .child(format!(
                        "{} ({})",
                        locale.pick("TRACKED DARK-HORSE CHANNELS", "已追踪的黑马小号列表"),
                        watched.len()
                    )),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .children(watched.iter().map(|ch| {
                        let cid_remove = ch.channel_id.clone();
                        let channel_url = if ch.channel_handle.starts_with('@') {
                            format!("https://www.youtube.com/{}", ch.channel_handle)
                        } else {
                            format!("https://www.youtube.com/channel/{}", ch.channel_id)
                        };
                        h_flex()
                            .items_center()
                            .gap_2()
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                v_flex()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_bold()
                                            .text_color(pal.text)
                                            .child(ch.channel_title.clone()),
                                    )
                                    .child(
                                        div().text_size(px(10.5)).text_color(pal.text_muted).child(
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
                                    "open-watch-{}",
                                    ch.channel_id
                                )))
                                .ghost()
                                .xsmall()
                                .icon(IconName::ExternalLink)
                                .on_click(move |_, _, cx| {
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
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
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

    fn render_empty_state(pal: &OutscoutPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let (locale, has_api_key, total_cached, active_nav, scanning, progress_label) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.locale,
                store.has_api_key,
                store.total_cached_count(),
                store.active_nav.clone(),
                store.scanning,
                store.scan_progress_label.clone(),
            )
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
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) {
            (
                IconName::Eye,
                locale
                    .pick("No Tracked Channels Yet", "暂无追踪中的黑马频道")
                    .to_owned(),
                locale
                    .pick(
                        "Select an outlier card and click +Watch in the right inspector to track dark-horse creators.",
                        "选中任意异常爆款卡片，在右侧概览面板点击 +关注号 即可追踪小号新片动态。",
                    )
                    .to_owned(),
            )
        } else if !has_api_key && total_cached == 0 {
            (
                IconName::KeyRound,
                locale
                    .pick(
                        "Configure YouTube Data API v3 Key to Start Scouting",
                        "配置免费 YouTube Data API v3 密钥即可开始挖掘",
                    )
                    .to_owned(),
                locale
                    .pick(
                        "Paste your free BYOK API Key in Settings (Cmd+,), verify local proxy (:7897), and click Scout Active Pack.",
                        "按 Cmd+, 打开系统设置填入免费申请的 YouTube API 密钥（加密存入系统钥匙串），点击左下角一键扫描当前赛道。",
                    )
                    .to_owned(),
            )
        } else if total_cached == 0 {
            (
                IconName::Radar,
                locale
                    .pick("Ready to Hunt Low-Sub Outliers", "就绪：一键启动低粉异常爆款扫描")
                    .to_owned(),
                locale
                    .pick(
                        "Pick any Niche Pack in the left sidebar or press Cmd+K to scout an ad-hoc topic.",
                        "点击左侧任一精选赛道包，或按 Cmd+K 输入任意灵感关键词突击扫描全网黑马长片。",
                    )
                    .to_owned(),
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

        let show_settings_cta = !scanning && !has_api_key && total_cached == 0;
        let show_scout_cta =
            !scanning && has_api_key && !matches!(active_nav, NavTarget::SavedBookmarks);
        let show_reset_cta = !scanning
            && total_cached > 0
            && !matches!(
                active_nav,
                NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist
            );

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
                    .rounded(px(12.0))
                    .bg(pal.bg_panel)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        div()
                            .size(px(42.0))
                            .rounded(px(10.0))
                            .bg(pal.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size(px(20.0)).text_color(pal.text)),
                    )
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_bold()
                            .text_color(pal.text)
                            .child(headline),
                    )
                    .child(
                        div()
                            .text_size(px(12.2))
                            .text_color(pal.text_sec)
                            .text_center()
                            .child(subtitle),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .mt_1()
                            .when(show_settings_cta, |el| {
                                el.child(
                                    Button::new("empty-open-settings")
                                        .primary()
                                        .small()
                                        .icon(IconName::Settings)
                                        .label(
                                            locale
                                                .pick("Open Settings (Cmd+,)", "打开设置 (Cmd+,)"),
                                        )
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
                                        .small()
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
                                        .small()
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
        let pal = OutscoutPalette::current(cx);
        let (locale, outliers, selected_id, active_nav, watched_channels, active_custom_query) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.locale,
                store.visible_outliers.clone(), // O(1) imbl::Vector snapshot clone
                store
                    .selected_video
                    .as_ref()
                    .map(|v| SharedString::from(v.video_id.clone())),
                store.active_nav.clone(),
                store.watched_channels.clone(),
                store.active_custom_query.clone(),
            )
        };

        let show_watchlist_banner =
            matches!(active_nav, NavTarget::ChannelWatchlist) && !watched_channels.is_empty();

        let fallback_w = (window.viewport_size().width - px(656.0)).max(px(320.0));
        let cols = self.sync_row_geometry(outliers.len(), fallback_w);

        v_flex()
            .id("center-radar-pane")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .bg(pal.bg_app)
            .child(self.render_filter_bar(locale, &pal))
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
                        .text_size(px(11.5))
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
                            Button::new("clear-custom-blitz")
                                .ghost()
                                .xsmall()
                                .label(locale.pick("Back to All Cached", "返回全部缓存"))
                                .on_click(|_, _, cx| {
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.select_discover_nav(NavTarget::AllOutliers, cx);
                                    });
                                }),
                        ),
                )
            })
            .when(show_watchlist_banner, |el| {
                el.child(Self::render_watchlist_banner(
                    &watched_channels,
                    locale,
                    &pal,
                    cx,
                ))
            })
            .child(if outliers.is_empty() {
                Self::render_empty_state(&pal, cx).into_any_element()
            } else {
                div()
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
                                        h_flex().w_full().h(CARD_ROW_HEIGHT).gap(GRID_GAP).children(
                                            (0..cols).map(|col_ix| {
                                                if let Some(item) = outliers.get(start + col_ix) {
                                                    let is_sel = selected_id.as_deref()
                                                        == Some(item.video_id.as_str());
                                                    OutlierCard::new(
                                                        Arc::clone(item),
                                                        is_sel,
                                                        locale,
                                                    )
                                                    .into_any_element()
                                                } else {
                                                    // Empty flex_1 slot keeps last partial row aligned to columns
                                                    div().flex_1().min_w_0().into_any_element()
                                                }
                                            }),
                                        )
                                    })
                                    .collect()
                            },
                        )
                        .track_scroll(&self.scroll_handle)
                        .p_4()
                        .gap(GRID_GAP),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical)
                    .into_any_element()
            })
    }
}
