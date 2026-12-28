use super::{InspectorTab, InspectorView};
use crate::states::{CommentsLoadState, ForensicsLoadState, GlobalStore, TranscriptLoadState};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius, pill_radius, scaled_f32,
    scaled_px, ui_scale_factor,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, Selectable as _, StyledExt as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
    px, rgba,
};
use outspike_core::{
    briefing::MAX_COMPARE_VIDEOS,
    i18n::{Locale, tr::inspector},
    models::{StudyWorkflowStatus, TeardownMaterials, VideoOutlier},
    retention::VideoForensicsExt,
};

const DETAIL_MAX_WIDTH: Pixels = px(1080.0);

pub(super) struct InspectorVideoSnapshot<'a> {
    pub(super) video_arc: &'a std::sync::Arc<VideoOutlier>,
    pub(super) video: &'a VideoOutlier,
    pub(super) materials_arc: Option<&'a std::sync::Arc<TeardownMaterials>>,
    pub(super) materials: Option<&'a TeardownMaterials>,
    pub(super) forensics: Option<&'a VideoForensicsExt>,
    pub(super) comments_state: &'a CommentsLoadState,
    pub(super) transcript_state: &'a TranscriptLoadState,
    pub(super) forensics_state: &'a ForensicsLoadState,
    pub(super) materials_revision: u64,
}

pub(super) struct InspectorRenderTheme<'a> {
    pub(super) locale: Locale,
    pub(super) has_api_key: bool,
    pub(super) mono_font: SharedString,
    pub(super) pal: &'a OutspikePalette,
    pub(super) scale: f32,
    pub(super) r_ctrl: Pixels,
    pub(super) r_card: Pixels,
}

impl InspectorRenderTheme<'_> {
    pub(super) fn fs(&self, base: f32) -> Pixels {
        if (self.scale - 1.0).abs() < 0.001 {
            px(base)
        } else {
            px((base * self.scale * 2.0).round() / 2.0)
        }
    }

    pub(super) fn sp(&self, base: Pixels) -> Pixels {
        if (self.scale - 1.0).abs() < 0.001 {
            base
        } else {
            px((base.as_f32() * self.scale).round())
        }
    }

    pub(super) fn r_pill(&self, base: f32) -> Pixels {
        let ctrl = self.r_ctrl.as_f32();
        if ctrl <= 0.01 {
            px(0.0)
        } else if (ctrl - 6.0).abs() < 0.01 {
            px(base)
        } else {
            px((base * (ctrl / 6.0)).clamp(2.0, 99.0))
        }
    }

    pub(super) fn r_box(&self, base: f32) -> Pixels {
        let ctrl = self.r_ctrl.as_f32();
        if ctrl <= 0.01 {
            px(0.0)
        } else if (ctrl - 6.0).abs() < 0.01 {
            px(base)
        } else if base >= 7.0 {
            self.r_card
        } else {
            self.r_ctrl
        }
    }
}

fn render_kbd_chip(
    key_label: &'static str,
    active: bool,
    mono_font: SharedString,
    pal: &OutspikePalette,
    cx: &Context<InspectorView>,
) -> Div {
    div()
        .px(px(5.0))
        .py(px(0.5))
        .rounded(pill_radius(3.5, cx))
        .bg(if active {
            pal.accent_fg.opacity(0.18)
        } else {
            pal.bg_app
        })
        .border_1()
        .border_color(if active {
            rgba(0xffff_ff00).into()
        } else {
            pal.border
        })
        .font_family(mono_font)
        .text_size(scaled_f32(10.0, cx))
        .text_color(if active {
            pal.accent_fg
        } else {
            pal.text_muted
        })
        .child(key_label)
}

struct DetailTopbarProps<'a> {
    selected_id: Option<&'a str>,
    selected_title: Option<&'a str>,
    is_hidden: bool,
    batch_pos: (usize, usize),
    can_prev: bool,
    can_next: bool,
    in_compare: bool,
    compare_cnt: usize,
    locale: Locale,
}

impl InspectorView {
    fn render_detail_topbar(
        props: &DetailTopbarProps<'_>,
        mono_font: &SharedString,
        pal: &OutspikePalette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let DetailTopbarProps {
            selected_id,
            selected_title,
            is_hidden,
            batch_pos,
            can_prev,
            can_next,
            in_compare,
            compare_cnt,
            locale,
        } = *props;
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let has_video = selected_id.is_some();
        let vid_for_cmp = selected_id.unwrap_or("").to_owned();
        let vid_for_hide = selected_id.unwrap_or("").to_owned();
        let title_for_hide = selected_title.unwrap_or("").to_owned();
        let cmp_label = if in_compare {
            inspector::btn_in_compare_count(locale, compare_cnt, MAX_COMPARE_VIDEOS)
        } else {
            inspector::btn_add_compare_count(locale, compare_cnt, MAX_COMPARE_VIDEOS)
        };
        let pos_label = if batch_pos.1 > 0 {
            format!("{} / {}", batch_pos.0, batch_pos.1)
        } else {
            "0 / 0".to_owned()
        };

        div()
            .id("video-detail-topbar")
            .test_support()
            .w_full()
            .h(scaled_px(px(44.0), cx))
            .flex_shrink_0()
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .max_w(DETAIL_MAX_WIDTH)
                    .mx_auto()
                    .px_6()
                    .h_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        // Left: <- Back to List (Esc) + Batch Prev/Next Stepper (K / J)
                        h_flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                Button::new("btn-detail-back")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .icon(IconName::ArrowLeft)
                                    .label(format!("{} (Esc)", inspector::btn_back_to_list(locale)))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.close_video_detail(cx);
                                        });
                                    }),
                            )
                            .child(
                                h_flex()
                                    .id("detail-batch-stepper")
                                    .test_support()
                                    .h(ctrl_h)
                                    .items_center()
                                    .rounded(r_ctrl)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .overflow_hidden()
                                    .child(
                                        Button::new("btn-detail-prev")
                                            .ghost()
                                            .h(ctrl_h)
                                            .px(px(8.5))
                                            .disabled(!can_prev)
                                            .icon(IconName::ChevronLeft)
                                            .label(format!(
                                                "{} [K]",
                                                inspector::btn_prev_video(locale)
                                            ))
                                            .tooltip(inspector::tooltip_prev_video(locale))
                                            .on_click(|_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.step_detail_video(-1, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id("detail-batch-pos")
                                            .test_support()
                                            .h_full()
                                            .px(px(9.0))
                                            .flex()
                                            .items_center()
                                            .border_l_1()
                                            .border_r_1()
                                            .border_color(pal.border)
                                            .font_family(mono_font.clone())
                                            .text_size(scaled_f32(11.2, cx))
                                            .text_color(pal.text_muted)
                                            .child(pos_label),
                                    )
                                    .child(
                                        Button::new("btn-detail-next")
                                            .ghost()
                                            .h(ctrl_h)
                                            .px(px(8.5))
                                            .disabled(!can_next)
                                            .label(format!(
                                                "{} [J]",
                                                inspector::btn_next_video(locale)
                                            ))
                                            .icon(IconName::ChevronRight)
                                            .tooltip(inspector::tooltip_next_video(locale))
                                            .on_click(|_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.step_detail_video(1, cx);
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        // Right: Hide/Restore + Compare (N/5) Toggle + Upgraded Dossier & StoryBlueprint Dropdown
                        h_flex().items_center().gap_2().when(has_video, |el| {
                            el.child(
                                Button::new("btn-detail-toggle-hide")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .selected(is_hidden)
                                    .icon(if is_hidden {
                                        IconName::RotateCw
                                    } else {
                                        IconName::EyeOff
                                    })
                                    .label(if is_hidden {
                                        inspector::btn_unhide_video(locale)
                                    } else {
                                        inspector::btn_hide_video(locale)
                                    })
                                    .on_click(move |_, _, cx| {
                                        let vid = vid_for_hide.clone();
                                        let title = title_for_hide.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.toggle_hide_video(&vid, Some(&title), cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-detail-toggle-compare")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .selected(in_compare)
                                    .icon(if in_compare {
                                        IconName::Check
                                    } else {
                                        IconName::Columns2
                                    })
                                    .label(cmp_label)
                                    .on_click(move |_, _, cx| {
                                        let vid = vid_for_cmp.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.toggle_compare_video(&vid, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-insp-dossier-menu")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .icon(IconName::Database)
                                    .label(inspector::dossier_and_blueprint_btn(locale))
                                    .tooltip(inspector::dossier_menu_tooltip(locale))
                                    .dropdown_menu_with_anchor(
                                        gpui_kit::Anchor::TopRight,
                                        move |menu, _window, _cx| {
                                            menu.item(
                                                PopupMenuItem::new(
                                                    inspector::menu_copy_story_blueprint(locale),
                                                )
                                                .icon(IconName::Sparkles)
                                                .on_click(|_, _, cx| {
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store.copy_selected_story_blueprint(cx);
                                                    });
                                                }),
                                            )
                                            .separator()
                                            .item(
                                                PopupMenuItem::new(
                                                    inspector::dossier_copy_md_menu(locale),
                                                )
                                                .icon(IconName::Copy)
                                                .on_click(|_, _, cx| {
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store.copy_selected_source_dossier(
                                                            false, cx,
                                                        );
                                                    });
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    inspector::dossier_copy_json_menu(locale),
                                                )
                                                .icon(IconName::Code)
                                                .on_click(|_, _, cx| {
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store
                                                            .copy_selected_source_dossier(true, cx);
                                                    });
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    inspector::dossier_export_md_menu(locale),
                                                )
                                                .icon(IconName::Download)
                                                .on_click(|_, _, cx| {
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store.export_selected_source_dossier(
                                                            false, cx,
                                                        );
                                                    });
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    inspector::dossier_export_json_menu(locale),
                                                )
                                                .icon(IconName::FileText)
                                                .on_click(|_, _, cx| {
                                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                                        store.export_selected_source_dossier(
                                                            true, cx,
                                                        );
                                                    });
                                                }),
                                            )
                                        },
                                    ),
                            )
                        }),
                    ),
            )
    }

    fn render_tab_strip(
        &self,
        tab_bar_id: &'static str,
        hot_tab_label: SharedString,
        locale: Locale,
        mono_font: &SharedString,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> Div {
        let tabs: [(InspectorTab, IconName, SharedString, &'static str); 4] = [
            (
                InspectorTab::Math,
                IconName::ChartColumn,
                inspector::wide_tab_math_refs(locale).into(),
                "1",
            ),
            (
                InspectorTab::HotComments,
                IconName::MessageSquare,
                hot_tab_label,
                "2",
            ),
            (
                InspectorTab::Script,
                IconName::FileText,
                inspector::wide_tab_retention_script(locale).into(),
                "3",
            ),
            (
                InspectorTab::Prompt,
                IconName::Terminal,
                inspector::wide_tab_prompt_studio(locale).into(),
                "4",
            ),
        ];

        let r_bar = card_radius(cx);
        let r_tab = control_radius(cx);

        div().w_full().flex_shrink_0().child(
            h_flex()
                .id(tab_bar_id)
                .test_support()
                .w_full()
                .gap_1p5()
                .p(px(5.0))
                .rounded(r_bar)
                .bg(pal.bg_sidebar)
                .border_1()
                .border_color(pal.border)
                .children(tabs.into_iter().enumerate().map(
                    |(ix, (tab_kind, icon, label, kbd_txt))| {
                        let is_active = self.active_tab == tab_kind;
                        h_flex()
                            .id(ix)
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .h(scaled_px(px(36.0), cx))
                            .px_3()
                            .rounded(r_tab)
                            .items_center()
                            .justify_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .when(is_active, |el| el.bg(pal.accent).text_color(pal.accent_fg))
                            .when(!is_active, |el| {
                                el.text_color(pal.text_sec)
                                    .hover(|h| h.bg(pal.bg_elevated).text_color(pal.text))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.switch_tab(tab_kind, window, cx);
                            }))
                            .child(Icon::new(icon).size(px(14.0)).flex_shrink_0())
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(scaled_f32(12.8, cx))
                                    .font_bold()
                                    .child(label),
                            )
                            .child(render_kbd_chip(
                                kbd_txt,
                                is_active,
                                mono_font.clone(),
                                pal,
                                cx,
                            ))
                    },
                )),
        )
    }
}

impl Render for InspectorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.displayed_video_id.as_deref()
            != cx
                .global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str())
        {
            self.reconcile_selected_video(window, cx);
        }
        self.sync_prompt_preview(window, cx);

        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let scale = ui_scale_factor(cx);
        let r_ctrl = control_radius(cx);
        let r_card = card_radius(cx);
        let (
            locale,
            has_api_key,
            selected,
            active_materials,
            active_forensics,
            comments_state,
            transcript_state,
            forensics_state,
            is_watched,
            is_hidden,
            study_status,
            batch_pos,
            can_prev,
            can_next,
            in_compare,
            compare_cnt,
            materials_revision,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let sel = store.selected_video.clone();
            let watched = sel
                .as_ref()
                .is_some_and(|v| store.is_channel_watched(&v.channel_id));
            let hidden = sel
                .as_ref()
                .is_some_and(|v| store.is_video_hidden(&v.video_id));
            let st = sel.as_ref().map_or(StudyWorkflowStatus::ToStudy, |v| {
                store.workflow_status_for(&v.video_id)
            });
            let in_cmp = sel
                .as_ref()
                .is_some_and(|v| store.is_video_in_compare(&v.video_id));
            (
                store.locale,
                store.has_api_key,
                sel,
                store.active_materials.clone(),
                store.active_forensics.clone(),
                store.comments_state.clone(),
                store.transcript_state.clone(),
                store.forensics_state.clone(),
                watched,
                hidden,
                st,
                store.detail_batch_position(),
                store.can_step_detail_prev(),
                store.can_step_detail_next(),
                in_cmp,
                store.compare_selected_count(),
                store.materials_revision,
            )
        };
        let hot_tab_label: SharedString = match &comments_state {
            CommentsLoadState::Loaded { .. } => {
                let cnt = active_materials.as_ref().map_or(0, |m| m.comments.len());
                inspector::wide_tab_hot_comments_count(locale, cnt).into()
            }
            _ => inspector::wide_tab_hot_comments(locale).into(),
        };

        let entity_for_measure = cx.entity();
        let prev_width_bucket = self.measured_width.map_or(0, |w| w.as_f32().round() as i32);
        let rendered_pinned = self.is_tab_bar_pinned();
        let width_sensor = gpui_kit::canvas(
            move |bounds, window, cx| {
                let next_w = bounds.size.width;
                let next_bucket = next_w.as_f32().round() as i32;
                let width_changed = next_w > px(160.0) && next_bucket != prev_width_bucket;
                let pinned_changed =
                    entity_for_measure.read(cx).is_tab_bar_pinned() != rendered_pinned;
                if width_changed || pinned_changed {
                    let entity_next = entity_for_measure.clone();
                    window.on_next_frame(move |_window, cx| {
                        entity_next.update(cx, |this, cx| {
                            if width_changed {
                                this.measured_width = Some(next_w);
                            }
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .w_full()
        .h(px(0.0));

        let selected_id_opt = selected.as_ref().map(|v| v.video_id.as_str());
        let selected_title_opt = selected.as_ref().map(|v| v.title.as_str());
        let topbar_props = DetailTopbarProps {
            selected_id: selected_id_opt,
            selected_title: selected_title_opt,
            is_hidden,
            batch_pos,
            can_prev,
            can_next,
            in_compare,
            compare_cnt,
            locale,
        };

        v_flex()
            .id("video-detail-page")
            .test_support()
            .size_full()
            .bg(pal.bg_app)
            .child(Self::render_detail_topbar(
                &topbar_props,
                &mono_font,
                &pal,
                cx,
            ))
            .map(|root| match selected {
                None => root.child(
                    v_flex()
                        .flex_1()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap_2p5()
                        .p_8()
                        .child(
                            Icon::new(IconName::Radar)
                                .size(px(28.0))
                                .text_color(pal.text_muted),
                        )
                        .child(
                            div()
                                .max_w(px(480.0))
                                .text_size(scaled_f32(13.0, cx))
                                .text_color(pal.text_muted)
                                .text_center()
                                .child(inspector::empty_select_outlier(locale)),
                        ),
                ),
                Some(video) => {
                    let mats_arc_for_vid = active_materials
                        .as_ref()
                        .filter(|m| m.video_id == video.video_id);
                    let mats_for_vid = mats_arc_for_vid.map(std::sync::Arc::as_ref);
                    let forensics_for_vid = active_forensics
                        .as_deref()
                        .filter(|f| f.video_id == video.video_id);
                    let rt = InspectorRenderTheme {
                        locale,
                        has_api_key,
                        mono_font: mono_font.clone(),
                        pal: &pal,
                        scale,
                        r_ctrl,
                        r_card,
                    };

                    let snap = InspectorVideoSnapshot {
                        video_arc: &video,
                        video: &video,
                        materials_arc: mats_arc_for_vid,
                        materials: mats_for_vid,
                        forensics: forensics_for_vid,
                        comments_state: &comments_state,
                        transcript_state: &transcript_state,
                        forensics_state: &forensics_state,
                        materials_revision,
                    };

                    let active_tab_body = match self.active_tab {
                        InspectorTab::Math => self
                            .render_math_tab(&video, mats_for_vid, forensics_for_vid, &rt, cx)
                            .into_any_element(),
                        InspectorTab::HotComments => Self::render_hot_comments_tab(
                            &video,
                            &comments_state,
                            mats_for_vid,
                            &rt,
                            cx,
                        )
                        .into_any_element(),
                        InspectorTab::Script => {
                            self.render_script_tab(&snap, &rt, cx).into_any_element()
                        }
                        InspectorTab::Prompt => {
                            self.render_prompt_tab(&snap, &rt, cx).into_any_element()
                        }
                    };

                    let is_tabs_pinned = self.is_tab_bar_pinned();
                    let scroll_viewport_h = self.scroll_handle.bounds().size.height;
                    let tabs_h = self
                        .scroll_handle
                        .bounds_for_item(1)
                        .map_or(px(48.0), |b| b.size.height);
                    let body_min_h = (scroll_viewport_h - tabs_h).max(px(0.0));

                    root.child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(
                                v_flex()
                                    .id("inspector-tab-scroll-body")
                                    .test_support()
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll_handle)
                                    .child(
                                        div()
                                            .w_full()
                                            .max_w(DETAIL_MAX_WIDTH)
                                            .mx_auto()
                                            .px_6()
                                            .pt_5()
                                            .pb_3()
                                            .flex_shrink_0()
                                            .child(self.render_thumbnail_legibility_stage(
                                                &video,
                                                is_watched,
                                                study_status,
                                                &rt,
                                                cx,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .bg(pal.bg_app)
                                            .py_1p5()
                                            .flex_shrink_0()
                                            .child(
                                                div()
                                                    .w_full()
                                                    .max_w(DETAIL_MAX_WIDTH)
                                                    .mx_auto()
                                                    .px_6()
                                                    .child(self.render_tab_strip(
                                                        "inspector-tabs",
                                                        hot_tab_label.clone(),
                                                        locale,
                                                        &mono_font,
                                                        &pal,
                                                        cx,
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .max_w(DETAIL_MAX_WIDTH)
                                            .mx_auto()
                                            .px_6()
                                            .pt_2p5()
                                            .pb_10()
                                            .min_h(body_min_h)
                                            .flex_shrink_0()
                                            .child(active_tab_body),
                                    ),
                            )
                            .when(is_tabs_pinned, |el| {
                                el.child(
                                    div()
                                        .id("inspector-sticky-tabs-overlay")
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .right_0()
                                        .bg(pal.bg_app)
                                        .border_b_1()
                                        .border_color(pal.border)
                                        .py_1p5()
                                        .block_mouse_except_scroll()
                                        .child(
                                            div()
                                                .w_full()
                                                .max_w(DETAIL_MAX_WIDTH)
                                                .mx_auto()
                                                .px_6()
                                                .child(self.render_tab_strip(
                                                    "inspector-tabs-sticky",
                                                    hot_tab_label,
                                                    locale,
                                                    &mono_font,
                                                    &pal,
                                                    cx,
                                                )),
                                        )
                                        .test_support(),
                                )
                            })
                            .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical),
                    )
                }
            })
            .child(width_sensor)
    }
}
