use super::InspectorView;
use super::render_shell::InspectorRenderTheme;
use crate::dialogs::open_swipe_atom_dialog;
use crate::states::GlobalStore;
use crate::theme::{FILTER_CONTROL_HEIGHT, fixed_height_input};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Selectable as _, Sizable as _, StyledExt as _, WindowExt as _,
    button::Button,
    h_flex,
    input::{Input, Textarea},
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, ElementId, Focusable as _, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div, px,
};
use outspike_core::{
    i18n::tr::inspector,
    models::{StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, VideoOutlier},
    scoring::format_duration,
};
use std::sync::Arc;

fn slugify_tag_id(tag: &str, ix: usize) -> String {
    let slug: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if slug.trim_matches('_').is_empty() {
        format!("cjk_{ix}")
    } else {
        format!("{slug}_{ix}")
    }
}

impl InspectorView {
    /// Upgraded Hero bottom panel (`Capabilities #3a & #4`):
    /// - 3-state workflow status pills (`ToStudy / Adaptable / Produced`)
    /// - Multi-line auto-grow `TextareaState` (`2..5` lines)
    /// - Custom `#tags` capsule bar (`video_study_notes.tags_json`) with inline `#tag` input & `x` removal
    /// - `Clipped (N)` live echo badge & expandable inline shelf for editing/removing clipped `SwipeAtom`s
    pub(super) fn render_study_note_panel(
        &self,
        video: &Arc<VideoOutlier>,
        study_status: StudyWorkflowStatus,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let (note_tags, clipped_atoms): (Vec<String>, Vec<SwipeAtom>) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let tags = store
                .study_note_for(&video.video_id)
                .map_or_else(Vec::new, |n| n.tags.clone());
            let atoms = store
                .swipe_atoms
                .iter()
                .filter(|a| a.source_video_id.as_deref() == Some(video.video_id.as_str()))
                .cloned()
                .collect();
            (tags, atoms)
        };
        let clipped_cnt = clipped_atoms.len();
        let ctrl_h = rt.sp(px(26.0));
        let tag_input_h = rt.sp(FILTER_CONTROL_HEIGHT);

        v_flex()
            .id("inspector-study-note-strip")
            .test_support()
            .w_full()
            .gap_2p5()
            .px(px(14.0))
            .py(px(12.0))
            .rounded(rt.r_box(10.0))
            .bg(pal.bg_app)
            .border_1()
            .border_color(pal.border)
            .child(
                // Row 1: Workflow Status Pills + Clipped (N) Echo Badge + "+ New Clip" Menu + "Save Note"
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_size(rt.fs(12.0))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(Icon::new(IconName::Pencil).size(px(12.5)))
                                    .child(inspector::study_note_tags_title(locale)),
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
                                        .px(px(9.0))
                                        .py(px(3.0))
                                        .rounded(rt.r_pill(5.0))
                                        .bg(bg_col)
                                        .border_1()
                                        .border_color(border_col)
                                        .cursor_pointer()
                                        .text_size(rt.fs(11.0))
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
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-toggle-clipped-drawer")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .selected(self.clipped_drawer_open || clipped_cnt > 0)
                                    .icon(IconName::Scissors)
                                    .label(inspector::btn_clipped_from_video(locale, clipped_cnt))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clipped_drawer_open = !this.clipped_drawer_open;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-insp-clip-atom")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .label(inspector::btn_new_clip(locale))
                                    .tooltip(inspector::clip_menu_tooltip(locale))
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
                            )
                            .child(
                                Button::new("btn-save-study-note")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .icon(IconName::Check)
                                    .label(inspector::btn_save_note(locale))
                                    .tooltip(inspector::save_study_note_tooltip(locale))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.commit_study_note(None, true, cx);
                                        if this
                                            .study_note_textarea
                                            .focus_handle(cx)
                                            .is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                // Row 2: Multi-line Auto-Grow Study Note Textarea (2..5 lines)
                div()
                    .id("inspector-study-note-box")
                    .test_support()
                    .w_full()
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        if this.study_note_textarea.focus_handle(cx).is_focused(window) {
                            this.commit_study_note(None, false, cx);
                            window.blur(cx);
                        }
                    }))
                    .child(
                        Textarea::new(&self.study_note_textarea)
                            .accessibility_id("inspector-study-note-input")
                            .bg(pal.bg_card)
                            .text_size(rt.fs(12.6)),
                    ),
            )
            .child(
                // Row 3: Custom #Tags Bar (`video_study_notes.tags_json`) + Inline Tag Input
                h_flex()
                    .id("inspector-study-tags-bar")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .children(note_tags.into_iter().enumerate().map(|(ix, tag)| {
                                let slug = slugify_tag_id(&tag, ix);
                                let vid_for_rm = Arc::clone(video);
                                let tag_for_rm = tag.clone();
                                h_flex()
                                    .id(ElementId::Name(format!("study-note-tag-{slug}").into()))
                                    .test_support()
                                    .items_center()
                                    .gap_1()
                                    .px(px(8.0))
                                    .py(px(2.5))
                                    .rounded(rt.r_pill(5.0))
                                    .bg(pal.accent_soft)
                                    .border_1()
                                    .border_color(pal.accent)
                                    .text_size(rt.fs(11.4))
                                    .font_semibold()
                                    .text_color(pal.accent)
                                    .child(format!("#{tag}"))
                                    .child(
                                        div()
                                            .id(ElementId::Name(
                                                format!("rm-study-note-tag-{slug}").into(),
                                            ))
                                            .test_support()
                                            .px(px(3.0))
                                            .cursor_pointer()
                                            .font_bold()
                                            .hover(|h| h.text_color(pal.hot))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                let target = Arc::clone(&vid_for_rm);
                                                let rm = tag_for_rm.clone();
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.remove_study_note_tag(&target, &rm, cx);
                                                });
                                            })
                                            .child("x"),
                                    )
                            }))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id("inspector-study-tag-box")
                                            .w(px(148.0))
                                            .h(tag_input_h)
                                            .on_mouse_down_out(cx.listener(
                                                |this, _, window, cx| {
                                                    if this
                                                        .tag_input
                                                        .focus_handle(cx)
                                                        .is_focused(window)
                                                    {
                                                        window.blur(cx);
                                                    }
                                                },
                                            ))
                                            .child(fixed_height_input(
                                                Input::new(&self.tag_input)
                                                    .id("inspector-study-tag-input")
                                                    .cleanable(true),
                                                tag_input_h,
                                            )),
                                    )
                                    .child(
                                        Button::new("btn-add-study-tag")
                                            .outline()
                                            .h(tag_input_h)
                                            .px(px(8.5))
                                            .label(inspector::btn_add_tag(locale))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.commit_new_study_tag(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.8))
                            .text_color(pal.text_muted)
                            .child(inspector::study_note_sync_hint(locale)),
                    ),
            )
            .when(self.clipped_drawer_open, |el| {
                // Row 4: Expandable Clipped Atoms Echo Drawer (Capability #3a)
                el.child(
                    v_flex()
                        .id("inspector-clipped-atoms-drawer")
                        .test_support()
                        .w_full()
                        .gap_1p5()
                        .pt_2()
                        .border_t_1()
                        .border_color(pal.border)
                        .child(
                            div()
                                .text_size(rt.fs(11.4))
                                .font_bold()
                                .text_color(pal.text_sec)
                                .child(inspector::clipped_drawer_heading(locale)),
                        )
                        .child(if clipped_atoms.is_empty() {
                            div()
                                .py_1p5()
                                .text_size(rt.fs(11.4))
                                .text_color(pal.text_muted)
                                .child(inspector::clipped_drawer_empty(locale))
                                .into_any_element()
                        } else {
                            v_flex()
                                .w_full()
                                .gap_1p5()
                                .children(clipped_atoms.into_iter().map(|atom| {
                                    let atom_id = atom.id.clone();
                                    let atom_for_edit = atom.clone();
                                    let id_for_rm = atom.id.clone();
                                    let ts_badge = match (atom.start_sec, atom.end_sec) {
                                        (Some(s), Some(e)) => Some(format!(
                                            "[{} - {}]",
                                            format_duration(s.max(0.0).floor() as u32),
                                            format_duration(e.max(0.0).ceil() as u32)
                                        )),
                                        (Some(s), None) => Some(format!(
                                            "[{}]",
                                            format_duration(s.max(0.0).floor() as u32)
                                        )),
                                        _ => None,
                                    };

                                    h_flex()
                                        .id(ElementId::Name(
                                            format!("clipped-echo-row-{atom_id}").into(),
                                        ))
                                        .test_support()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_2p5()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(rt.r_box(6.0))
                                        .bg(pal.bg_card)
                                        .border_1()
                                        .border_color(pal.border)
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(rt.r_pill(4.0))
                                                        .bg(pal.bg_elevated)
                                                        .border_1()
                                                        .border_color(pal.cyan)
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(10.0))
                                                        .font_bold()
                                                        .text_color(pal.cyan)
                                                        .child(atom.atom_kind.label(locale)),
                                                )
                                                .when_some(ts_badge, |row, ts| {
                                                    row.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(10.5))
                                                            .text_color(pal.text_sec)
                                                            .child(ts),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .truncate()
                                                        .text_size(rt.fs(12.0))
                                                        .text_color(pal.text)
                                                        .child(atom.title_or_template),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .flex_shrink_0()
                                                .items_center()
                                                .gap_1p5()
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "btn-edit-clipped-{atom_id}"
                                                    )))
                                                    .outline()
                                                    .xsmall()
                                                    .label(inspector::btn_edit_atom(locale))
                                                    .on_click(move |_, window, cx| {
                                                        if !window.has_active_dialog(cx) {
                                                            let _ = open_swipe_atom_dialog(
                                                                atom_for_edit.clone(),
                                                                true,
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                    }),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "btn-remove-clipped-{atom_id}"
                                                    )))
                                                    .outline()
                                                    .xsmall()
                                                    .label(inspector::btn_remove_atom(locale))
                                                    .on_click(move |_, _, cx| {
                                                        let del_id = id_for_rm.clone();
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.delete_swipe_atom_by_id(
                                                                    &del_id, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                                ),
                                        )
                                }))
                                .into_any_element()
                        }),
                )
            })
    }
}
