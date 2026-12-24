use super::RadarGridView;
use crate::actions::{ExportCsv, ExportJson};
use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, control_radius, fixed_select_box, pill_radius,
    scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    select::{Select, SelectEvent, SelectState},
    tooltip::Tooltip,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    Window, point, px,
};
use outspike_core::{
    export::ExportFormat,
    i18n::{
        Locale,
        tr::{common, radar},
    },
    models::{
        ContentStyle, FilterSpec, RadarMode, RadarViewMode, SortBy, StudyWorkflowStatus,
        UNLIMITED_MAX_SUBS,
    },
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

/// Long-horizon discovery windows tailored for `OutlierScout` (`30d / 90d / 180d / 365d`, default `180d`).
pub(super) fn build_window_options() -> Vec<FilterOption<u32>> {
    vec![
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

    pub(super) fn render_view_mode_switcher(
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

    pub(super) fn render_export_dropdown_button(
        locale: Locale,
        ctrl_h: Pixels,
    ) -> impl IntoElement {
        Button::new("btn-export-outliers")
            .outline()
            .h(ctrl_h)
            .px(px(8.5))
            .icon(IconName::Download)
            .label(common::action_export(locale))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _window, _cx| {
                menu.item(
                    PopupMenuItem::new(radar::export_json_menu(locale))
                        .icon(IconName::Code)
                        .action(Box::new(ExportJson))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.export_visible_outliers(ExportFormat::Json, cx);
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new(radar::export_csv_menu(locale))
                        .icon(IconName::FileText)
                        .action(Box::new(ExportCsv))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.export_visible_outliers(ExportFormat::Csv, cx);
                            });
                        }),
                )
            })
    }

    /// Scenario 1 (`NavTarget::OutlierScout`): Low-subscriber outlier filter toolbar.
    #[expect(
        clippy::too_many_arguments,
        reason = "Filter bar takes immutable mode, view, hidden-count, and theme props without re-reading GlobalStore."
    )]
    pub(super) fn render_outlier_filter_bar(
        &self,
        radar_view_mode: RadarViewMode,
        include_long: bool,
        hidden_state: (usize, bool),
        locale: Locale,
        has_filter_overrides: bool,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (hidden_in_view, show_hidden) = hidden_state;
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let sw = |w: f32| scaled_px(px(w), cx);
        let (subs_w, mult_w, lang_w, win_w, cap_w, style_w, sort_w) = if locale.is_cjk() {
            (
                sw(114.0),
                sw(114.0),
                sw(102.0),
                sw(110.0),
                sw(114.0),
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
            .test_support()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .px_4()
            .py(px(7.5))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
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
                    .when(hidden_in_view > 0 || show_hidden, |el| {
                        el.child(Self::render_hidden_toggle_button(
                            hidden_in_view,
                            show_hidden,
                            locale,
                            ctrl_h,
                        ))
                    })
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
                    .child(Self::render_export_dropdown_button(locale, ctrl_h)),
            )
    }

    /// Scenario 2 (`NavTarget::FreshBreakouts`): Short-window (`24h / 5d / 7d / 14d`) velocity toolbar
    /// without `180d/365d` or `min_multiplier` clutter.
    #[expect(
        clippy::too_many_arguments,
        reason = "Fresh filter bar takes immutable window, view, hidden-count, and theme props."
    )]
    pub(super) fn render_fresh_filter_bar(
        &self,
        window_and_long: (u32, bool),
        radar_view_mode: RadarViewMode,
        hidden_state: (usize, bool),
        locale: Locale,
        has_filter_overrides: bool,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (max_age_days, include_long) = window_and_long;
        let (hidden_in_view, show_hidden) = hidden_state;
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_inner = pill_radius(4.0, cx);
        let fs_pill = scaled_f32(11.3, cx);
        let sw = |w: f32| scaled_px(px(w), cx);
        let (subs_w, lang_w, sort_w) = if locale.is_cjk() {
            (sw(116.0), sw(102.0), sw(160.0))
        } else {
            (sw(110.0), sw(92.0), sw(154.0))
        };

        let short_windows: [(u32, &'static str, &'static str); 4] = [
            (1, "fresh-win-1d", radar::fresh_win_1d(locale)),
            (5, "fresh-win-5d", radar::fresh_win_5d(locale)),
            (7, "fresh-win-7d", radar::fresh_win_7d(locale)),
            (14, "fresh-win-14d", radar::fresh_win_14d(locale)),
        ];

        h_flex()
            .id("radar-filter-bar")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .px_4()
            .py(px(7.5))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .id("fresh-window-pills")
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
                    .children(short_windows.into_iter().map(|(days, pill_id, label)| {
                        let is_active = max_age_days == days;
                        h_flex()
                            .id(pill_id)
                            .test_support()
                            .h_full()
                            .items_center()
                            .px(px(8.0))
                            .rounded(r_inner)
                            .cursor_pointer()
                            .text_size(fs_pill)
                            .when(is_active, |el| {
                                el.bg(pal.mega_bg)
                                    .text_color(gpui_kit::rgb(0x00ff_ffff))
                                    .font_bold()
                            })
                            .when(!is_active, |el| {
                                el.text_color(pal.text_sec)
                                    .hover(|st| st.text_color(pal.text))
                            })
                            .on_click(cx.listener(move |_this, _, _, cx| {
                                Self::mutate_filter_spec(cx, |spec| spec.max_age_days = days);
                            }))
                            .child(label)
                    })),
            )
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
                lang_w,
                ctrl_h,
                Select::new(&self.lang_select)
                    .id("filter-select-lang")
                    .w_full()
                    .h(ctrl_h)
                    .menu_width(sw(132.0))
                    .title_prefix(format!("{}: ", radar::filter_language(locale))),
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
                    .when(hidden_in_view > 0 || show_hidden, |el| {
                        el.child(Self::render_hidden_toggle_button(
                            hidden_in_view,
                            show_hidden,
                            locale,
                            ctrl_h,
                        ))
                    })
                    .child(Self::render_view_mode_switcher(
                        radar_view_mode,
                        locale,
                        ctrl_h,
                        pal,
                        cx,
                    ))
                    .child(Self::render_export_dropdown_button(locale, ctrl_h)),
            )
    }

    /// Scenario 4 (`NavTarget::SavedBookmarks`): Clean single-row study pipeline toolbar without discovery caps.
    #[expect(
        clippy::too_many_arguments,
        reason = "Saved toolbar takes immutable workflow counts, hidden-count, view mode, and theme props."
    )]
    pub(super) fn render_saved_toolbar(
        &self,
        active_filter: Option<StudyWorkflowStatus>,
        counts: (usize, usize, usize, usize),
        radar_view_mode: RadarViewMode,
        hidden_state: (usize, bool),
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (total, to_study, adaptable, produced) = counts;
        let (hidden_in_view, show_hidden) = hidden_state;
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let sw = |w: f32| scaled_px(px(w), cx);
        let (style_w, sort_w) = if locale.is_cjk() {
            (sw(138.0), sw(158.0))
        } else {
            (sw(132.0), sw(152.0))
        };

        let options: [(Option<StudyWorkflowStatus>, &'static str, String); 4] = [
            (
                None,
                "saved-status-filter-all",
                format!("{} ({total})", radar::saved_filter_all(locale)),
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
            .test_support()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .py(px(7.5))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1p5()
                    .children(options.into_iter().map(|(status_opt, btn_id, label)| {
                        let is_active = active_filter == status_opt;
                        Button::new(btn_id)
                            .h(ctrl_h)
                            .px(px(9.0))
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
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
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
                    .when(hidden_in_view > 0 || show_hidden, |el| {
                        el.child(Self::render_hidden_toggle_button(
                            hidden_in_view,
                            show_hidden,
                            locale,
                            ctrl_h,
                        ))
                    })
                    .child(Self::render_view_mode_switcher(
                        radar_view_mode,
                        locale,
                        ctrl_h,
                        pal,
                        cx,
                    ))
                    .child(Self::render_export_dropdown_button(locale, ctrl_h)),
            )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Binds all 7 pre-constructed discovery filter SelectState entities in one helper before constructing RadarGridView."
    )]
    pub(super) fn attach_filter_select_subscriptions(
        max_subs_select: &Entity<SelectState<Vec<FilterOption<u64>>>>,
        min_mult_select: &Entity<SelectState<Vec<FilterOption<u32>>>>,
        lang_select: &Entity<SelectState<Vec<FilterOption<SharedString>>>>,
        window_select: &Entity<SelectState<Vec<FilterOption<u32>>>>,
        per_channel_select: &Entity<SelectState<Vec<FilterOption<usize>>>>,
        style_select: &Entity<SelectState<Vec<FilterOption<Option<ContentStyle>>>>>,
        sort_select: &Entity<SelectState<Vec<FilterOption<SortBy>>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
        subscriptions: &mut Vec<Subscription>,
    ) {
        subscriptions.push(cx.subscribe_in(
            max_subs_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<u64>>>, _, cx| {
                if let SelectEvent::Confirm(Some(max_subs)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.max_subs = *max_subs);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            min_mult_select,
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
            lang_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<SharedString>>>, _, cx| {
                if let SelectEvent::Confirm(Some(lang)) = ev {
                    GlobalStore::get(cx)
                        .update(cx, |store, cx| store.set_search_language(lang.clone(), cx));
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            window_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<u32>>>, _, cx| {
                if let SelectEvent::Confirm(Some(days)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.max_age_days = *days);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            per_channel_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<usize>>>, _, cx| {
                if let SelectEvent::Confirm(Some(cap)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.max_per_channel = *cap);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            style_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<Option<ContentStyle>>>>, _, cx| {
                if let SelectEvent::Confirm(Some(style)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.style = *style);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            sort_select,
            window,
            |_this, _, ev: &SelectEvent<Vec<FilterOption<SortBy>>>, _, cx| {
                if let SelectEvent::Confirm(Some(sort_by)) = ev {
                    Self::mutate_filter_spec(cx, |spec| spec.sort_by = *sort_by);
                }
            },
        ));
    }

    pub(super) fn sync_selects_from_filter_spec(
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

    pub(super) fn reset_all_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
}
