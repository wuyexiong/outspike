use super::{InspectorTab, InspectorView};
use crate::actions::ToggleInspector;
use crate::states::{CommentsLoadState, ForensicsLoadState, GlobalStore, TranscriptLoadState};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, PANEL_HEADER_HEIGHT, card_radius, control_radius,
    scaled_f32, scaled_px, ui_scale_factor,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
    px,
};
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD},
    models::{StudyWorkflowStatus, TeardownMaterials, VideoOutlier},
    retention::VideoForensicsExt,
};

pub(super) struct InspectorVideoSnapshot<'a> {
    pub(super) video: &'a VideoOutlier,
    pub(super) materials: Option<&'a TeardownMaterials>,
    pub(super) forensics: Option<&'a VideoForensicsExt>,
    pub(super) comments_state: &'a CommentsLoadState,
    pub(super) transcript_state: &'a TranscriptLoadState,
    pub(super) forensics_state: &'a ForensicsLoadState,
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

impl InspectorView {
    fn render_tab_strip(
        &self,
        tab_bar_id: &'static str,
        hot_tab_label: SharedString,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = locale.strings();
        div()
            .w_full()
            .flex_shrink_0()
            .px_2()
            .bg(pal.bg_sidebar)
            .border_b_1()
            .border_color(pal.border)
            .child(
                TabBar::new(tab_bar_id)
                    .w_full()
                    .underline()
                    .small()
                    .last_empty_space(div())
                    .selected_index(self.active_tab.index())
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        this.switch_tab(InspectorTab::from_index(*ix), window, cx);
                    }))
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::ChartColumn)
                            .label(s.tab_outlier_math),
                    )
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::MessageSquare)
                            .label(hot_tab_label),
                    )
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::FileText)
                            .label(s.tab_transcript),
                    )
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::Terminal)
                            .label(s.tab_prompt_studio),
                    ),
            )
    }
}

impl Render for InspectorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            study_status,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let sel = store.selected_video.clone();
            let watched = sel
                .as_ref()
                .is_some_and(|v| store.is_channel_watched(&v.channel_id));
            let st = sel.as_ref().map_or(StudyWorkflowStatus::ToStudy, |v| {
                store.workflow_status_for(&v.video_id)
            });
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
                st,
            )
        };
        let s = locale.strings();

        let hot_tab_label: SharedString = match &comments_state {
            CommentsLoadState::Loaded { .. } => {
                let cnt = active_materials.as_ref().map_or(0, |m| m.comments.len());
                match locale {
                    Locale::En => format!("Hot ({cnt})").into(),
                    Locale::ZhCn => format!("热评({cnt})").into(),
                }
            }
            _ => s.tab_hot_comments.into(),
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

        v_flex()
            .id("right-inspector-pane")
            .test_support()
            .size_full()
            .bg(pal.bg_panel)
            .border_l_1()
            .border_color(pal.border)
            .child(
                // Fixed Inspector Header (scales with UiScale)
                h_flex()
                    .w_full()
                    .h(scaled_px(PANEL_HEADER_HEIGHT, cx))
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
                            .text_size(scaled_f32(11.0, cx))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::ChartColumn).size(px(13.5)))
                            .child(s.inspector_title),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .when(selected.is_some(), |el| {
                                el.child(
                                    Button::new("btn-insp-dossier-menu")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Database)
                                        .label(locale.pick("Dossier", "素材档案"))
                                        .tooltip(locale.pick(
                                            "Copy or export tool-agnostic Source Dossier (MD / JSON, 0 quota)",
                                            "一键复制或导出工具无关原始素材档案（MD / JSON，0 额外配额）",
                                        ))
                                        .dropdown_menu_with_anchor(
                                            gpui_kit::Anchor::TopRight,
                                            move |menu, _window, _cx| {
                                                menu.item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Copy Source Dossier (.md)",
                                                        "复制原始素材档案 (Markdown)",
                                                    ))
                                                    .icon(IconName::Copy)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.copy_selected_source_dossier(
                                                                    false, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                                )
                                                .item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Copy Source Dossier (.json)",
                                                        "复制原始素材档案 (JSON)",
                                                    ))
                                                    .icon(IconName::Code)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.copy_selected_source_dossier(
                                                                    true, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                                )
                                                .item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Export Source Dossier (.md)",
                                                        "导出原始素材档案 (.md)",
                                                    ))
                                                    .icon(IconName::Download)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .export_selected_source_dossier(
                                                                        false, cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                                )
                                                .item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Export Source Dossier (.json)",
                                                        "导出原始素材档案 (.json)",
                                                    ))
                                                    .icon(IconName::FileText)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .export_selected_source_dossier(
                                                                        true, cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                                )
                                            },
                                        ),
                                )
                            })
                            .child(
                                Button::new("btn-close-inspector")
                                    .ghost()
                                    .size(scaled_px(FILTER_CONTROL_HEIGHT, cx))
                                    .icon(IconName::PanelRight)
                                    .tooltip(format!(
                                        "{} ({PRIMARY_MOD}+I)",
                                        locale.pick("Hide Teardown Inspector", "收起拆解工作台")
                                    ))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(ToggleInspector), cx);
                                    }),
                            ),
                    ),
            )
            .map(|root| match selected {
                None => root.child(
                    v_flex()
                        .flex_1()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap_2p5()
                        .p_6()
                        .child(
                            Icon::new(IconName::Radar)
                                .size(px(26.0))
                                .text_color(pal.text_muted),
                        )
                        .child(
                            div()
                                .text_size(scaled_f32(12.5, cx))
                                .text_color(pal.text_muted)
                                .text_center()
                                .child(locale.pick(
                                    "Select any outlier card in the center wall to open the 4-Tab Forensic Teardown Studio.",
                                    "点击中栏任意爆款卡片，即可在此唤醒 4 大法医拆解工作台（异常数据图谱 / 热评 Top 20 / 黄金钩子逐字稿 / AI 拆解指令）。",
                                )),
                        ),
                ),
                Some(video) => {
                    let mats_for_vid = active_materials
                        .as_deref()
                        .filter(|m| m.video_id == video.video_id);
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
                        video: &video,
                        materials: mats_for_vid,
                        forensics: forensics_for_vid,
                        comments_state: &comments_state,
                        transcript_state: &transcript_state,
                        forensics_state: &forensics_state,
                    };

                    let active_tab_body = match self.active_tab {
                        InspectorTab::Math => Self::render_math_tab(
                            &video,
                            mats_for_vid,
                            forensics_for_vid,
                            &rt,
                            cx,
                        )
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
                        .map_or(px(36.0), |b| b.size.height);
                    let body_min_h = (scroll_viewport_h - tabs_h).max(px(0.0));

                    root.child(
                        // Unified Mobile-Style Upward Scroll Stage + Sticky 4-Tab Bar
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
                                    .child(self.render_thumbnail_legibility_stage(
                                        &video,
                                        is_watched,
                                        study_status,
                                        &rt,
                                        cx,
                                    ))
                                    .child(self.render_tab_strip(
                                        "inspector-tabs",
                                        hot_tab_label.clone(),
                                        locale,
                                        &pal,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .w_full()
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
                                        .block_mouse_except_scroll()
                                        .child(self.render_tab_strip(
                                            "inspector-tabs-sticky",
                                            hot_tab_label,
                                            locale,
                                            &pal,
                                            cx,
                                        ))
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
