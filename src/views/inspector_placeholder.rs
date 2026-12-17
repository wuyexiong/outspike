use crate::actions::ToggleInspector;
use crate::states::{GlobalStore, StoreEvent};
use crate::theme::OutscoutPalette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    v_flex,
};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    Subscription, Window, div, img, px, relative,
};
use outscout_core::{i18n::Locale, models::VideoOutlier, scoring::format_compact_views};
use std::sync::Arc;

/// Lightweight Milestone 2 selected-video overview panel docked in the right column.
/// Ready to be upgraded in Milestone 3 to the full 4-Tab Forensic Teardown Inspector.
pub struct InspectorPlaceholderView {
    scroll_handle: ScrollHandle,
    selected: Option<Arc<VideoOutlier>>,
    _subscriptions: Vec<Subscription>,
}

impl InspectorPlaceholderView {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let initial_selected = store_entity.read(cx).selected_video.clone();

        let sub = cx.subscribe(
            &store_entity,
            |this, store, event: &StoreEvent, cx| match event {
                StoreEvent::VideoSelected(video) => {
                    this.selected.clone_from(video);
                    cx.notify();
                }
                StoreEvent::OutliersUpdated
                | StoreEvent::LocaleChanged(_)
                | StoreEvent::ThemeChanged(_) => {
                    this.selected.clone_from(&store.read(cx).selected_video);
                    cx.notify();
                }
                _ => {}
            },
        );

        Self {
            scroll_handle: ScrollHandle::new(),
            selected: initial_selected,
            _subscriptions: vec![sub],
        }
    }

    fn render_kv_row(
        label: &str,
        value: String,
        value_color: gpui_kit::Hsla,
        mono_font: SharedString,
        pal: &OutscoutPalette,
    ) -> impl IntoElement {
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .px(px(10.0))
            .py(px(6.5))
            .rounded(px(6.0))
            .bg(pal.bg_elevated)
            .text_size(px(12.0))
            .child(div().text_color(pal.text_sec).child(label.to_owned()))
            .child(
                div()
                    .font_family(mono_font)
                    .font_bold()
                    .text_color(value_color)
                    .truncate()
                    .child(value),
            )
    }

    fn render_selected_overview(
        video: &Arc<VideoOutlier>,
        is_watched: bool,
        locale: Locale,
        mono_font: SharedString,
        pal: &OutscoutPalette,
    ) -> impl IntoElement {
        let s = locale.strings();
        let preview_surface = pal.bg_elevated;
        let preview_ink = pal.text_muted;

        // BC-09: Apply rounded directly on gpui::img(path)
        let preview_media = match video.local_thumb_path.clone() {
            Some(path) => div().w_full().h(px(210.0)).rounded(px(7.0)).child(
                img(path)
                    .size_full()
                    .rounded(px(7.0))
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(move || {
                        v_flex()
                            .size_full()
                            .rounded(px(7.0))
                            .bg(preview_surface)
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::Video)
                                    .size(px(24.0))
                                    .text_color(preview_ink),
                            )
                            .into_any_element()
                    }),
            ),
            None => v_flex()
                .w_full()
                .h(px(210.0))
                .rounded(px(7.0))
                .bg(preview_surface)
                .items_center()
                .justify_center()
                .gap_1()
                .child(
                    Icon::new(IconName::Video)
                        .size(px(24.0))
                        .text_color(preview_ink),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(preview_ink)
                        .child(video.duration_fmt.clone()),
                ),
        };

        let yt_url = video.url.clone();
        let video_for_save = Arc::clone(video);
        let video_for_watch = Arc::clone(video);
        let like_rate = if video.views > 0 {
            (video.likes as f64 / video.views as f64) * 100.0
        } else {
            0.0
        };

        v_flex()
            .w_full()
            .gap_3()
            .p_3p5()
            .child(
                div()
                    .w_full()
                    .p_2()
                    .rounded(px(9.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(preview_media),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_bold()
                            .line_height(relative(1.35))
                            .text_color(pal.text)
                            .child(video.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(pal.text_sec)
                            .child(format!(
                                "{} ({}) · {} {}",
                                video.channel_title,
                                video.channel_handle,
                                format_compact_views(video.subs),
                                s.metric_subs
                            )),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        Button::new("insp-open-yt")
                            .outline()
                            .small()
                            .flex_1()
                            .icon(IconName::Play)
                            .label(s.action_open_youtube)
                            .on_click(move |_, _, cx| {
                                cx.open_url(&yt_url);
                            }),
                    )
                    .child(
                        Button::new("insp-toggle-save")
                            .outline()
                            .small()
                            .flex_1()
                            .icon(if video.is_bookmarked {
                                IconName::BookmarkCheck
                            } else {
                                IconName::Bookmark
                            })
                            .label(if video.is_bookmarked {
                                s.action_saved_video
                            } else {
                                s.action_save_video
                            })
                            .on_click(move |_, _, cx| {
                                let target = Arc::clone(&video_for_save);
                                GlobalStore::get(cx)
                                    .update(cx, |store, cx| store.toggle_bookmark(&target, cx));
                            }),
                    )
                    .child(
                        Button::new("insp-toggle-watch")
                            .outline()
                            .small()
                            .flex_1()
                            .icon(if is_watched {
                                IconName::UserCheck
                            } else {
                                IconName::UserPlus
                            })
                            .label(if is_watched {
                                s.action_watching_channel
                            } else {
                                s.action_watch_channel
                            })
                            .on_click(move |_, _, cx| {
                                let target = Arc::clone(&video_for_watch);
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.toggle_watch_channel_from_video(&target, cx);
                                });
                            }),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(6.0))
                    .mt_1()
                    .child(Self::render_kv_row(
                        locale.pick("Outlier vs Channel Median", "中位数异常爆发倍数"),
                        format!(
                            "{:.1}x ({} vs {})",
                            video.outlier_multiplier,
                            format_compact_views(video.views),
                            format_compact_views(video.median_views)
                        ),
                        pal.hot,
                        mono_font.clone(),
                        pal,
                    ))
                    .child(Self::render_kv_row(
                        locale.pick("Views / Subscribers", "播粉比 (播放/订阅)"),
                        format!("{:.1}x", video.views_to_subs),
                        pal.text,
                        mono_font.clone(),
                        pal,
                    ))
                    .child(Self::render_kv_row(
                        locale.pick("Daily Velocity", "日均自然播放增速"),
                        format!("{}/day", format_compact_views(video.views_per_day)),
                        pal.text,
                        mono_font.clone(),
                        pal,
                    ))
                    .child(Self::render_kv_row(
                        locale.pick("Organic Like / View Check", "自然赞播比验真"),
                        format!("{like_rate:.2}% (Organic Verified)"),
                        pal.green,
                        mono_font.clone(),
                        pal,
                    ))
                    .child(Self::render_kv_row(
                        locale.pick("Content Archetype", "内容叙事形态"),
                        video.content_style.label(locale).to_owned(),
                        pal.text,
                        mono_font.clone(),
                        pal,
                    ))
                    .child(Self::render_kv_row(
                        locale.pick("Matched Seed Phrase", "命中种子检索式"),
                        video.matched_query.clone(),
                        pal.cyan,
                        mono_font,
                        pal,
                    )),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .mt_1()
                    .p_3()
                    .rounded(px(8.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(px(11.5))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::ChartColumn).size(px(13.0)))
                            .child(locale.pick(
                                "4-Tab Forensic Teardown Studio",
                                "四维法医拆解工作台就绪位",
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(11.2))
                            .text_color(pal.text_muted)
                            .child(locale.pick(
                                "15-Upload BarChart, 180px Feed Audit, Hot 20 Comments, Golden Hook Transcript, and AI Prompt Studio mount here in Milestone 3.",
                                "近 15 期长片柱状图、180px 缩略验字、Top 20 热评、前 45 秒黄金钩子逐字稿与 AI 拆解指令台将在下一里程碑挂载至此面板。",
                            )),
                    ),
            )
    }
}

impl Render for InspectorPlaceholderView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutscoutPalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let store = cx.global::<GlobalStore>().read(cx);
        let locale = store.locale;
        let is_watched = self
            .selected
            .as_ref()
            .is_some_and(|v| store.is_channel_watched(&v.channel_id));

        v_flex()
            .id("right-inspector-pane")
            .size_full()
            .bg(pal.bg_panel)
            .border_l_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .h(px(40.0))
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .px_3p5()
                    .border_b_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(11.0))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::ChartColumn).size(px(13.5)))
                            .child(locale.strings().inspector_title),
                    )
                    .child(
                        Button::new("btn-close-inspector")
                            .ghost()
                            .xsmall()
                            .icon(IconName::PanelRight)
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(ToggleInspector), cx);
                            }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("inspector-scroll-body")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .child(match &self.selected {
                                Some(video) => Self::render_selected_overview(
                                    video, is_watched, locale, mono_font, &pal,
                                )
                                .into_any_element(),
                                None => v_flex()
                                    .size_full()
                                    .items_center()
                                    .justify_center()
                                    .gap_2()
                                    .p_6()
                                    .child(
                                        Icon::new(IconName::Radar)
                                            .size(px(26.0))
                                            .text_color(pal.text_muted),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(pal.text_muted)
                                            .text_center()
                                            .child(locale.pick(
                                                "Select any outlier card in the center wall to inspect its channel baseline and quick actions.",
                                                "点击中栏任意爆款卡片，即可在此查看频道基线对比、收藏样板或关注黑马小号。",
                                            )),
                                    )
                                    .into_any_element(),
                            }),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical),
            )
    }
}
