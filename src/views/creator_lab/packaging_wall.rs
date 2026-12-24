use super::{CreatorLabView, PackagingWallSort};
use crate::components::MetricPill;
use crate::states::GlobalStore;
use crate::theme::{OutspikePalette, card_radius, control_radius, pill_radius, scaled_f32};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, ElementId, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, TestSupportExt as _, div, img, px, relative, rgb, rgba,
};
use outspike_core::{
    creator_lab::{BreakoutInflection, ChannelDnaProfile, MIN_MATURED_AGE_DAYS, SeriesCluster},
    i18n::{
        Locale,
        tr::{creator_lab, radar},
    },
    models::VideoOutlier,
    scoring::format_compact_views,
};

impl CreatorLabView {
    pub(super) fn render_inflection_card(
        inf: &BreakoutInflection,
        video_match: Option<&VideoOutlier>,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let clickable = video_match.is_some();
        let click_video = video_match.cloned();
        h_flex()
            .id("creator-lab-inflection-card")
            .test_support()
            .w_full()
            .items_center()
            .justify_between()
            .gap_3()
            .p_3()
            .rounded(card_radius(cx))
            .bg(pal.accent_soft)
            .border_1()
            .border_color(pal.accent)
            .when(clickable, |el| {
                el.cursor_pointer().on_click(move |_, _, cx| {
                    if let Some(v) = click_video.clone() {
                        Self::select_video_for_inspector(v, None, cx);
                    }
                })
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .px(px(6.5))
                                    .py(px(1.5))
                                    .rounded(pill_radius(4.0, cx))
                                    .bg(pal.streak_bg)
                                    .text_size(scaled_f32(10.0, cx))
                                    .font_bold()
                                    .text_color(pal.streak_fg)
                                    .child(creator_lab::inflection_badge(locale)),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(10.8, cx))
                                    .text_color(pal.text_sec)
                                    .child(inf.published_at.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(scaled_f32(13.0, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .truncate()
                            .child(inf.title.clone()),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(scaled_f32(11.0, cx))
                            .text_color(pal.text_sec)
                            .child(creator_lab::inflection_stats(
                                locale,
                                format_compact_views(inf.prior_median_views),
                                format_compact_views(inf.views),
                                format!("{:.1}", inf.spike_vs_prior),
                                format_compact_views(inf.post_median_views),
                                format!("{:.2}", inf.baseline_lift_ratio),
                            )),
                    ),
            )
            .when(clickable, |el| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .px(px(9.0))
                        .py(px(5.0))
                        .rounded(control_radius(cx))
                        .bg(pal.bg_panel)
                        .border_1()
                        .border_color(pal.border)
                        .text_size(scaled_f32(11.0, cx))
                        .font_semibold()
                        .text_color(pal.text)
                        .child(creator_lab::btn_inspect_arrow(locale)),
                )
            })
    }

    pub(super) fn render_series_clusters(
        clusters: &[SeriesCluster],
        uploads: &[VideoOutlier],
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);

        v_flex()
            .id("creator-lab-series-card")
            .w_full()
            .gap_2()
            .p_3()
            .rounded(r_card)
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(scaled_f32(12.5, cx))
                    .font_bold()
                    .text_color(pal.text)
                    .child(
                        Icon::new(IconName::Layers)
                            .size(px(14.0))
                            .text_color(pal.cyan),
                    )
                    .child(format!(
                        "{} ({})",
                        creator_lab::series_title(locale),
                        clusters.len()
                    )),
            )
            .child(if clusters.is_empty() {
                div()
                    .text_size(scaled_f32(11.8, cx))
                    .text_color(pal.text_muted)
                    .child(creator_lab::series_empty(locale))
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .children(clusters.iter().enumerate().map(|(ix, cl)| {
                        let first_sample_video = cl
                            .sample_video_ids
                            .first()
                            .and_then(|vid| uploads.iter().find(|u| u.video_id == *vid))
                            .cloned();
                        v_flex()
                            .id(ElementId::Name(format!("series-cluster-{ix}").into()))
                            .flex_1()
                            .min_w(px(230.0))
                            .gap_1p5()
                            .p_2p5()
                            .rounded(r_ctrl)
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .when_some(first_sample_video, |el, sample| {
                                el.cursor_pointer()
                                    .hover(|s| s.border_color(pal.accent))
                                    .on_click(move |_, _, cx| {
                                        Self::select_video_for_inspector(sample.clone(), None, cx);
                                    })
                            })
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(scaled_f32(11.8, cx))
                                            .font_bold()
                                            .text_color(pal.text)
                                            .truncate()
                                            .child(cl.pattern_label.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(pill_radius(4.0, cx))
                                            .bg(pal.accent_soft)
                                            .font_family(mono_font.clone())
                                            .text_size(scaled_f32(10.5, cx))
                                            .font_bold()
                                            .text_color(pal.accent)
                                            .child(format!("{:.1}x", cl.avg_multiplier)),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(10.5, cx))
                                    .text_color(pal.text_muted)
                                    .child(creator_lab::series_cluster_meta(
                                        locale,
                                        cl.video_count,
                                        format_compact_views(cl.median_views),
                                    )),
                            )
                            .children(cl.sample_titles.iter().take(2).map(|title| {
                                div()
                                    .text_size(scaled_f32(11.0, cx))
                                    .text_color(pal.text_sec)
                                    .truncate()
                                    .child(format!("- {title}"))
                            }))
                    }))
                    .into_any_element()
            })
    }

    pub(super) fn render_packaging_wall(
        &self,
        profile: &ChannelDnaProfile,
        selected_id: Option<&str>,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hidden_ids_snapshot = cx.global::<GlobalStore>().read(cx).hidden_video_ids.clone();
        let mut visible_uploads: Vec<VideoOutlier> =
            Vec::with_capacity(profile.recent_uploads.len());
        let mut hidden_uploads: Vec<VideoOutlier> = Vec::new();
        for upload in &profile.recent_uploads {
            if hidden_ids_snapshot.contains(&upload.video_id) {
                hidden_uploads.push(upload.clone());
            } else {
                visible_uploads.push(upload.clone());
            }
        }
        let hidden_in_channel_ids: Vec<String> =
            hidden_uploads.iter().map(|u| u.video_id.clone()).collect();
        let hidden_in_channel_count = hidden_in_channel_ids.len();
        let viewing_hidden = self.wall_show_hidden && hidden_in_channel_count > 0;

        let mut sorted: Vec<VideoOutlier> = if viewing_hidden {
            hidden_uploads
        } else {
            visible_uploads
        };
        match self.wall_sort {
            PackagingWallSort::Multiplier => sorted.sort_by(|a, b| {
                b.outlier_multiplier
                    .total_cmp(&a.outlier_multiplier)
                    .then_with(|| b.views.cmp(&a.views))
            }),
            PackagingWallSort::Newest => sorted.sort_by(|a, b| {
                a.age_days
                    .total_cmp(&b.age_days)
                    .then_with(|| b.views.cmp(&a.views))
            }),
            PackagingWallSort::Views => sorted.sort_by_key(|a| std::cmp::Reverse(a.views)),
        }

        let total_available = sorted.len();
        let display_cap = if self.wall_show_all {
            total_available
        } else {
            total_available.min(20)
        };
        sorted.truncate(display_cap);
        let wall_context_ids: std::sync::Arc<Vec<String>> =
            std::sync::Arc::new(sorted.iter().map(|v| v.video_id.clone()).collect());

        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let cols = 4usize;
        let row_count = sorted.len().div_ceil(cols);
        let wall_cache = self.thumb_cache.clone();
        let restore_ids_header = hidden_in_channel_ids.clone();
        let restore_ids_empty = hidden_in_channel_ids;

        v_flex()
            .id("creator-lab-packaging-wall")
            .test_support()
            .w_full()
            .gap_2p5()
            .p_3()
            .rounded(r_card)
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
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
                            .gap_1p5()
                            .text_size(scaled_f32(12.5, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::Sparkles)
                                    .size(px(14.0))
                                    .text_color(pal.accent),
                            )
                            .child(creator_lab::wall_title(
                                locale,
                                display_cap,
                                total_available,
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new("wall-sort-mult")
                                    .xsmall()
                                    .when(
                                        self.wall_sort == PackagingWallSort::Multiplier,
                                        Button::primary,
                                    )
                                    .when(
                                        self.wall_sort != PackagingWallSort::Multiplier,
                                        Button::outline,
                                    )
                                    .label(creator_lab::wall_sort_mult(locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.wall_sort = PackagingWallSort::Multiplier;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("wall-sort-newest")
                                    .xsmall()
                                    .when(
                                        self.wall_sort == PackagingWallSort::Newest,
                                        Button::primary,
                                    )
                                    .when(
                                        self.wall_sort != PackagingWallSort::Newest,
                                        Button::outline,
                                    )
                                    .label(creator_lab::wall_sort_newest(locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.wall_sort = PackagingWallSort::Newest;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("wall-sort-views")
                                    .xsmall()
                                    .when(
                                        self.wall_sort == PackagingWallSort::Views,
                                        Button::primary,
                                    )
                                    .when(
                                        self.wall_sort != PackagingWallSort::Views,
                                        Button::outline,
                                    )
                                    .label(creator_lab::wall_sort_views(locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.wall_sort = PackagingWallSort::Views;
                                        cx.notify();
                                    })),
                            )
                            .when(hidden_in_channel_count > 0, |el| {
                                let restore_ids = restore_ids_header.clone();
                                el.child(
                                    Button::new("btn-wall-toggle-hidden")
                                        .xsmall()
                                        .when(viewing_hidden, Button::primary)
                                        .when(!viewing_hidden, Button::outline)
                                        .icon(if viewing_hidden {
                                            IconName::Eye
                                        } else {
                                            IconName::EyeOff
                                        })
                                        .label(creator_lab::wall_hidden_toggle(
                                            locale,
                                            hidden_in_channel_count,
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.wall_show_hidden = !this.wall_show_hidden;
                                            cx.notify();
                                        })),
                                )
                                .when(viewing_hidden, |el| {
                                    el.child(
                                        Button::new("btn-wall-restore-hidden")
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::RotateCw)
                                            .label(creator_lab::wall_restore_all(
                                                locale,
                                                hidden_in_channel_count,
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.wall_show_hidden = false;
                                                let ids = restore_ids.clone();
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.restore_hidden_videos_batch(&ids, cx);
                                                });
                                                cx.notify();
                                            })),
                                    )
                                })
                            })
                            .when(total_available > 20, |el| {
                                let show_all = self.wall_show_all;
                                el.child(
                                    Button::new("wall-toggle-show-all")
                                        .ghost()
                                        .xsmall()
                                        .label(if show_all {
                                            creator_lab::wall_collapse_top20(locale).to_owned()
                                        } else {
                                            creator_lab::wall_show_all(locale, total_available)
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.wall_show_all = !this.wall_show_all;
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            )
            .child(if sorted.is_empty() && hidden_in_channel_count > 0 {
                let restore_ids = restore_ids_empty;
                v_flex()
                    .w_full()
                    .py_6()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(scaled_f32(12.0, cx))
                            .text_color(pal.text_sec)
                            .child(creator_lab::wall_all_hidden_empty(
                                locale,
                                hidden_in_channel_count,
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("wall-empty-show-hidden")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Eye)
                                    .label(creator_lab::wall_hidden_toggle(
                                        locale,
                                        hidden_in_channel_count,
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.wall_show_hidden = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("wall-empty-restore-all")
                                    .primary()
                                    .xsmall()
                                    .icon(IconName::RotateCw)
                                    .label(creator_lab::wall_restore_all(
                                        locale,
                                        hidden_in_channel_count,
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.wall_show_hidden = false;
                                        let ids = restore_ids.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.restore_hidden_videos_batch(&ids, cx);
                                        });
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element()
            } else if sorted.is_empty() {
                div()
                    .py_6()
                    .text_center()
                    .text_size(scaled_f32(12.0, cx))
                    .text_color(pal.text_muted)
                    .child(creator_lab::wall_empty(locale))
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .gap_2p5()
                    .children((0..row_count).map(|row_ix| {
                        let start = row_ix * cols;
                        let row_ctx_ids = std::sync::Arc::clone(&wall_context_ids);
                        h_flex()
                            .w_full()
                            .gap_2p5()
                            .children((0..cols).map(|col_ix| {
                                let Some(video) = sorted.get(start + col_ix) else {
                                    return div().flex_1().min_w_0().into_any_element();
                                };
                                let is_sel = selected_id == Some(video.video_id.as_str());
                                let is_cold_start = video.age_days < MIN_MATURED_AGE_DAYS;
                                let is_inflection = profile.inflection_video_id.as_deref()
                                    == Some(video.video_id.as_str());
                                let click_video = video.clone();
                                let click_ctx_ids = std::sync::Arc::clone(&row_ctx_ids);
                                let tile_id =
                                    ElementId::Name(format!("wall-tile-{}", video.video_id).into());
                                let hide_btn_id =
                                    ElementId::Name(format!("wall-hide-{}", video.video_id).into());
                                let vid_for_hide = video.video_id.clone();
                                let title_for_hide = video.title.clone();
                                let hide_tip: SharedString = if viewing_hidden {
                                    radar::tooltip_unhide_video(locale).into()
                                } else {
                                    radar::tooltip_hide_video(locale).into()
                                };
                                let top_r: Pixels = if r_ctrl.as_f32() <= 0.01 {
                                    px(0.0)
                                } else {
                                    (r_ctrl - px(1.0)).max(px(1.0))
                                };
                                let placeholder_bg = pal.bg_elevated;
                                let placeholder_ink = pal.text_muted;
                                let cache_for_img = wall_cache.clone();

                                let cover = match video.local_thumb_path.clone() {
                                    Some(local_path) => img(local_path)
                                        .image_cache(&cache_for_img)
                                        .w_full()
                                        .h(px(108.0))
                                        .rounded_t(top_r)
                                        .object_fit(ObjectFit::Cover)
                                        .with_fallback(move || {
                                            v_flex()
                                                .w_full()
                                                .h(px(108.0))
                                                .rounded_t(top_r)
                                                .bg(placeholder_bg)
                                                .items_center()
                                                .justify_center()
                                                .text_color(placeholder_ink)
                                                .child(Icon::new(IconName::Video).size(px(18.0)))
                                                .into_any_element()
                                        })
                                        .into_any_element(),
                                    None => v_flex()
                                        .w_full()
                                        .h(px(108.0))
                                        .rounded_t(top_r)
                                        .bg(placeholder_bg)
                                        .items_center()
                                        .justify_center()
                                        .text_color(placeholder_ink)
                                        .child(Icon::new(IconName::Video).size(px(18.0)))
                                        .into_any_element(),
                                };

                                v_flex()
                                    .id(tile_id)
                                    .test_support()
                                    .flex_1()
                                    .min_w_0()
                                    .rounded(r_ctrl)
                                    .overflow_hidden()
                                    .bg(pal.bg_card)
                                    .border_1()
                                    .border_color(if is_sel { pal.accent } else { pal.border })
                                    .cursor_pointer()
                                    .hover(|s| s.border_color(pal.accent))
                                    .on_click(move |_, _, cx| {
                                        Self::select_video_for_inspector(
                                            click_video.clone(),
                                            Some((*click_ctx_ids).clone()),
                                            cx,
                                        );
                                    })
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(px(108.0))
                                            .overflow_hidden()
                                            .bg(pal.bg_elevated)
                                            .child(cover)
                                            .child(
                                                h_flex()
                                                    .absolute()
                                                    .top(px(5.0))
                                                    .left(px(5.0))
                                                    .right(px(5.0))
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_1()
                                                    .child(
                                                        MetricPill::outlier_primary(
                                                            video.outlier_multiplier,
                                                            false,
                                                            locale,
                                                        )
                                                        .scale(0.84),
                                                    )
                                                    .when(viewing_hidden, |el| {
                                                        el.child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.5))
                                                                .rounded(pill_radius(4.0, cx))
                                                                .bg(pal.bg_elevated)
                                                                .border_1()
                                                                .border_color(pal.accent)
                                                                .text_size(px(9.0))
                                                                .font_bold()
                                                                .text_color(pal.accent)
                                                                .child(radar::badge_hidden(locale)),
                                                        )
                                                    })
                                                    .when(!viewing_hidden && is_inflection, |el| {
                                                        el.child(
                                                        div()
                                                            .px(px(5.0))
                                                            .py(px(1.5))
                                                            .rounded(pill_radius(4.0, cx))
                                                            .bg(pal.streak_bg)
                                                            .text_size(px(9.0))
                                                            .font_bold()
                                                            .text_color(pal.streak_fg)
                                                            .child(
                                                                creator_lab::wall_badge_inflection(
                                                                    locale,
                                                                ),
                                                            ),
                                                    )
                                                    })
                                                    .when(
                                                        !viewing_hidden
                                                            && !is_inflection
                                                            && is_cold_start,
                                                        |el| {
                                                            el.child(
                                                                div()
                                                                    .px(px(5.0))
                                                                    .py(px(1.5))
                                                                    .rounded(pill_radius(4.0, cx))
                                                                    .bg(pal.cyan)
                                                                    .text_size(px(9.0))
                                                                    .font_bold()
                                                                    .text_color(pal.spike_badge_fg)
                                                                    .child("<7d"),
                                                            )
                                                        },
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id(hide_btn_id)
                                                    .test_support()
                                                    .absolute()
                                                    .bottom(px(5.0))
                                                    .left(px(5.0))
                                                    .p(px(3.5))
                                                    .rounded(pill_radius(4.0, cx))
                                                    .bg(if viewing_hidden {
                                                        pal.accent
                                                    } else {
                                                        rgba(0x0a0c_10cc).into()
                                                    })
                                                    .text_color(if viewing_hidden {
                                                        pal.accent_fg
                                                    } else {
                                                        rgb(0x00ff_ffff).into()
                                                    })
                                                    .when(!viewing_hidden, |el| {
                                                        el.hover(|s| s.bg(pal.hot))
                                                    })
                                                    .tooltip(move |window, cx| {
                                                        Tooltip::new(hide_tip.clone())
                                                            .build(window, cx)
                                                    })
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation();
                                                    })
                                                    .on_click(move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        let vid = vid_for_hide.clone();
                                                        let title = title_for_hide.clone();
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.toggle_hide_video(
                                                                    &vid,
                                                                    Some(&title),
                                                                    cx,
                                                                );
                                                            },
                                                        );
                                                    })
                                                    .child(
                                                        Icon::new(if viewing_hidden {
                                                            IconName::RotateCw
                                                        } else {
                                                            IconName::EyeOff
                                                        })
                                                        .size(px(11.0)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .bottom(px(5.0))
                                                    .right(px(5.0))
                                                    .child(
                                                        MetricPill::duration(
                                                            video.duration_fmt.clone(),
                                                        )
                                                        .scale(0.82),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .p_2()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_size(scaled_f32(11.2, cx))
                                                    .font_semibold()
                                                    .line_height(relative(1.3))
                                                    .text_color(pal.text)
                                                    .line_clamp(2)
                                                    .overflow_hidden()
                                                    .text_ellipsis()
                                                    .child(video.title.clone()),
                                            )
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .justify_between()
                                                    .font_family(mono_font.clone())
                                                    .text_size(scaled_f32(10.0, cx))
                                                    .text_color(pal.text_muted)
                                                    .child(format_compact_views(video.views))
                                                    .child(video.published_at.clone()),
                                            ),
                                    )
                                    .into_any_element()
                            }))
                    }))
                    .into_any_element()
            })
    }
}
