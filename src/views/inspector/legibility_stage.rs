use super::InspectorView;
use super::render_shell::InspectorRenderTheme;
use crate::components::resolve_youtube_channel_url;
use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, INSPECTOR_DEFAULT_WIDTH, card_radius, control_radius,
    fixed_height_input, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _,
    button::Button,
    h_flex,
    input::Input,
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Focusable as _, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, div, img,
    px, relative,
};
use outspike_core::{
    models::{StudyWorkflowStatus, SwipeAtomKind, VideoOutlier},
    scoring::format_compact_views,
};
use std::path::PathBuf;
use std::sync::Arc;

impl InspectorView {
    // ── Top Thumbnail Legibility Stage & Quick Actions (§6.8) ──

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
        let s = locale.strings();
        let is_180 = self.feed_180px_mode;
        let local_path: Option<PathBuf> = video.local_thumb_path.clone();

        // Full HD fills 100% of the inspector preview stage at an exact 16:9 ratio;
        // 180px Feed locks exact 180x101.25px (16:9) mobile feed size.
        let pane_w = self
            .measured_width
            .filter(|w| *w > px(160.0))
            .unwrap_or(INSPECTOR_DEFAULT_WIDTH);
        let stage_inner_w = (pane_w.as_f32() - 41.5).max(180.0);
        let full_hd_h = (stage_inner_w * 9.0 / 16.0).round();
        let (thumb_w, thumb_h, thumb_aspect) = if is_180 {
            (Some(px(180.0)), px(101.25), 16.0 / 9.0)
        } else {
            (None, px(full_hd_h), stage_inner_w / full_hd_h.max(1.0))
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
                    // CRITICAL BC-09 + explicit 16:9 aspect_ratio lock so 4:3 hqdefault & 16:9 covers
                    // span 100% left-to-right of the stage without Taffy intrinsic-ratio shrinkage.
                    // Bound to InspectorView's tiny 4-entry LRU cache so selected HD previews never
                    // accumulate in GPUI's unbounded global App::loading_assets map.
                    img(path)
                        .image_cache(&thumb_cache)
                        .id("inspector-thumb-img")
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full()
                        .aspect_ratio(thumb_aspect)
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
                                        .size(px(22.0))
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
                                .size(px(22.0))
                                .text_color(fallback_ink),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(scaled_f32(10.5, cx))
                                .text_color(fallback_ink)
                                .child(dur_label),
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
                s.metric_subs,
            )
        } else {
            format!(
                "{} ({}) · {} {}",
                video.channel_title,
                video.channel_handle,
                format_compact_views(video.subs),
                s.metric_subs,
            )
        };
        let video_for_save = Arc::clone(video);
        let video_for_watch = Arc::clone(video);

        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_2p5()
            .px_3p5()
            .py_3()
            .border_b_1()
            .border_color(pal.border)
            .child(
                // Switch bar: Thumbnail Legibility Audit + [Full HD | 180px Feed] segmented toggle
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(scaled_f32(11.0, cx))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(
                                Icon::new(if is_180 {
                                    IconName::Smartphone
                                } else {
                                    IconName::Monitor
                                })
                                .size(px(12.5)),
                            )
                            .child(
                                locale.pick("Thumbnail Legibility Audit", "封面手机端可读性检验"),
                            )
                            .when(is_180, |el| {
                                el.child(
                                    div()
                                        .px(px(4.5))
                                        .py(px(0.5))
                                        .rounded(pill_radius(3.5, cx))
                                        .bg(pal.accent_soft)
                                        .font_family(mono_font.clone())
                                        .text_size(scaled_f32(9.5, cx))
                                        .text_color(pal.text)
                                        .child("180x101"),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .rounded(pill_radius(5.0, cx))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("btn-thumb-full-hd")
                                    .test_support()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .cursor_pointer()
                                    .text_size(scaled_f32(10.5, cx))
                                    .font_bold()
                                    .when(!is_180, |el| el.bg(pal.accent).text_color(pal.accent_fg))
                                    .when(is_180, |el| {
                                        el.text_color(pal.text_sec)
                                            .hover(|h| h.text_color(pal.text))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_thumb_180px_mode(false, cx);
                                    }))
                                    .child(s.thumb_full_hd),
                            )
                            .child(
                                div()
                                    .id("btn-thumb-180px-feed")
                                    .test_support()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .cursor_pointer()
                                    .text_size(scaled_f32(10.5, cx))
                                    .font_bold()
                                    .when(is_180, |el| el.bg(pal.accent).text_color(pal.accent_fg))
                                    .when(!is_180, |el| {
                                        el.text_color(pal.text_sec)
                                            .hover(|h| h.text_color(pal.text))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_thumb_180px_mode(true, cx);
                                    }))
                                    .child(s.thumb_180px_feed),
                            ),
                    ),
            )
            .child(
                // Preview Stage
                div()
                    .w_full()
                    .p_2()
                    .rounded(card_radius(cx))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(thumb_slot),
            )
            .child(
                // Title + Clickable Channel Subtitle
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_size(scaled_f32(13.5, cx))
                            .font_bold()
                            .line_height(relative(1.32))
                            .line_clamp(2)
                            .text_color(pal.text)
                            .child(video.title.clone()),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .font_family(mono_font)
                            .text_size(scaled_f32(11.2, cx))
                            .text_color(pal.text_sec)
                            .child(
                                h_flex()
                                    .id("inspector-channel-link")
                                    .test_support()
                                    .items_center()
                                    .gap_1()
                                    .min_w_0()
                                    .cursor_pointer()
                                    .hover(|el| el.text_color(pal.accent))
                                    .on_click(move |_, _, cx| {
                                        cx.open_url(&channel_url);
                                    })
                                    .child(div().min_w_0().truncate().child(channel_badge))
                                    .child(
                                        Icon::new(IconName::ExternalLink)
                                            .size(px(10.5))
                                            .flex_shrink_0(),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(pal.text_muted)
                                    .child(video.duration_fmt.clone()),
                            ),
                    ),
            )
            .child(
                // Quick Actions: YouTube | Save/Saved | + Watchlist/Watching
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        Button::new("insp-open-yt")
                            .outline()
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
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
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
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
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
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
                    )
                    .child({
                        let creator_cid = video.channel_id.clone();
                        Button::new("insp-open-creator-lab")
                            .outline()
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
                            .px(px(8.0))
                            .icon(IconName::ChartColumn)
                            .tooltip(locale.pick(
                                "Open Creator Lab (50-upload DNA & Packaging Wall)",
                                "打开作者实验室（近50期对照与封面视觉墙）",
                            ))
                            .label(locale.pick("Lab", "作者档案"))
                            .on_click(move |_, _, cx| {
                                let cid = creator_cid.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.open_creator_lab_for_channel_id(&cid, false, cx);
                                });
                            })
                    }),
            )
            .child(
                // Compact One-Line Study Note & Production Workflow Status Strip (Step 1.2)
                v_flex()
                    .id("inspector-study-note-strip")
                    .w_full()
                    .gap_1p5()
                    .p_2()
                    .rounded(rt.r_box(7.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .text_size(rt.fs(10.5))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(Icon::new(IconName::Pencil).size(px(11.0)))
                                    .child(locale.pick("Study Note", "复盘笔记")),
                            )
                            .child(h_flex().items_center().gap_1().children(
                                StudyWorkflowStatus::ALL.into_iter().map(|st| {
                                    let is_active = study_status == st;
                                    let pill_id = match st {
                                        StudyWorkflowStatus::ToStudy => "insp-status-to-study",
                                        StudyWorkflowStatus::Adaptable => "insp-status-adaptable",
                                        StudyWorkflowStatus::Produced => "insp-status-produced",
                                    };
                                    let (bg_col, fg_col, border_col) = if is_active {
                                        match st {
                                            StudyWorkflowStatus::ToStudy => {
                                                (pal.bg_elevated, pal.text, pal.text_muted)
                                            }
                                            StudyWorkflowStatus::Adaptable => {
                                                (pal.accent, pal.accent_fg, pal.accent)
                                            }
                                            StudyWorkflowStatus::Produced => {
                                                (pal.cyan, pal.spike_badge_fg, pal.cyan)
                                            }
                                        }
                                    } else {
                                        (pal.bg_panel, pal.text_muted, pal.border)
                                    };
                                    div()
                                        .id(pill_id)
                                        .test_support()
                                        .px(px(6.5))
                                        .py(px(1.5))
                                        .rounded(rt.r_pill(4.5))
                                        .bg(bg_col)
                                        .border_1()
                                        .border_color(border_col)
                                        .cursor_pointer()
                                        .text_size(rt.fs(10.0))
                                        .font_bold()
                                        .text_color(fg_col)
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.commit_study_note(Some(st), true, cx);
                                        }))
                                        .child(st.label(locale))
                                }),
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id("inspector-study-note-box")
                                    .flex_1()
                                    .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this.study_note_input.focus_handle(cx).is_focused(window)
                                        {
                                            this.commit_study_note(None, false, cx);
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.study_note_input)
                                            .id("inspector-study-note-input")
                                            .cleanable(true),
                                        rt.sp(FILTER_CONTROL_HEIGHT),
                                    )),
                            )
                            .child(
                                Button::new("btn-save-study-note")
                                    .outline()
                                    .size(rt.sp(FILTER_CONTROL_HEIGHT))
                                    .icon(IconName::Check)
                                    .tooltip(locale.pick("Save study note", "保存复盘笔记"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.commit_study_note(None, true, cx);
                                        if this.study_note_input.focus_handle(cx).is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("btn-insp-clip-atom")
                                    .outline()
                                    .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                    .px(px(8.0))
                                    .icon(IconName::Scissors)
                                    .label(locale.pick("Clip", "剪藏"))
                                    .tooltip(locale.pick(
                                        "Clip hook, title formula, thumbnail frame, or peak into Atomic Swipe Library",
                                        "一键剪藏开头钩子、标题母版、封面骨架或留存波峰到爆款元件库",
                                    ))
                                    .dropdown_menu_with_anchor(
                                        gpui_kit::Anchor::TopRight,
                                        move |menu, _window, _cx| {
                                            menu.item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::Hook.label(locale),
                                                )
                                                .icon(IconName::Zap)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::Hook,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::TitleFormula.label(locale),
                                                )
                                                .icon(IconName::FileText)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::TitleFormula,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::ThumbnailFrame.label(locale),
                                                )
                                                .icon(IconName::Image)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::ThumbnailFrame,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::PeakClip.label(locale),
                                                )
                                                .icon(IconName::Film)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::PeakClip,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                        },
                                    ),
                            ),
                    ),
            )
    }
}
