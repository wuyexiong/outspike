use crate::components::MetricPill;
use crate::dialogs::open_watchlist_batch_assign_dialog;
use crate::image_cache::BoundedImageCache;
use crate::states::GlobalStore;
use crate::theme::{OutspikePalette, control_radius, pill_radius};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, StyledExt as _, Theme, h_flex, v_flex};
use gpui_kit::component::{WindowExt as _, notification::NotificationType};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, Pixels, RenderOnce, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, TestSupportExt as _, Window, div, img, px, relative, rgb, rgba,
};
use outspike_core::{
    i18n::Locale,
    models::{SourceMode, StudyWorkflowStatus, VideoOutlier, WatchedChannel},
    scoring::format_compact_views,
};
use std::path::PathBuf;
use std::sync::Arc;

/// Baseline 16:9 thumbnail stage height for a ~286px reference card.
pub const CARD_THUMB_HEIGHT: Pixels = px(160.0);

/// Responsive geometry & typography tokens derived from the live column card width
/// across 1, 2, 3, 4, and 5+ horizontal columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardLayoutMetrics {
    pub card_width: Pixels,
    pub thumb_height: Pixels,
    pub thumb_aspect_ratio: f32,
    pub row_height: Pixels,
    pub card_radius: Pixels,
    pub top_radius: Pixels,
    pub overlay_inset: Pixels,
    pub pill_scale: f32,
    pub show_mined_pill: bool,
    pub bookmark_pad: Pixels,
    pub bookmark_icon_size: Pixels,
    pub body_px: Pixels,
    pub body_py: Pixels,
    pub body_gap: Pixels,
    pub title_font_size: Pixels,
    pub title_box_height: Pixels,
    pub meta_font_size: Pixels,
    pub metrics_px: Pixels,
    pub metrics_py: Pixels,
    pub metric_val_size: Pixels,
    pub metric_lbl_size: Pixels,
}

impl Default for CardLayoutMetrics {
    fn default() -> Self {
        Self::from_card_width(286.0)
    }
}

impl CardLayoutMetrics {
    /// Computes exact 16:9 proportional cover dimensions and adaptive card typography/spacing
    /// for any rendered card width (`card_w`) at default 100% scale and 10px card radius.
    pub fn from_card_width(card_w: f32) -> Self {
        Self::from_card_width_and_scale(card_w, 1.0, px(10.0))
    }

    /// Computes proportional 16:9 cover dimensions and adaptive card typography/spacing
    /// coupled to the live global `ui_scale` (`0.90..=1.25`) and `card_radius` (`0px / 10px / 14px`).
    pub fn from_card_width_and_scale(
        card_w: f32,
        ui_scale: f32,
        active_card_radius: Pixels,
    ) -> Self {
        let clamped_w = card_w.max(220.0);
        // Subtract 2px (left + right 1px card border) so the inner cover stage is exact 16:9.
        let inner_w = (clamped_w - 2.0).max(160.0);
        let thumb_h = (inner_w * 9.0 / 16.0).round();
        let thumb_aspect_ratio = inner_w / thumb_h.max(1.0);

        let scale = (clamped_w / 300.0).clamp(0.86, 1.18);
        let factor = ui_scale.clamp(0.90, 1.25);
        let is_default_scale = (factor - 1.0).abs() < 0.001;
        let is_default_radius = (active_card_radius.as_f32() - 10.0).abs() < 0.01;

        let card_r = if active_card_radius.as_f32() <= 0.01 {
            0.0
        } else if is_default_radius {
            (10.0 * scale).round().clamp(8.0, 12.0)
        } else {
            active_card_radius.as_f32().clamp(0.0, 16.0)
        };
        let top_r = if card_r <= 0.01 {
            0.0
        } else {
            (card_r - 1.0).max(1.0)
        };

        let title_fs_base = (13.0 * scale).clamp(11.8, 14.5);
        let title_fs = if is_default_scale {
            title_fs_base
        } else {
            (title_fs_base * factor).clamp(11.0, 18.0)
        };
        let title_box_h = (title_fs * 1.35 * 2.0).ceil();
        let body_h_base = (136.0 * scale).round().clamp(118.0, 162.0);
        let body_h = if is_default_scale {
            body_h_base
        } else {
            (body_h_base * factor).round().clamp(112.0, 210.0)
        };

        let meta_fs_base = (11.2 * scale).clamp(10.2, 12.4);
        let val_fs_base = (11.5 * scale).clamp(10.2, 12.8);
        let lbl_fs_base = (9.5 * scale).clamp(8.5, 10.5);

        Self {
            card_width: px(clamped_w),
            thumb_height: px(thumb_h),
            thumb_aspect_ratio,
            row_height: px(thumb_h + body_h),
            card_radius: px(card_r),
            top_radius: px(top_r),
            overlay_inset: px((8.0 * scale).round().clamp(6.0, 10.0)),
            pill_scale: scale.clamp(0.86, 1.12),
            show_mined_pill: clamped_w >= 268.0,
            bookmark_pad: px((4.0 * scale).round().clamp(3.5, 5.5)),
            bookmark_icon_size: px((12.0 * scale).clamp(10.5, 13.5)),
            body_px: px((12.0 * scale).round().clamp(9.0, 15.0)),
            body_py: px((10.0 * scale).round().clamp(8.0, 12.5)),
            body_gap: px((6.0 * scale).round().clamp(4.5, 8.0)),
            title_font_size: px(title_fs),
            title_box_height: px(title_box_h),
            meta_font_size: px(if is_default_scale {
                meta_fs_base
            } else {
                (meta_fs_base * factor).clamp(9.5, 15.5)
            }),
            metrics_px: px((8.0 * scale).round().clamp(6.0, 11.0)),
            metrics_py: px((5.5 * scale).clamp(4.5, 7.2)),
            metric_val_size: px(if is_default_scale {
                val_fs_base
            } else {
                (val_fs_base * factor).clamp(9.5, 16.0)
            }),
            metric_lbl_size: px(if is_default_scale {
                lbl_fs_base
            } else {
                (lbl_fs_base * factor).clamp(8.5, 13.5)
            }),
        }
    }

    /// Compact `180px` mobile-feed geometry for Step 3.1 Feed Shadow-Boxing blind tests.
    /// Locks exact 180px card width (`178x100` 16:9 thumbnail stage) so creators judge real
    /// mobile-feed thumb-stopping legibility alongside real niche outliers.
    pub fn compact_180px(ui_scale: f32, active_card_radius: Pixels) -> Self {
        let card_w = 180.0_f32;
        let inner_w = card_w - 2.0; // 178px
        let thumb_h = (inner_w * 9.0 / 16.0).round(); // 100px
        let thumb_aspect_ratio = inner_w / thumb_h.max(1.0);
        let factor = ui_scale.clamp(0.90, 1.25);
        let card_r = if active_card_radius.as_f32() <= 0.01 {
            0.0
        } else {
            active_card_radius.as_f32().min(8.0)
        };
        let top_r = if card_r <= 0.01 {
            0.0
        } else {
            (card_r - 1.0).max(1.0)
        };
        let title_fs = (11.2 * factor).clamp(10.4, 13.2);
        let title_box_h = (title_fs * 1.32 * 2.0).ceil();
        let body_h = (104.0 * factor).round().clamp(96.0, 134.0);

        Self {
            card_width: px(card_w),
            thumb_height: px(thumb_h),
            thumb_aspect_ratio,
            row_height: px(thumb_h + body_h),
            card_radius: px(card_r),
            top_radius: px(top_r),
            overlay_inset: px(5.0),
            pill_scale: 0.78,
            show_mined_pill: false,
            bookmark_pad: px(3.0),
            bookmark_icon_size: px(10.0),
            body_px: px(8.0),
            body_py: px(7.0),
            body_gap: px(4.0),
            title_font_size: px(title_fs),
            title_box_height: px(title_box_h),
            meta_font_size: px((9.8 * factor).clamp(9.0, 11.8)),
            metrics_px: px(5.5),
            metrics_py: px(4.0),
            metric_val_size: px((9.8 * factor).clamp(9.0, 11.8)),
            metric_lbl_size: px((8.2 * factor).clamp(7.8, 10.2)),
        }
    }
}

/// Resolves the canonical clickable YouTube channel URL for a given outlier video.
pub fn resolve_youtube_channel_url(video: &VideoOutlier) -> String {
    let direct = video.channel_url.trim();
    if !direct.is_empty() {
        return direct.to_owned();
    }
    let handle = video.channel_handle.trim();
    if handle.starts_with('@') {
        return format!("https://www.youtube.com/{handle}");
    }
    let cid = video.channel_id.trim();
    if !cid.is_empty() {
        return format!("https://www.youtube.com/channel/{cid}");
    }
    video.url.clone()
}

/// High-frequency 120Hz `RenderOnce` video card rendered inside `v_virtual_list`.
/// Strictly adheres to `BC-09` (applies `.rounded_t(...)` directly on `gpui::img(path)`).
#[derive(IntoElement)]
pub struct OutlierCard {
    item: Arc<VideoOutlier>,
    selected: bool,
    compare_selected: bool,
    channel_watched: bool,
    emphasize_vph: bool,
    locale: Locale,
    layout: CardLayoutMetrics,
    image_cache: Option<Entity<BoundedImageCache>>,
    study_badge: Option<(StudyWorkflowStatus, bool)>,
}

impl OutlierCard {
    pub fn new(item: Arc<VideoOutlier>, selected: bool, locale: Locale) -> Self {
        Self {
            item,
            selected,
            compare_selected: false,
            channel_watched: false,
            emphasize_vph: false,
            locale,
            layout: CardLayoutMetrics::default(),
            image_cache: None,
            study_badge: None,
        }
    }

    #[must_use]
    pub const fn with_compare_selected(mut self, compare_selected: bool) -> Self {
        self.compare_selected = compare_selected;
        self
    }

    #[must_use]
    pub const fn with_channel_watched(mut self, channel_watched: bool) -> Self {
        self.channel_watched = channel_watched;
        self
    }

    #[must_use]
    pub const fn with_emphasize_vph(mut self, emphasize_vph: bool) -> Self {
        self.emphasize_vph = emphasize_vph;
        self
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

    #[must_use]
    pub const fn with_study_badge(mut self, badge: Option<(StudyWorkflowStatus, bool)>) -> Self {
        self.study_badge = badge;
        self
    }
}

fn format_age_label(age_hours: f64, locale: Locale) -> SharedString {
    let clamped = age_hours.max(0.0);
    if clamped > 0.0 && clamped < 1.0 {
        let mins = (clamped * 60.0).round().max(1.0) as u32;
        return match locale {
            Locale::En => format!("{mins}m ago").into(),
            Locale::ZhCn => format!("{mins}分钟前").into(),
        };
    }
    if clamped > 0.0 && clamped < 48.0 {
        let hours = clamped.round().max(1.0) as u32;
        return match locale {
            Locale::En => format!("{hours}h ago").into(),
            Locale::ZhCn => format!("{hours}小时前").into(),
        };
    }
    let days = ((clamped / 24.0).round().max(1.0)) as u32;
    match locale {
        Locale::En => format!("{days}d ago").into(),
        Locale::ZhCn => format!("{days}天前").into(),
    }
}

fn render_metric_cell(
    value: String,
    label: &'static str,
    val_color: gpui_kit::Hsla,
    val_size: Pixels,
    lbl_size: Pixels,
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
                .text_size(val_size)
                .font_bold()
                .text_color(val_color)
                .truncate()
                .child(value),
        )
        .child(
            div()
                .text_size(lbl_size)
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
        let compare_selected = self.compare_selected;
        let channel_watched = self.channel_watched;
        let emphasize_vph = self.emphasize_vph;
        let layout = self.layout;
        let image_cache = self.image_cache;
        let study_badge = self.study_badge;

        let card_id = ElementId::Name(format!("outlier-card-{}", item.video_id).into());
        let compare_id = ElementId::Name(format!("outlier-cmp-{}", item.video_id).into());
        let bookmark_id = ElementId::Name(format!("outlier-bm-{}", item.video_id).into());
        let watchlist_id = ElementId::Name(format!("outlier-wl-{}", item.video_id).into());
        let channel_link_id = ElementId::Name(format!("outlier-channel-{}", item.video_id).into());
        let vph_pill_id = ElementId::Name(format!("outlier-vph-pill-{}", item.video_id).into());
        let velocity_cell_id =
            ElementId::Name(format!("outlier-velocity-{}", item.video_id).into());
        let vel_mult_id = ElementId::Name(format!("outlier-vel-mult-{}", item.video_id).into());

        let bookmark_radius = pill_radius(4.0, cx);
        let metrics_radius = control_radius(cx);

        let border_col = if selected {
            pal.accent
        } else if compare_selected {
            pal.cyan
        } else {
            pal.border
        };
        let placeholder_surface = pal.bg_elevated;
        let placeholder_ink = pal.text_muted;
        let handle_fallback: SharedString = item.channel_handle.clone().into();
        let top_radius = layout.top_radius;
        let thumb_height = layout.thumb_height;

        let thumb_debug_id = format!("outlier-thumb-img-{}", item.video_id);
        let stage_debug_id = format!("outlier-thumb-stage-{}", item.video_id);
        let title_debug_id = format!("outlier-title-{}", item.video_id);

        let thumb_layer = match item.local_thumb_path.clone() {
            Some(local_path) => img(local_path)
                // Bind to RadarGridView's bounded LRU ImageCache so thumbnails never leak into
                // GPUI's unbounded global App::loading_assets map.
                .when_some(image_cache, |el, cache| el.image_cache(&cache))
                // BC-09 + Full-Width Proportional 16:9 Stage Guard:
                // `gpui::img` injects intrinsic image aspect_ratio (e.g. 4:3 on `hqdefault.jpg`) ONLY when
                // `style.aspect_ratio.is_none()`. Explicitly pinning `.aspect_ratio(layout.thumb_aspect_ratio)`
                // with `.inset_0().size_full()` guarantees the cover fills 100% left-to-right across 2..5+ columns
                // with zero right-side whitespace while preserving exact 16:9 proportionality.
                .id(ElementId::Name(thumb_debug_id.into()))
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
                .rounded_t(top_radius)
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
        let vid_for_compare = item.video_id.clone();
        let item_for_bookmark = Arc::clone(&item);
        let item_for_watchlist = Arc::clone(&item);
        let item_for_select = Arc::clone(&item);
        let channel_url = resolve_youtube_channel_url(&item);

        let subs_text = format!(
            "{} · {} {}",
            item.channel_title,
            format_compact_views(item.subs),
            strings.metric_subs
        );
        let age_hours = item.effective_age_hours();
        let vph = item.effective_views_per_hour();
        let vel_mult = item.effective_velocity_multiplier();
        let is_fresh_hot = item.is_fresh_hot_video();
        let show_vph_metric = is_fresh_hot || emphasize_vph;
        let age_text = format_age_label(age_hours, self.locale);

        let views_str = format_compact_views(item.views);
        let median_str = format_compact_views(item.median_views);
        let (velocity_str, velocity_label, velocity_color) = if show_vph_metric {
            (
                format!("{}/h", format_compact_views(vph)),
                strings.metric_views_per_hour,
                if is_fresh_hot { pal.hot } else { pal.cyan },
            )
        } else {
            (
                format!("{}/d", format_compact_views(item.views_per_day)),
                strings.metric_views_per_day,
                pal.text,
            )
        };
        let vel_mult_str = if vel_mult >= 100.0 {
            format!("{vel_mult:.0}x")
        } else {
            format!("{vel_mult:.1}x")
        };
        let vel_mult_color = if is_fresh_hot && vel_mult >= 3.0 {
            pal.hot
        } else if vel_mult >= 2.0 {
            pal.cyan
        } else {
            pal.text_sec
        };
        let show_vph_overlay = layout.show_mined_pill && is_fresh_hot && vph > 0;
        let show_vel_mult_overlay =
            !show_vph_overlay && layout.show_mined_pill && emphasize_vph && vel_mult >= 2.0;
        let inset = layout.overlay_inset;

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
            .when(!selected, |el| el.hover(|s| s.border_color(pal.text_muted)))
            .on_click(move |_, _window, cx| {
                let chosen = Arc::clone(&item_for_select);
                GlobalStore::get(cx).update(cx, |store, cx| store.select_video(Some(chosen), cx));
            })
            .child(
                // Top Section: Proportional 16:9 Full-Bleed Thumbnail Stage (100% card width, zero right gap)
                div()
                    .id(ElementId::Name(stage_debug_id.into()))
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
                        // Top overlay bar: left Outlier Multiplier (+ optional MINED) & right Views/Subs ratio
                        h_flex()
                            .absolute()
                            .top(inset)
                            .left(inset)
                            .right(inset)
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .min_w_0()
                                    .child(
                                        MetricPill::outlier_primary(
                                            item.outlier_multiplier,
                                            item.is_consistent_winner,
                                            self.locale,
                                        )
                                        .scale(layout.pill_scale),
                                    )
                                    .when(show_vph_overlay, |el| {
                                        el.child(div().id(vph_pill_id).test_support().child(
                                            MetricPill::vph_surge(vph).scale(layout.pill_scale),
                                        ))
                                    })
                                    .when(show_vel_mult_overlay, |el| {
                                        el.child(
                                            MetricPill::velocity_mult(vel_mult)
                                                .scale(layout.pill_scale),
                                        )
                                    })
                                    .when(
                                        !show_vph_overlay
                                            && !show_vel_mult_overlay
                                            && layout.show_mined_pill
                                            && item.source_mode == SourceMode::Mined,
                                        |el| {
                                            el.child(
                                                MetricPill::mined(self.locale)
                                                    .scale(layout.pill_scale),
                                            )
                                        },
                                    ),
                            )
                            .child(
                                div().flex_shrink_0().child(
                                    MetricPill::views_to_subs(item.views_to_subs, self.locale)
                                        .scale(layout.pill_scale),
                                ),
                            ),
                    )
                    .child(
                        // Bottom-left: Compare checkbox (2..5 topic brief) + Quick Bookmark + optional Study Workflow badge
                        h_flex()
                            .absolute()
                            .bottom(inset)
                            .left(inset)
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id(compare_id)
                                    .test_support()
                                    .p(layout.bookmark_pad)
                                    .rounded(bookmark_radius)
                                    .border_1()
                                    .border_color(if compare_selected {
                                        pal.accent
                                    } else {
                                        rgba(0xffff_ff44).into()
                                    })
                                    .bg(if compare_selected {
                                        pal.accent
                                    } else {
                                        rgba(0x0a0c_10cc).into()
                                    })
                                    .text_color(if compare_selected {
                                        pal.accent_fg
                                    } else {
                                        rgb(0x00ff_ffff).into()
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
                                        .size(layout.bookmark_icon_size),
                                    ),
                            )
                            .child(
                                div()
                                    .id(bookmark_id)
                                    .p(layout.bookmark_pad)
                                    .rounded(bookmark_radius)
                                    .bg(if is_bookmarked {
                                        pal.spike_badge_bg
                                    } else {
                                        rgba(0x0a0c_10cc).into()
                                    })
                                    .text_color(if is_bookmarked {
                                        pal.spike_badge_fg
                                    } else {
                                        rgb(0x00ff_ffff).into()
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
                                        .size(layout.bookmark_icon_size),
                                    ),
                            )
                            .child(
                                div()
                                    .id(watchlist_id)
                                    .test_support()
                                    .p(layout.bookmark_pad)
                                    .rounded(bookmark_radius)
                                    .bg(if channel_watched {
                                        pal.cyan
                                    } else {
                                        rgba(0x0a0c_10cc).into()
                                    })
                                    .text_color(if channel_watched {
                                        pal.spike_badge_fg
                                    } else {
                                        rgb(0x00ff_ffff).into()
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_, window, cx| {
                                        cx.stop_propagation();
                                        if window.has_active_dialog(cx) {
                                            return;
                                        }
                                        let ch = WatchedChannel {
                                            channel_id: item_for_watchlist.channel_id.clone(),
                                            channel_title: item_for_watchlist.channel_title.clone(),
                                            channel_handle: item_for_watchlist
                                                .channel_handle
                                                .clone(),
                                            subs: item_for_watchlist.subs,
                                            median_views: item_for_watchlist.median_views,
                                            group_name: String::new(),
                                            added_at_unix: chrono::Utc::now().timestamp(),
                                        };
                                        open_watchlist_batch_assign_dialog(&[ch], 1, window, cx);
                                    })
                                    .child(
                                        Icon::new(if channel_watched {
                                            IconName::UserCheck
                                        } else {
                                            IconName::UserPlus
                                        })
                                        .size(layout.bookmark_icon_size),
                                    ),
                            )
                            .when_some(
                                study_badge.filter(|&(st, has_note)| {
                                    st != StudyWorkflowStatus::ToStudy || has_note
                                }),
                                |el, (st, _has_note)| {
                                    let (pill_fill, pill_ink, pill_label) = match st {
                                        StudyWorkflowStatus::Adaptable => {
                                            (pal.accent, pal.accent_fg, st.label(self.locale))
                                        }
                                        StudyWorkflowStatus::Produced => {
                                            (pal.cyan, pal.spike_badge_fg, st.label(self.locale))
                                        }
                                        StudyWorkflowStatus::ToStudy => (
                                            rgba(0x0a0c_10cc).into(),
                                            rgb(0x00ff_ffff).into(),
                                            self.locale.pick("Note", "笔记"),
                                        ),
                                    };
                                    el.child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(3.0))
                                            .px(px(5.5))
                                            .py(px(2.0))
                                            .rounded(bookmark_radius)
                                            .bg(pill_fill)
                                            .text_color(pill_ink)
                                            .text_size(px(
                                                (10.0 * layout.pill_scale).clamp(8.5, 11.0)
                                            ))
                                            .font_bold()
                                            .child(Icon::new(IconName::Pencil).size(px(
                                                (9.5 * layout.pill_scale).clamp(8.0, 10.5),
                                            )))
                                            .child(pill_label),
                                    )
                                },
                            ),
                    )
                    .child(
                        // Bottom-right: Video duration pill
                        div().absolute().bottom(inset).right(inset).child(
                            MetricPill::duration(item.duration_fmt.clone())
                                .scale(layout.pill_scale),
                        ),
                    ),
            )
            .child(
                // Bottom Section: Adaptive Card Body (2-line title, clickable channel + subs + age, 3-col metrics)
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .bg(pal.bg_card)
                    .border_t_1()
                    .border_color(pal.border)
                    .px(layout.body_px)
                    .py(layout.body_py)
                    .justify_between()
                    .gap(layout.body_gap)
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(4.5))
                            .child(
                                div()
                                    .id(ElementId::Name(title_debug_id.into()))
                                    .test_support()
                                    .w_full()
                                    .min_h(layout.title_box_height)
                                    .text_size(layout.title_font_size)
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
                                    .text_size(layout.meta_font_size)
                                    .child(
                                        h_flex()
                                            .id(channel_link_id)
                                            .test_support()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap(px(3.5))
                                            .cursor_pointer()
                                            .text_color(pal.text_sec)
                                            .hover(|s| s.text_color(pal.accent))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(move |_, _window, cx| {
                                                cx.stop_propagation();
                                                cx.open_url(&channel_url);
                                            })
                                            .child(div().min_w_0().truncate().child(subs_text))
                                            .child(
                                                Icon::new(IconName::ExternalLink)
                                                    .size(px((layout.meta_font_size.as_f32()
                                                        * 0.88)
                                                        .clamp(9.0, 11.0)))
                                                    .flex_shrink_0(),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_color(if is_fresh_hot {
                                                pal.hot
                                            } else {
                                                pal.text_muted
                                            })
                                            .when(
                                                is_fresh_hot,
                                                gpui_kit::component::StyledExt::font_semibold,
                                            )
                                            .child(age_text),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .px(layout.metrics_px)
                            .py(layout.metrics_py)
                            .rounded(metrics_radius)
                            .bg(pal.bg_elevated)
                            .child(render_metric_cell(
                                views_str,
                                strings.metric_views,
                                pal.text,
                                layout.metric_val_size,
                                layout.metric_lbl_size,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(render_metric_cell(
                                median_str,
                                strings.metric_channel_median,
                                pal.text,
                                layout.metric_val_size,
                                layout.metric_lbl_size,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(
                                div()
                                    .id(velocity_cell_id)
                                    .test_support()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .min_w_0()
                                            .gap(px(1.5))
                                            .child(
                                                div()
                                                    .font_family(mono_font.clone())
                                                    .text_size(layout.metric_val_size)
                                                    .font_bold()
                                                    .text_color(velocity_color)
                                                    .truncate()
                                                    .child(velocity_str),
                                            )
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .min_w_0()
                                                    .items_center()
                                                    .gap(px(3.5))
                                                    .child(
                                                        div()
                                                            .text_size(layout.metric_lbl_size)
                                                            .text_color(pal.text_muted)
                                                            .truncate()
                                                            .child(velocity_label),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(vel_mult_id)
                                                            .test_support()
                                                            .flex_shrink_0()
                                                            .font_family(mono_font)
                                                            .text_size(layout.metric_lbl_size)
                                                            .font_bold()
                                                            .text_color(vel_mult_color)
                                                            .child(vel_mult_str),
                                                    ),
                                            ),
                                    ),
                            ),
                    ),
            )
    }
}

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

/// Feed-native draft card rendered alongside real [`OutlierCard`]s inside `v_virtual_list`.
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
        let strings = self.locale.strings();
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
        let placeholder_hint: SharedString = self
            .locale
            .pick("Pick a local cover image", "请选择本地封面草图")
            .into();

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
            strings.metric_subs
        );
        let age_text = format_age_label(fake_age, self.locale);
        let variant_for_toast = draft.variant_label.clone();
        let pos_for_toast = draft.feed_position_one_based;
        let locale_for_toast = self.locale;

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
                let msg: SharedString = match locale_for_toast {
                    Locale::En => {
                        format!("Blind test hit: {variant_for_toast} (Feed slot #{pos_for_toast})")
                            .into()
                    }
                    Locale::ZhCn => {
                        format!("盲测点中：{variant_for_toast}（信息流第 {pos_for_toast} 位）")
                            .into()
                    }
                };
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
                                    .child(self.locale.pick("SHADOW BOX", "盲测草稿"))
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
                                strings.metric_views,
                                pal.text,
                                layout.metric_val_size,
                                layout.metric_lbl_size,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(render_metric_cell(
                                fake_median,
                                strings.metric_channel_median,
                                pal.text,
                                layout.metric_val_size,
                                layout.metric_lbl_size,
                                mono_font.clone(),
                                &pal,
                            ))
                            .child(render_metric_cell(
                                fake_vel,
                                strings.metric_views_per_day,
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
    use super::{CardLayoutMetrics, format_age_label, resolve_youtube_channel_url};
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
        // Representative card widths for 5-col (252px), 4-col (292px), 3-col (340px), 2-col (410px), 1-col (500px)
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

        // Crowded 5-column cards (< 268px) hide secondary MINED pill to prevent badge overlap
        assert!(!CardLayoutMetrics::from_card_width(252.0).show_mined_pill);
        assert!(CardLayoutMetrics::from_card_width(292.0).show_mined_pill);
        // Ultra-narrow input clamps safely at 220px floor
        assert_eq!(
            CardLayoutMetrics::from_card_width(120.0).card_width,
            px(220.0)
        );

        // Compact 180px Shadow-Boxing layout preserves 16:9 proportion at exact 180px width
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
