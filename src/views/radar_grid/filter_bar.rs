use super::RadarGridView;
use crate::actions::{ExportCsv, ExportJson};
use crate::states::{DiscoveryModeContext, GlobalStore, PoolSourceKind};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, control_radius, fixed_select_box, pill_radius,
    scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, StyledExt as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    select::Select,
    tooltip::Tooltip,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    export::ExportFormat,
    i18n::{
        Locale,
        tr::{common, radar},
    },
    models::{ContentStyle, FilterSpec, RadarMode, RadarViewMode, SortBy, UNLIMITED_MAX_SUBS},
};

pub type FilterOption<V> = crate::theme::LocalizedOption<V>;

pub(super) fn build_max_subs_options() -> Vec<FilterOption<u64>> {
    vec![
        FilterOption::fixed("<= 5K", 5_000),
        FilterOption::fixed("<= 15K", 15_000),
        FilterOption::fixed("<= 30K", 30_000),
        FilterOption::fixed("<= 50K", 50_000),
        FilterOption::fixed("<= 100K", 100_000),
        FilterOption::localized(radar::filter_unlimited, UNLIMITED_MAX_SUBS),
    ]
}

/// Uses tenths (`0` -> Unlimited, `15` -> `1.5x`, `35` -> `3.5x`, `100` -> `10.0x`, `500` -> `50.0x`) for exact `Eq` value matching.
pub(super) fn build_min_mult_options() -> Vec<FilterOption<u32>> {
    vec![
        FilterOption::localized(radar::filter_unlimited, 0),
        FilterOption::fixed(">= 1.5x", 15),
        FilterOption::fixed(">= 3.5x", 35),
        FilterOption::fixed(">= 10x", 100),
        FilterOption::fixed(">= 50x", 500),
    ]
}

pub(super) fn min_mult_tenths_from_f64(mult: f64) -> u32 {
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

pub(super) fn build_lang_options() -> Vec<FilterOption<SharedString>> {
    vec![
        FilterOption::fixed("EN", SharedString::new_static("en")),
        FilterOption::fixed("ZH", SharedString::new_static("zh")),
        FilterOption::fixed("JA", SharedString::new_static("ja")),
        FilterOption::fixed("ES", SharedString::new_static("es")),
        FilterOption::fixed("KO", SharedString::new_static("ko")),
        FilterOption::localized(radar::filter_lang_any, SharedString::new_static("any")),
    ]
}

pub(super) fn build_window_options() -> Vec<FilterOption<u32>> {
    vec![
        FilterOption::localized(radar::win_24h, 1),
        FilterOption::localized(radar::win_5d, 5),
        FilterOption::localized(radar::win_7d, 7),
        FilterOption::localized(radar::win_14d, 14),
        FilterOption::localized(radar::win_30d, 30),
        FilterOption::localized(radar::win_90d, 90),
        FilterOption::localized(radar::win_180d, 180),
        FilterOption::localized(radar::win_365d, 365),
    ]
}

pub(super) fn build_per_channel_options() -> Vec<FilterOption<usize>> {
    vec![
        FilterOption::localized(radar::per_channel_max_1, 1),
        FilterOption::localized(radar::per_channel_max_2, 2),
        FilterOption::localized(radar::filter_all, 0),
    ]
}

pub(super) fn build_style_options() -> Vec<FilterOption<Option<ContentStyle>>> {
    vec![
        FilterOption::localized(radar::filter_all, None),
        FilterOption::localized(common::style_teardown, Some(ContentStyle::Teardown)),
        FilterOption::localized(common::style_vlog, Some(ContentStyle::Vlog)),
    ]
}

pub(super) fn build_sort_options() -> Vec<FilterOption<SortBy>> {
    vec![
        FilterOption::localized(common::sort_teardown_priority, SortBy::TeardownPriority),
        FilterOption::localized(common::sort_outlier_multiplier, SortBy::OutlierMultiplier),
        FilterOption::localized(common::sort_velocity_multiplier, SortBy::VelocityMultiplier),
        FilterOption::localized(common::sort_views_per_hour, SortBy::ViewsPerHour),
        FilterOption::localized(common::sort_views_to_subs, SortBy::ViewsToSubs),
        FilterOption::localized(common::sort_total_views, SortBy::TotalViews),
        FilterOption::localized(common::sort_views_per_day, SortBy::ViewsPerDay),
        FilterOption::localized(common::sort_newest, SortBy::Newest),
        FilterOption::localized(common::sort_lowest_subs, SortBy::LowestSubs),
    ]
}

impl RadarGridView {
    pub(super) fn has_non_default_filters(mode: RadarMode, filters: &FilterSpec) -> bool {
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
                    .child(common::radar_mode_outlier(locale)),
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
                    .child(common::radar_mode_fresh_breakout(locale)),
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
        let grid_tip: SharedString = radar::view_grid_tooltip(locale).into();
        let table_tip: SharedString = radar::view_table_tooltip(locale).into();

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

    pub(super) fn render_filter_bar(
        &self,
        modes: (RadarMode, RadarViewMode),
        include_long: bool,
        locale: Locale,
        has_filter_overrides: bool,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (radar_mode, radar_view_mode) = modes;
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let sw = |w: f32| scaled_px(px(w), cx);
        let (subs_w, mult_w, lang_w, win_w, cap_w, style_w, sort_w) = if locale.is_cjk() {
            (
                sw(112.0),
                sw(112.0),
                sw(100.0),
                sw(108.0),
                sw(112.0),
                sw(138.0),
                sw(158.0),
            )
        } else {
            (
                sw(108.0),
                sw(108.0),
                sw(90.0),
                sw(102.0),
                sw(106.0),
                sw(132.0),
                sw(152.0),
            )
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
                    .title_prefix(format!("{}: ", radar::filter_max_subs(locale))),
            ))
            .child(fixed_select_box(
                mult_w,
                ctrl_h,
                Select::new(&self.min_mult_select)
                    .id("filter-select-min-mult")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(144.0))
                    .title_prefix(format!("{}: ", radar::filter_min_multiplier(locale))),
            ))
            .child(fixed_select_box(
                lang_w,
                ctrl_h,
                Select::new(&self.lang_select)
                    .id("filter-select-lang")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(132.0))
                    .title_prefix(format!("{}: ", radar::filter_language(locale))),
            ))
            .child(fixed_select_box(
                win_w,
                ctrl_h,
                Select::new(&self.window_select)
                    .id("filter-select-window")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(136.0))
                    .title_prefix(format!("{}: ", radar::filter_time_window(locale))),
            ))
            .child(fixed_select_box(
                cap_w,
                ctrl_h,
                Select::new(&self.per_channel_select)
                    .id("filter-select-per-channel")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(152.0))
                    .title_prefix(format!("{}: ", radar::filter_per_channel_cap(locale))),
            ))
            .child(fixed_select_box(
                style_w,
                ctrl_h,
                Select::new(&self.style_select)
                    .id("filter-select-style")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(176.0))
                    .title_prefix(format!("{}: ", radar::filter_style(locale))),
            ))
            .child(
                Button::new("btn-filter-include-long")
                    .h(ctrl_h)
                    .px(px(8.0))
                    .when(include_long, Button::primary)
                    .when(!include_long, Button::outline)
                    .icon(IconName::Clock)
                    .label(radar::filter_include_long(locale))
                    .tooltip(radar::filter_include_long_tooltip(locale))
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
                                .label(common::action_reset(locale))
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
                            .title_prefix(format!("{}: ", radar::filter_sort_by(locale))),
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
                            .label(radar::btn_test_my_draft(locale))
                            .tooltip(radar::btn_test_my_draft_tooltip(locale))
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
                            .label(common::action_export(locale))
                            .dropdown_menu_with_anchor(
                                gpui_kit::Anchor::TopRight,
                                move |menu, _window, _cx| {
                                    menu.item(
                                        PopupMenuItem::new(radar::export_json_menu(locale))
                                            .icon(IconName::Code)
                                            .action(Box::new(ExportJson))
                                            .on_click(|_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.export_visible_outliers(
                                                        ExportFormat::Json,
                                                        cx,
                                                    );
                                                });
                                            }),
                                    )
                                    .item(
                                        PopupMenuItem::new(radar::export_csv_menu(locale))
                                            .icon(IconName::FileText)
                                            .action(Box::new(ExportCsv))
                                            .on_click(|_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.export_visible_outliers(
                                                        ExportFormat::Csv,
                                                        cx,
                                                    );
                                                });
                                            }),
                                    )
                                },
                            ),
                    ),
            )
    }

    pub(super) fn render_mode_context_bar(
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
}
