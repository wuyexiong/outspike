use super::PackEditorFormView;
use crate::theme::{OutspikePalette, control_radius, pill_radius, scaled_f32};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Textarea,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    i18n::tr,
    models::{RadarMode, ScanQuotaEstimate},
};

struct SeedTrackStyle {
    col_id: &'static str,
    box_id: &'static str,
    textarea_a11y_id: &'static str,
    toggles_id: &'static str,
    quota_id: &'static str,
    enable_all_id: &'static str,
    seed_row_prefix: &'static str,
    accent_col: Hsla,
    accent_soft_col: Hsla,
    accent_fg_col: Hsla,
    mode: RadarMode,
}

impl PackEditorFormView {
    pub(super) fn render_dual_seed_columns(
        &self,
        queries: (&[String], &[String]),
        estimates: (&ScanQuotaEstimate, &ScanQuotaEstimate),
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (outlier_queries, fresh_queries) = queries;
        let (outlier_est, fresh_est) = estimates;
        let outlier_style = SeedTrackStyle {
            col_id: "pack-editor-outlier-col",
            box_id: "pack-editor-queries-box",
            textarea_a11y_id: "pack-editor-queries",
            toggles_id: "pack-editor-seed-toggles",
            quota_id: "pack-editor-quota-preview",
            enable_all_id: "btn-pack-seeds-enable-all",
            seed_row_prefix: "pack-seed-toggle-",
            accent_col: pal.accent,
            accent_soft_col: pal.accent_soft,
            accent_fg_col: pal.accent_fg,
            mode: RadarMode::Outlier,
        };
        let fresh_style = SeedTrackStyle {
            col_id: "pack-editor-fresh-col",
            box_id: "pack-editor-fresh-queries-box",
            textarea_a11y_id: "pack-editor-fresh-queries",
            toggles_id: "pack-editor-fresh-seed-toggles",
            quota_id: "pack-editor-fresh-quota-preview",
            enable_all_id: "btn-pack-fresh-seeds-enable-all",
            seed_row_prefix: "pack-fresh-seed-toggle-",
            accent_col: pal.hot,
            accent_soft_col: pal.mega_bg.opacity(0.16),
            accent_fg_col: gpui_kit::rgb(0x00ff_ffff).into(),
            mode: RadarMode::FreshBreakout,
        };

        h_flex()
            .id("pack-editor-dual-seed-grid")
            .test_support()
            .w_full()
            .items_start()
            .gap_3()
            .child(self.render_single_seed_column(
                &outlier_style,
                tr::dialogs::pack_outlier_col_title(self.locale),
                tr::dialogs::pack_outlier_col_desc(self.locale),
                outlier_queries,
                outlier_est,
                pal,
                mono_font,
                cx,
            ))
            .child(self.render_single_seed_column(
                &fresh_style,
                tr::dialogs::pack_fresh_col_title(self.locale),
                tr::dialogs::pack_fresh_col_desc(self.locale),
                fresh_queries,
                fresh_est,
                pal,
                mono_font,
                cx,
            ))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Shared single-column renderer parameterizes Outlier vs Fresh seed tracks with zero duplicated UI layout code."
    )]
    fn render_single_seed_column(
        &self,
        style: &SeedTrackStyle,
        title: &'static str,
        desc: &'static str,
        queries: &[String],
        estimate: &ScanQuotaEstimate,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let is_fresh_track = style.mode == RadarMode::FreshBreakout;
        let textarea_entity = if is_fresh_track {
            &self.fresh_queries_input
        } else {
            &self.queries_input
        };
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let fs_title = scaled_f32(11.8, cx);
        let fs_desc = scaled_f32(10.8, cx);
        let fs_query = scaled_f32(11.6, cx);
        let fs_hdr = scaled_f32(11.0, cx);
        let fs_seed = scaled_f32(10.9, cx);
        let fs_badge = scaled_f32(10.0, cx);

        let paused_cnt = estimate
            .total_seed_count
            .saturating_sub(estimate.enabled_seed_count);
        let quota_color = if estimate.exceeds_remaining_quota {
            pal.hot
        } else if estimate.cache_hit {
            pal.cyan
        } else {
            style.accent_col
        };

        let header_icon = if is_fresh_track {
            IconName::Flame
        } else {
            IconName::Crosshair
        };
        let row_prefix = style.seed_row_prefix;
        let accent_col = style.accent_col;
        let accent_soft_col = style.accent_soft_col;
        let accent_fg_col = style.accent_fg_col;

        v_flex()
            .id(style.col_id)
            .test_support()
            .flex_1()
            .min_w_0()
            .gap_2()
            .p_2p5()
            .rounded(r_ctrl)
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .border_t_2()
            .border_color(style.accent_col)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(2.0))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Icon::new(header_icon)
                                    .size(px(12.5))
                                    .text_color(style.accent_col),
                            )
                            .child(
                                div()
                                    .text_size(fs_title)
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(title),
                            ),
                    )
                    .child(
                        div()
                            .text_size(fs_desc)
                            .text_color(pal.text_sec)
                            .child(desc),
                    ),
            )
            .child(
                div().id(style.box_id).w_full().child(
                    Textarea::new(textarea_entity)
                        .accessibility_id(style.textarea_a11y_id)
                        .h(px(92.0))
                        .bg(pal.bg_app)
                        .font_family(mono_font.clone())
                        .text_size(fs_query),
                ),
            )
            .child(
                v_flex()
                    .id(style.toggles_id)
                    .test_support()
                    .w_full()
                    .gap_1p5()
                    .p_2()
                    .rounded(r_ctrl)
                    .bg(pal.bg_panel)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .id(style.quota_id)
                            .test_support()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(IconName::Zap)
                                            .size(px(11.5))
                                            .text_color(quota_color),
                                    )
                                    .child(
                                        div()
                                            .text_size(fs_hdr)
                                            .font_semibold()
                                            .text_color(pal.text)
                                            .child(tr::dialogs::pack_active_seeds_count(
                                                locale,
                                                estimate.enabled_seed_count,
                                                estimate.total_seed_count,
                                            )),
                                    )
                                    .when(estimate.top45_guardrail_active, |el| {
                                        el.child(
                                            div()
                                                .px(px(5.0))
                                                .py(px(0.5))
                                                .rounded(r_pill)
                                                .bg(pal.accent_soft)
                                                .text_size(fs_badge)
                                                .font_semibold()
                                                .text_color(pal.cyan)
                                                .child(tr::dialogs::pack_top45_guardrail_pill(
                                                    locale,
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .when(paused_cnt > 0, |el| {
                                        el.child(
                                            Button::new(style.enable_all_id)
                                                .ghost()
                                                .xsmall()
                                                .label(tr::dialogs::pack_enable_all_seeds(locale))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if is_fresh_track {
                                                        this.enable_all_fresh_queries(cx);
                                                    } else {
                                                        this.enable_all_queries(cx);
                                                    }
                                                })),
                                        )
                                    })
                                    .child(
                                        div()
                                            .px(px(6.5))
                                            .py(px(1.5))
                                            .rounded(r_pill)
                                            .bg(pal.bg_app)
                                            .border_1()
                                            .border_color(quota_color)
                                            .font_family(mono_font.clone())
                                            .text_size(fs_badge)
                                            .font_bold()
                                            .text_color(quota_color)
                                            .child(estimate.format_compact_cost(locale)),
                                    ),
                            ),
                    )
                    .when(!queries.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .id(if is_fresh_track {
                                    "pack-editor-fresh-seed-list"
                                } else {
                                    "pack-editor-seed-list"
                                })
                                .w_full()
                                .max_h(px(138.0))
                                .overflow_y_scroll()
                                .gap(px(3.0))
                                .children(queries.iter().enumerate().map(|(idx, query)| {
                                    let is_disabled = if is_fresh_track {
                                        self.is_fresh_query_disabled(query)
                                    } else {
                                        self.is_query_disabled(query)
                                    };
                                    let query_for_click = query.clone();
                                    let row_id =
                                        ElementId::Name(format!("{row_prefix}{idx}").into());

                                    h_flex()
                                        .id(row_id)
                                        .test_support()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_1p5()
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(r_pill)
                                        .cursor_pointer()
                                        .bg(if is_disabled {
                                            pal.bg_app
                                        } else {
                                            accent_soft_col
                                        })
                                        .border_1()
                                        .border_color(if is_disabled {
                                            pal.border
                                        } else {
                                            accent_col
                                        })
                                        .hover(|s| s.border_color(accent_col))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if is_fresh_track {
                                                this.toggle_fresh_query_enabled(
                                                    &query_for_click,
                                                    cx,
                                                );
                                            } else {
                                                this.toggle_query_enabled(&query_for_click, cx);
                                            }
                                        }))
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap_1p5()
                                                .child(
                                                    Icon::new(if is_disabled {
                                                        IconName::EyeOff
                                                    } else {
                                                        IconName::Check
                                                    })
                                                    .size(px(11.0))
                                                    .text_color(if is_disabled {
                                                        pal.text_muted
                                                    } else {
                                                        accent_col
                                                    }),
                                                )
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .truncate()
                                                        .font_family(mono_font.clone())
                                                        .text_size(fs_seed)
                                                        .text_color(if is_disabled {
                                                            pal.text_muted
                                                        } else {
                                                            pal.text
                                                        })
                                                        .child(query.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(5.0))
                                                .py(px(0.5))
                                                .rounded(r_pill)
                                                .bg(if is_disabled {
                                                    pal.bg_elevated
                                                } else {
                                                    accent_col
                                                })
                                                .text_size(fs_badge)
                                                .font_bold()
                                                .text_color(if is_disabled {
                                                    pal.text_muted
                                                } else {
                                                    accent_fg_col
                                                })
                                                .child(if is_disabled {
                                                    tr::dialogs::pack_seed_paused(locale)
                                                } else {
                                                    tr::dialogs::pack_seed_on(locale)
                                                }),
                                        )
                                })),
                        )
                    }),
            )
    }
}
