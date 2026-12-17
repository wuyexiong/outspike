use crate::components::MetricPill;
use crate::states::GlobalStore;
use crate::theme::OutspikePalette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, StyledExt as _, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, TestSupportExt as _, Window, div, img, px, relative, rgb, rgba,
};
use outspike_core::{
    i18n::Locale,
    models::{SourceMode, VideoOutlier},
    scoring::format_compact_views,
};
use std::sync::Arc;

pub const CARD_THUMB_HEIGHT: gpui_kit::Pixels = px(160.0);
const CARD_TOP_RADIUS: gpui_kit::Pixels = px(9.0);

/// High-frequency 120Hz `RenderOnce` video card rendered inside `v_virtual_list`.
/// Strictly adheres to `BC-09` (applies `.rounded_t(...)` directly on `gpui::img(path)`).
#[derive(IntoElement)]
pub struct OutlierCard {
    item: Arc<VideoOutlier>,
    selected: bool,
    locale: Locale,
}

impl OutlierCard {
    pub fn new(item: Arc<VideoOutlier>, selected: bool, locale: Locale) -> Self {
        Self {
            item,
            selected,
            locale,
        }
    }
}

fn format_age_label(age_days: f64, locale: Locale) -> SharedString {
    let days = (age_days.round().max(1.0)) as u32;
    match locale {
        Locale::En => format!("{days}d ago").into(),
        Locale::ZhCn => format!("{days}天前").into(),
    }
}

fn render_metric_cell(
    value: String,
    label: &'static str,
    mono_font: SharedString,
    pal: &OutspikePalette,
) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(1.5))
        .child(
            div()
                .font_family(mono_font)
                .text_size(px(11.5))
                .font_bold()
                .text_color(pal.text)
                .truncate()
                .child(value),
        )
        .child(
            div()
                .text_size(px(9.5))
                .text_color(pal.text_muted)
                .truncate()
                .child(label),
        )
}

impl RenderOnce for OutlierCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let strings = self.locale.strings();
        let item = self.item;
        let selected = self.selected;

        let card_id = ElementId::Name(format!("outlier-card-{}", item.video_id).into());
        let bookmark_id = ElementId::Name(format!("outlier-bm-{}", item.video_id).into());

        let border_col = if selected { pal.accent } else { pal.border };
        let placeholder_surface = pal.bg_elevated;
        let placeholder_ink = pal.text_muted;
        let handle_fallback: SharedString = item.channel_handle.clone().into();

        let thumb_debug_id = format!("outlier-thumb-img-{}", item.video_id);
        let stage_debug_id = format!("outlier-thumb-stage-{}", item.video_id);
        let title_debug_id = format!("outlier-title-{}", item.video_id);

        let thumb_layer = match item.local_thumb_path.clone() {
            Some(local_path) => img(local_path)
                // BC-09 + Taffy aspect-ratio guard: gpui::img injects intrinsic aspect_ratio (e.g. 4:3 on hqdefault.jpg),
                // which stretches in-flow flex children past THUMB_HEIGHT into the title area below.
                // Pinning absolute bounds + min_h_0 + max_h locks the cover strictly to the top 160px stage.
                .id(ElementId::Name(thumb_debug_id.into()))
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(CARD_THUMB_HEIGHT)
                .min_w_0()
                .min_h_0()
                .max_h(CARD_THUMB_HEIGHT)
                .rounded_t(CARD_TOP_RADIUS)
                .object_fit(ObjectFit::Cover)
                .with_fallback(move || {
                    v_flex()
                        .size_full()
                        .rounded_t(CARD_TOP_RADIUS)
                        .bg(placeholder_surface)
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Video)
                                .size(px(20.0))
                                .text_color(placeholder_ink),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(placeholder_ink)
                                .child(handle_fallback.clone()),
                        )
                        .into_any_element()
                })
                .test_support()
                .into_any_element(),
            None => v_flex()
                .size_full()
                .rounded_t(CARD_TOP_RADIUS)
                .bg(placeholder_surface)
                .items_center()
                .justify_center()
                .gap_1()
                .child(
                    Icon::new(IconName::Video)
                        .size(px(20.0))
                        .text_color(placeholder_ink),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(placeholder_ink)
                        .child(handle_fallback),
                )
                .into_any_element(),
        };

        let is_bookmarked = item.is_bookmarked;
        let item_for_bookmark = Arc::clone(&item);
        let item_for_select = Arc::clone(&item);

        let subs_text = format!(
            "{} · {} {}",
            item.channel_title,
            format_compact_views(item.subs),
            strings.metric_subs
        );
        let age_text = format_age_label(item.age_days, self.locale);

        let views_str = format_compact_views(item.views);
        let median_str = format_compact_views(item.median_views);
        let velocity_str = format!("{}/d", format_compact_views(item.views_per_day));

        v_flex()
            .id(card_id)
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(10.0))
            .overflow_hidden()
            .bg(pal.bg_card)
            .border_1()
            .border_color(border_col)
            .cursor_pointer()
            .when(!selected, |el| el.hover(|s| s.border_color(pal.text_muted)))
            .on_click(move |_, _window, cx| {
                let chosen = Arc::clone(&item_for_select);
                GlobalStore::get(cx).update(cx, |store, cx| store.select_video(Some(chosen), cx));
            })
            .child(
                // Top Section: Dedicated 16:9 Thumbnail Stage (strictly clipped to CARD_THUMB_HEIGHT; zero title overlap)
                div()
                    .id(ElementId::Name(stage_debug_id.into()))
                    .test_support()
                    .relative()
                    .w_full()
                    .h(CARD_THUMB_HEIGHT)
                    .max_h(CARD_THUMB_HEIGHT)
                    .flex_shrink_0()
                    .overflow_hidden()
                    .bg(pal.bg_elevated)
                    .rounded_t(CARD_TOP_RADIUS)
                    .child(thumb_layer)
                    .child(
                        // Top-left: Outlier Multiplier / STREAK + optional MINED pill
                        h_flex()
                            .absolute()
                            .top(px(8.0))
                            .left(px(8.0))
                            .items_center()
                            .gap_1()
                            .child(MetricPill::outlier_primary(
                                item.outlier_multiplier,
                                item.is_consistent_winner,
                                self.locale,
                            ))
                            .when(item.source_mode == SourceMode::Mined, |el| {
                                el.child(MetricPill::mined(self.locale))
                            }),
                    )
                    .child(
                        // Top-right: Views / Subs ratio pill
                        div()
                            .absolute()
                            .top(px(8.0))
                            .right(px(8.0))
                            .child(MetricPill::views_to_subs(item.views_to_subs, self.locale)),
                    )
                    .child(
                        // Bottom-left: Quick Bookmark button (stops propagation so card selection isn't hijacked)
                        div()
                            .id(bookmark_id)
                            .absolute()
                            .bottom(px(7.0))
                            .left(px(8.0))
                            .p(px(4.0))
                            .rounded(px(4.0))
                            .bg(if is_bookmarked {
                                pal.lime_badge_bg
                            } else {
                                rgba(0x0a0c_10cc).into()
                            })
                            .text_color(if is_bookmarked {
                                pal.lime_badge_fg
                            } else {
                                rgb(0x00ff_ffff).into()
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, _window, cx| {
                                cx.stop_propagation();
                                let target = Arc::clone(&item_for_bookmark);
                                GlobalStore::get(cx)
                                    .update(cx, |store, cx| store.toggle_bookmark(&target, cx));
                            })
                            .child(
                                Icon::new(if is_bookmarked {
                                    IconName::BookmarkCheck
                                } else {
                                    IconName::Bookmark
                                })
                                .size(px(12.0)),
                            ),
                    )
                    .child(
                        // Bottom-right: Video duration pill
                        div()
                            .absolute()
                            .bottom(px(7.0))
                            .right(px(7.0))
                            .child(MetricPill::duration(item.duration_fmt.clone())),
                    ),
            )
            .child(
                // Bottom Section: Opaque Card Body strictly below the cover (2-line title, channel + subs + age, 3-col metrics)
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .bg(pal.bg_card)
                    .border_t_1()
                    .border_color(pal.border)
                    .px(px(12.0))
                    .py(px(10.0))
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .id(ElementId::Name(title_debug_id.into()))
                                    .test_support()
                                    .w_full()
                                    .text_size(px(13.0))
                                    .font_bold()
                                    .line_height(relative(1.34))
                                    .text_color(pal.text)
                                    .line_clamp(2)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(item.title.clone()),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .text_size(px(11.2))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_color(pal.text_sec)
                                            .truncate()
                                            .child(subs_text),
                                    )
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
                            .items_center()
                            .gap_1()
                            .px(px(8.0))
                            .py(px(5.5))
                            .rounded(px(6.0))
                            .bg(pal.bg_elevated)
                            .child(render_metric_cell(
                                views_str,
                                strings.metric_views,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(render_metric_cell(
                                median_str,
                                strings.metric_channel_median,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(render_metric_cell(
                                velocity_str,
                                strings.metric_views_per_day,
                                mono_font,
                                &pal,
                            )),
                    ),
            )
    }
}
