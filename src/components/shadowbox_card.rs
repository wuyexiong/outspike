use crate::components::{
    CardLayoutMetrics, MetricPill,
    outlier_card::{format_age_label, render_metric_cell},
};
use crate::image_cache::BoundedImageCache;
use crate::theme::{OutspikePalette, control_radius, pill_radius};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _, Theme, WindowExt as _, h_flex, notification::NotificationType, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    TestSupportExt as _, Window, div, img, px, relative, rgb, rgba,
};
use outspike_core::{
    i18n::{Locale, tr::radar},
    scoring::format_compact_views,
};
use std::path::PathBuf;

/// Candidate cover + title draft mixed directly into the live Radar Grid during Step 3.1
/// `180px` Feed Shadow-Boxing blind tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShadowBoxDraft {
    pub slot_key: &'static str,
    pub variant_label: SharedString,
    pub title: SharedString,
    pub channel_title: SharedString,
    pub subs: u64,
    pub image_path: Option<PathBuf>,
    pub blind_mode: bool,
    pub feed_position_one_based: usize,
}

/// Feed-native draft card rendered alongside real [`crate::components::OutlierCard`]s inside `v_virtual_list`.
/// Strictly binds its cover image to the grid's scoped [`BoundedImageCache`] and applies
/// `.rounded_t(...)` directly on `gpui::img(...)` (`BC-09`).
#[derive(IntoElement)]
pub struct ShadowBoxDraftCard {
    draft: ShadowBoxDraft,
    locale: Locale,
    layout: CardLayoutMetrics,
    image_cache: Option<Entity<BoundedImageCache>>,
}

impl ShadowBoxDraftCard {
    pub fn new(draft: ShadowBoxDraft, locale: Locale) -> Self {
        Self {
            draft,
            locale,
            layout: CardLayoutMetrics::default(),
            image_cache: None,
        }
    }

    #[must_use]
    pub const fn with_layout(mut self, layout: CardLayoutMetrics) -> Self {
        self.layout = layout;
        self
    }

    #[must_use]
    pub fn with_image_cache(mut self, cache: Entity<BoundedImageCache>) -> Self {
        self.image_cache = Some(cache);
        self
    }
}

impl RenderOnce for ShadowBoxDraftCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let locale = self.locale;
        let draft = self.draft;
        let layout = self.layout;
        let image_cache = self.image_cache;

        let card_id = ElementId::Name(format!("shadowbox-draft-card-{}", draft.slot_key).into());
        let stage_id = ElementId::Name(format!("shadowbox-draft-stage-{}", draft.slot_key).into());
        let img_id = ElementId::Name(format!("shadowbox-draft-img-{}", draft.slot_key).into());
        let title_id = ElementId::Name(format!("shadowbox-draft-title-{}", draft.slot_key).into());

        let top_radius = layout.top_radius;
        let thumb_height = layout.thumb_height;
        let inset = layout.overlay_inset;
        let metrics_radius = control_radius(cx);
        let pill_r = pill_radius(4.0, cx);
        let placeholder_surface = pal.bg_elevated;
        let placeholder_ink = pal.text_muted;
        let placeholder_hint: SharedString = radar::shadowbox_pick_cover_hint(locale).into();

        let border_col = if draft.blind_mode {
            pal.border
        } else {
            pal.accent
        };

        let thumb_layer = match draft.image_path.clone() {
            Some(local_path) => img(local_path)
                .when_some(image_cache, |el, cache| el.image_cache(&cache))
                .id(img_id)
                .absolute()
                .inset_0()
                .w_full()
                .h_full()
                .aspect_ratio(layout.thumb_aspect_ratio)
                .rounded_t(top_radius)
                .object_fit(ObjectFit::Cover)
                .with_fallback(move || {
                    v_flex()
                        .size_full()
                        .rounded_t(top_radius)
                        .bg(placeholder_surface)
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Image)
                                .size(px(20.0))
                                .text_color(placeholder_ink),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(placeholder_ink)
                                .child(placeholder_hint.clone()),
                        )
                        .into_any_element()
                })
                .test_support()
                .into_any_element(),
            None => v_flex()
                .size_full()
                .rounded_t(top_radius)
                .bg(placeholder_surface)
                .items_center()
                .justify_center()
                .gap_1()
                .child(
                    Icon::new(IconName::Image)
                        .size(px(20.0))
                        .text_color(pal.accent),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(pal.text_sec)
                        .child(placeholder_hint),
                )
                .into_any_element(),
        };

        // In Blind Mask mode, render realistic outlier metrics so the eye has zero visual giveaway.
        let (fake_mult, fake_vs, fake_views, fake_median, fake_vel, fake_age) =
            if draft.slot_key == "a" {
                (
                    12.4,
                    8.6,
                    "148K".to_owned(),
                    "11.9K".to_owned(),
                    "49K/d".to_owned(),
                    3.0,
                )
            } else {
                (
                    9.8,
                    7.2,
                    "116K".to_owned(),
                    "11.8K".to_owned(),
                    "38K/d".to_owned(),
                    3.0,
                )
            };

        let subs_text = format!(
            "{} · {} {}",
            draft.channel_title,
            format_compact_views(draft.subs),
            radar::metric_subs(locale)
        );
        let age_text = format_age_label(fake_age, locale);
        let variant_for_toast = draft.variant_label.clone();
        let pos_for_toast = draft.feed_position_one_based;
        let locale_for_toast = locale;

        v_flex()
            .id(card_id)
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(layout.card_radius)
            .overflow_hidden()
            .bg(pal.bg_card)
            .border_1()
            .border_color(border_col)
            .cursor_pointer()
            .hover(|s| s.border_color(pal.accent))
            .on_click(move |_, window, cx| {
                let msg: SharedString = radar::shadowbox_blind_hit_toast(
                    locale_for_toast,
                    &variant_for_toast,
                    pos_for_toast,
                )
                .into();
                window.push_notification((NotificationType::Info, msg), cx);
            })
            .child(
                div()
                    .id(stage_id)
                    .test_support()
                    .relative()
                    .w_full()
                    .h(thumb_height)
                    .max_h(thumb_height)
                    .flex_shrink_0()
                    .overflow_hidden()
                    .bg(pal.bg_elevated)
                    .rounded_t(top_radius)
                    .child(thumb_layer)
                    .child(
                        h_flex()
                            .absolute()
                            .top(inset)
                            .left(inset)
                            .right(inset)
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(if draft.blind_mode {
                                MetricPill::outlier_primary(fake_mult, false, self.locale)
                                    .scale(layout.pill_scale)
                                    .into_any_element()
                            } else {
                                div()
                                    .px(px((6.0 * layout.pill_scale).round()))
                                    .py(px((2.0 * layout.pill_scale).round()))
                                    .rounded(pill_r)
                                    .bg(pal.accent)
                                    .font_family(mono_font.clone())
                                    .text_size(px((10.0 * layout.pill_scale).clamp(8.5, 11.0)))
                                    .font_bold()
                                    .text_color(pal.accent_fg)
                                    .child(draft.variant_label.clone())
                                    .into_any_element()
                            })
                            .child(if draft.blind_mode {
                                MetricPill::views_to_subs(fake_vs, self.locale)
                                    .scale(layout.pill_scale)
                                    .into_any_element()
                            } else {
                                div()
                                    .px(px((5.5 * layout.pill_scale).round()))
                                    .py(px((2.0 * layout.pill_scale).round()))
                                    .rounded(pill_r)
                                    .bg(pal.cyan)
                                    .font_family(mono_font.clone())
                                    .text_size(px((9.5 * layout.pill_scale).clamp(8.0, 10.5)))
                                    .font_bold()
                                    .text_color(pal.spike_badge_fg)
                                    .child(radar::shadowbox_badge(locale))
                                    .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(inset)
                            .right(inset)
                            .px(px((5.5 * layout.pill_scale).round()))
                            .py(px((1.5 * layout.pill_scale).round()))
                            .rounded(pill_r)
                            .bg(rgba(0x0a0c_10dc))
                            .font_family(mono_font.clone())
                            .text_size(px((10.0 * layout.pill_scale).clamp(8.2, 11.0)))
                            .font_semibold()
                            .text_color(rgb(0x00ff_ffff))
                            .child("11:42"),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .justify_between()
                    .px(layout.body_px)
                    .py(layout.body_py)
                    .gap(layout.body_gap)
                    .child(
                        v_flex()
                            .gap(px(3.5))
                            .child(
                                div()
                                    .id(title_id)
                                    .test_support()
                                    .h(layout.title_box_height)
                                    .overflow_hidden()
                                    .text_size(layout.title_font_size)
                                    .font_semibold()
                                    .line_height(relative(1.34))
                                    .line_clamp(2)
                                    .text_color(pal.text)
                                    .child(draft.title),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_1p5()
                                    .text_size(layout.meta_font_size)
                                    .text_color(pal.text_sec)
                                    .child(div().min_w_0().flex_1().truncate().child(subs_text))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_color(pal.text_muted)
                                            .child(age_text),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .px(layout.metrics_px)
                            .py(layout.metrics_py)
                            .rounded(metrics_radius)
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .gap_1p5()
                            .child(render_metric_cell(
                                fake_views,
                                radar::metric_views(locale),
                                pal.text,
                                layout.metric_val_size,
                                layout.metric_lbl_size,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(render_metric_cell(
                                fake_median,
                                radar::metric_channel_median(locale),
                                pal.text,
                                layout.metric_val_size,
                                layout.metric_lbl_size,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(render_metric_cell(
                                fake_vel,
                                radar::metric_views_per_day(locale),
                                pal.text,
                                layout.metric_val_size,
                                layout.metric_lbl_size,
                                mono_font,
                                &pal,
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use crate::components::outlier_card::{
        CardLayoutMetrics, format_age_label, resolve_youtube_channel_url,
    };
    use gpui_kit::px;
    use outspike_core::{
        i18n::Locale,
        models::{ContentStyle, SourceMode, VideoOutlier},
    };

    fn make_sample_video() -> VideoOutlier {
        VideoOutlier {
            video_id: "vid_unit_1".to_owned(),
            url: "https://www.youtube.com/watch?v=vid_unit_1".to_owned(),
            title: "Sample Outlier".to_owned(),
            description: String::new(),
            channel_id: "UC_unit_creator".to_owned(),
            channel_title: "Unit Creator".to_owned(),
            channel_handle: "@unitcreator".to_owned(),
            channel_url: "https://www.youtube.com/@unitcreator".to_owned(),
            published_at: "2026-12-10".to_owned(),
            age_days: 6.4,
            age_hours: 153.6,
            duration_sec: 720,
            duration_fmt: "12:00".to_owned(),
            views: 420_000,
            likes: 18_000,
            comments: 950,
            views_per_day: 65_000,
            views_per_hour: 2_734,
            thumbnail_url: String::new(),
            local_thumb_path: None,
            pack_id: "indie_saas".to_owned(),
            lane_label: "Indie SaaS".to_owned(),
            matched_query: "micro saas".to_owned(),
            source_mode: SourceMode::Search,
            content_style: ContentStyle::Teardown,
            subs: 9_800,
            channel_video_count: 18,
            median_views: 5_200,
            recent_longform_count: 12,
            outlier_multiplier: 80.7,
            velocity_multiplier: 80.7,
            views_to_subs: 42.8,
            is_consistent_winner: false,
            effective_outlier_score: 80.7,
            teardown_priority_score: 92.0,
            recent_uploads: Vec::new(),
            is_bookmarked: false,
        }
    }

    #[test]
    fn card_layout_metrics_scales_16x9_cover_and_typography_across_2_to_5_columns() {
        let widths = [252.0_f32, 292.0, 340.0, 410.0, 500.0];
        let mut prev_thumb_h = px(0.0);
        let mut prev_row_h = px(0.0);
        let mut prev_title_fs = px(0.0);

        for w in widths {
            let m = CardLayoutMetrics::from_card_width(w);
            let expected_inner_w = w - 2.0;
            let expected_thumb_h = (expected_inner_w * 9.0 / 16.0).round();
            assert_eq!(m.card_width, px(w));
            assert_eq!(m.thumb_height, px(expected_thumb_h));
            assert!(
                (m.thumb_aspect_ratio - (16.0 / 9.0)).abs() < 0.015,
                "thumb_aspect_ratio ({}) must remain proportional 16:9 at width {w}",
                m.thumb_aspect_ratio
            );
            assert!(
                m.row_height > m.thumb_height + m.title_box_height + px(48.0),
                "row_height ({:?}) must leave room for 2-line title + meta + 3-col metrics at width {w}",
                m.row_height
            );
            assert!(m.thumb_height >= prev_thumb_h);
            assert!(m.row_height >= prev_row_h);
            assert!(m.title_font_size >= prev_title_fs);
            prev_thumb_h = m.thumb_height;
            prev_row_h = m.row_height;
            prev_title_fs = m.title_font_size;
        }

        assert!(!CardLayoutMetrics::from_card_width(252.0).show_mined_pill);
        assert!(CardLayoutMetrics::from_card_width(292.0).show_mined_pill);
        assert_eq!(
            CardLayoutMetrics::from_card_width(120.0).card_width,
            px(220.0)
        );

        let compact = CardLayoutMetrics::compact_180px(1.0, px(10.0));
        assert_eq!(compact.card_width, px(180.0));
        assert_eq!(compact.thumb_height, px(100.0));
        assert!((compact.thumb_aspect_ratio - (16.0 / 9.0)).abs() < 0.015);
        assert!(!compact.show_mined_pill);
    }

    #[test]
    fn resolve_youtube_channel_url_covers_direct_handle_channel_id_and_fallback() {
        let mut v = make_sample_video();
        v.channel_url = "  https://www.youtube.com/@unitcreator  ".to_owned();
        assert_eq!(
            resolve_youtube_channel_url(&v),
            "https://www.youtube.com/@unitcreator"
        );

        v.channel_url.clear();
        assert_eq!(
            resolve_youtube_channel_url(&v),
            "https://www.youtube.com/@unitcreator"
        );

        v.channel_handle = "non_at_handle".to_owned();
        assert_eq!(
            resolve_youtube_channel_url(&v),
            "https://www.youtube.com/channel/UC_unit_creator"
        );

        v.channel_id.clear();
        assert_eq!(
            resolve_youtube_channel_url(&v),
            "https://www.youtube.com/watch?v=vid_unit_1"
        );

        assert_eq!(format_age_label(0.5, Locale::En).as_ref(), "30m ago");
        assert_eq!(format_age_label(6.0, Locale::En).as_ref(), "6h ago");
        assert_eq!(format_age_label(6.0, Locale::ZhCn).as_ref(), "6小时前");
        assert_eq!(format_age_label(153.6, Locale::ZhCn).as_ref(), "6天前");
    }
}
