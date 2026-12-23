use super::InspectorView;
use super::render_shell::InspectorRenderTheme;
use crate::components::{outlier_card::format_age_label, resolve_youtube_channel_url};
use crate::states::GlobalStore;
use crate::theme::{
    TOPBAR_CONTROL_HEIGHT, card_radius, control_radius, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Selectable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Hsla, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    TestSupportExt as _, div, img, px, relative, rgb, rgba,
};
use outspike_core::{
    i18n::tr::inspector,
    models::{StudyWorkflowStatus, VideoOutlier},
    scoring::format_compact_views,
};
use std::path::PathBuf;
use std::sync::Arc;

const HERO_THUMB_COL_WIDTH: f32 = 356.0;
const HERO_THUMB_HEIGHT: f32 = 200.0;

fn render_hero_kpi_card(
    value: String,
    label: String,
    value_color: Hsla,
    rt: &InspectorRenderTheme<'_>,
) -> impl IntoElement {
    let pal = rt.pal;
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .px(px(11.0))
        .py(px(8.5))
        .rounded(rt.r_box(8.0))
        .bg(pal.bg_app)
        .border_1()
        .border_color(pal.border)
        .child(
            div()
                .font_family(rt.mono_font.clone())
                .text_size(rt.fs(16.5))
                .font_bold()
                .text_color(value_color)
                .truncate()
                .child(value),
        )
        .child(
            div()
                .text_size(rt.fs(11.0))
                .text_color(pal.text_muted)
                .truncate()
                .child(label),
        )
}

impl InspectorView {
    // ── V1 Wide Hero Stage (2-Column Packaging Stage + Upgraded Study Notes & Clipped Echo Panel) ──

    pub(super) fn render_thumbnail_legibility_stage(
        &self,
        video: &Arc<VideoOutlier>,
        is_watched: bool,
        study_status: StudyWorkflowStatus,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let is_180 = self.feed_180px_mode;
        let local_path: Option<PathBuf> = video.local_thumb_path.clone();

        let (thumb_w, thumb_h) = if is_180 {
            (Some(px(180.0)), px(101.25))
        } else {
            (None, px(HERO_THUMB_HEIGHT))
        };
        let thumb_radius = control_radius(cx);
        let thumb_cache = self.thumb_cache.clone();
        let fallback_bg = pal.bg_elevated;
        let fallback_ink = pal.text_muted;
        let dur_label = video.duration_fmt.clone();

        let thumb_slot = div()
            .id("inspector-thumb-frame")
            .relative()
            .overflow_hidden()
            .when_some(thumb_w, gpui_kit::Styled::w)
            .when(thumb_w.is_none(), gpui_kit::Styled::w_full)
            .h(thumb_h)
            .max_h(thumb_h)
            .flex_shrink_0()
            .rounded(thumb_radius)
            .bg(fallback_bg)
            .map(|slot| match local_path {
                Some(path) => slot.child(
                    // CRITICAL BC-09: bind BoundedImageCache and apply .rounded(...) directly on gpui::img
                    img(path)
                        .image_cache(&thumb_cache)
                        .id("inspector-thumb-img")
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full()
                        .aspect_ratio(16.0 / 9.0)
                        .rounded(thumb_radius)
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(move || {
                            v_flex()
                                .size_full()
                                .rounded(thumb_radius)
                                .bg(fallback_bg)
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Video)
                                        .size(px(24.0))
                                        .text_color(fallback_ink),
                                )
                                .into_any_element()
                        })
                        .test_support(),
                ),
                None => slot.child(
                    v_flex()
                        .size_full()
                        .rounded(thumb_radius)
                        .bg(fallback_bg)
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Video)
                                .size(px(24.0))
                                .text_color(fallback_ink),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(scaled_f32(11.0, cx))
                                .text_color(fallback_ink)
                                .child(dur_label.clone()),
                        ),
                ),
            })
            .test_support();

        let yt_url = video.url.clone();
        let channel_url = resolve_youtube_channel_url(video);
        let channel_badge = if video.channel_handle.trim().is_empty() {
            format!(
                "{} · {} {}",
                video.channel_title,
                format_compact_views(video.subs),
                inspector::metric_subs(locale),
            )
        } else {
            format!(
                "{} ({}) · {} {}",
                video.channel_title,
                video.channel_handle,
                format_compact_views(video.subs),
                inspector::metric_subs(locale),
            )
        };
        let short_date = video
            .published_at
            .get(..10)
            .unwrap_or(&video.published_at)
            .trim();
        let age_lbl = format_age_label(video.effective_age_hours(), locale);
        let publish_meta = if short_date.is_empty() {
            age_lbl.to_string()
        } else {
            inspector::hero_published_date_age(locale, short_date, age_lbl)
        };

        let vph = video.effective_views_per_hour();
        let is_fresh = video.is_fresh_hot_video();
        let (like_val, like_lbl, like_col) = if video.likes == 0 {
            (
                "--".to_owned(),
                inspector::hero_kpi_likes_hidden(locale).to_owned(),
                pal.text_sec,
            )
        } else {
            let pct = if video.views > 0 {
                (video.likes as f64 / video.views as f64) * 100.0
            } else {
                0.0
            };
            if pct >= 0.15 {
                (
                    format!("{pct:.2}%"),
                    inspector::hero_kpi_organic_like_ratio(locale).to_owned(),
                    pal.cyan,
                )
            } else {
                (
                    format!("{pct:.2}%"),
                    inspector::hero_kpi_ad_risk_ratio(locale).to_owned(),
                    pal.hot,
                )
            }
        };

        let video_for_save = Arc::clone(video);
        let video_for_watch = Arc::clone(video);
        let btn_h = scaled_px(TOPBAR_CONTROL_HEIGHT, cx);

        v_flex()
            .id("detail-hero-card")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .gap_3p5()
            .p(px(18.0))
            .rounded(card_radius(cx))
            .bg(pal.bg_card)
            .border_1()
            .border_color(pal.border)
            .child(
                // Top Half: 2-Column Wide Hero Stage (356px Left Cover Stage + Flex-1 Right Meta & 4 KPIs)
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(22.0))
                    .child(
                        // Left Column: Thumbnail Legibility Audit
                        v_flex()
                            .w(px(HERO_THUMB_COL_WIDTH))
                            .flex_shrink_0()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .text_size(scaled_f32(11.5, cx))
                                            .font_semibold()
                                            .text_color(pal.text_sec)
                                            .child(
                                                Icon::new(if is_180 {
                                                    IconName::Smartphone
                                                } else {
                                                    IconName::Monitor
                                                })
                                                .size(px(13.0)),
                                            )
                                            .child(inspector::legibility_audit_title(locale)),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .rounded(pill_radius(5.0, cx))
                                            .bg(pal.bg_app)
                                            .border_1()
                                            .border_color(pal.border)
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .id("btn-thumb-full-hd")
                                                    .test_support()
                                                    .px(px(8.5))
                                                    .py(px(3.0))
                                                    .cursor_pointer()
                                                    .text_size(scaled_f32(10.8, cx))
                                                    .font_bold()
                                                    .when(!is_180, |el| {
                                                        el.bg(pal.accent).text_color(pal.accent_fg)
                                                    })
                                                    .when(is_180, |el| {
                                                        el.text_color(pal.text_sec)
                                                            .hover(|h| h.text_color(pal.text))
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.set_thumb_180px_mode(false, cx);
                                                    }))
                                                    .child(inspector::thumb_full_hd(locale)),
                                            )
                                            .child(
                                                div()
                                                    .id("btn-thumb-180px-feed")
                                                    .test_support()
                                                    .px(px(8.5))
                                                    .py(px(3.0))
                                                    .cursor_pointer()
                                                    .text_size(scaled_f32(10.8, cx))
                                                    .font_bold()
                                                    .when(is_180, |el| {
                                                        el.bg(pal.accent).text_color(pal.accent_fg)
                                                    })
                                                    .when(!is_180, |el| {
                                                        el.text_color(pal.text_sec)
                                                            .hover(|h| h.text_color(pal.text))
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.set_thumb_180px_mode(true, cx);
                                                    }))
                                                    .child(inspector::thumb_180px_feed(locale)),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(HERO_THUMB_HEIGHT))
                                    .rounded(rt.r_box(9.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(thumb_slot)
                                    .when(!dur_label.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .right(px(8.0))
                                                .bottom(px(8.0))
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(pill_radius(4.0, cx))
                                                .bg(rgba(0x0a0c_10dc))
                                                .font_family(mono_font.clone())
                                                .text_size(scaled_f32(11.0, cx))
                                                .font_bold()
                                                .text_color(rgb(0x00ff_ffff))
                                                .child(dur_label),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        // Right Column: Full Title + Channel Capsule + 4 KPI Cards + 4 Quick Actions
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .child(
                                div()
                                    .id("detail-hero-title")
                                    .test_support()
                                    .w_full()
                                    .text_size(rt.fs(20.0))
                                    .font_bold()
                                    .line_height(relative(1.32))
                                    .text_color(pal.text)
                                    .child(video.title.clone()),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .text_size(rt.fs(12.2))
                                    .text_color(pal.text_sec)
                                    .child(
                                        h_flex()
                                            .id("inspector-channel-link")
                                            .test_support()
                                            .items_center()
                                            .gap_1p5()
                                            .px(px(8.5))
                                            .py(px(2.5))
                                            .rounded(pill_radius(5.0, cx))
                                            .bg(pal.bg_elevated)
                                            .border_1()
                                            .border_color(pal.border)
                                            .cursor_pointer()
                                            .font_family(mono_font.clone())
                                            .font_semibold()
                                            .text_color(pal.text)
                                            .hover(|el| {
                                                el.border_color(pal.accent).text_color(pal.accent)
                                            })
                                            .on_click(move |_, _, cx| {
                                                cx.open_url(&channel_url);
                                            })
                                            .child(
                                                div()
                                                    .max_w(px(340.0))
                                                    .truncate()
                                                    .child(channel_badge),
                                            )
                                            .child(
                                                Icon::new(IconName::ExternalLink)
                                                    .size(px(11.5))
                                                    .flex_shrink_0(),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.6))
                                            .text_color(pal.text_sec)
                                            .child(publish_meta),
                                    )
                                    .when(!video.lane_label.trim().is_empty(), |el| {
                                        let lane: SharedString = video.lane_label.clone().into();
                                        el.child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(pill_radius(5.0, cx))
                                                .bg(pal.bg_elevated)
                                                .border_1()
                                                .border_color(pal.border)
                                                .font_family(mono_font)
                                                .text_size(rt.fs(11.0))
                                                .text_color(pal.text_sec)
                                                .child(lane),
                                        )
                                    }),
                            )
                            .child(
                                // 4-Column Core KPI Strip
                                h_flex()
                                    .id("detail-hero-kpis")
                                    .test_support()
                                    .w_full()
                                    .gap_2()
                                    .child(render_hero_kpi_card(
                                        format!("{:.1}x", video.outlier_multiplier),
                                        inspector::hero_kpi_outlier_mult(locale).to_owned(),
                                        pal.hot,
                                        rt,
                                    ))
                                    .child(render_hero_kpi_card(
                                        format_compact_views(video.views),
                                        inspector::hero_kpi_views_baseline(
                                            locale,
                                            format_compact_views(video.median_views),
                                        ),
                                        pal.text,
                                        rt,
                                    ))
                                    .child(render_hero_kpi_card(
                                        format!(
                                            "{} / {}",
                                            format_compact_views(vph),
                                            inspector::unit_hour_short(locale)
                                        ),
                                        inspector::hero_kpi_vph(locale).to_owned(),
                                        if is_fresh { pal.hot } else { pal.cyan },
                                        rt,
                                    ))
                                    .child(render_hero_kpi_card(like_val, like_lbl, like_col, rt)),
                            )
                            .child(
                                // 4 Core Action Buttons
                                h_flex()
                                    .w_full()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("insp-open-yt")
                                            .primary()
                                            .h(btn_h)
                                            .px(px(12.0))
                                            .icon(IconName::Play)
                                            .label(inspector::hero_action_open_yt(locale))
                                            .on_click(move |_, _, cx| {
                                                cx.open_url(&yt_url);
                                            }),
                                    )
                                    .child(
                                        Button::new("insp-toggle-save")
                                            .outline()
                                            .h(btn_h)
                                            .px(px(11.0))
                                            .selected(video.is_bookmarked)
                                            .icon(if video.is_bookmarked {
                                                IconName::BookmarkCheck
                                            } else {
                                                IconName::Bookmark
                                            })
                                            .label(if video.is_bookmarked {
                                                inspector::hero_action_saved_video(locale)
                                            } else {
                                                inspector::hero_action_save_video(locale)
                                            })
                                            .on_click(move |_, _, cx| {
                                                let target = Arc::clone(&video_for_save);
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.toggle_bookmark(&target, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new("insp-toggle-watch")
                                            .outline()
                                            .h(btn_h)
                                            .px(px(11.0))
                                            .selected(is_watched)
                                            .icon(if is_watched {
                                                IconName::UserCheck
                                            } else {
                                                IconName::UserPlus
                                            })
                                            .label(if is_watched {
                                                inspector::hero_action_watching_channel(locale)
                                            } else {
                                                inspector::hero_action_watch_channel(locale)
                                            })
                                            .on_click(move |_, _, cx| {
                                                let target = Arc::clone(&video_for_watch);
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.toggle_watch_channel_from_video(
                                                        &target, cx,
                                                    );
                                                });
                                            }),
                                    )
                                    .child({
                                        let creator_cid = video.channel_id.clone();
                                        Button::new("insp-open-creator-lab")
                                            .outline()
                                            .h(btn_h)
                                            .px(px(11.0))
                                            .icon(IconName::ChartColumn)
                                            .tooltip(inspector::creator_lab_tooltip(locale))
                                            .label(inspector::hero_action_creator_lab(locale))
                                            .on_click(move |_, _, cx| {
                                                let cid = creator_cid.clone();
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.open_creator_lab_for_channel_id(
                                                        &cid, false, cx,
                                                    );
                                                });
                                            })
                                    }),
                            ),
                    ),
            )
            .child(self.render_study_note_panel(video, study_status, rt, cx))
    }
}
