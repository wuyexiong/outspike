use super::SwipeLibraryView;
use crate::dialogs::open_swipe_atom_dialog;
use crate::image_cache::BoundedImageCache;
use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius, pill_radius, scaled_f32,
    scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::NotificationType,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClipboardItem, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, SharedString, Styled as _, StyledImage as _,
    TestSupportExt as _, div, img, px, relative,
};
use outspike_core::{
    i18n::{
        Locale,
        tr::{common, swipe_notes},
    },
    models::{SwipeAtom, SwipeAtomKind},
    scoring::format_duration,
};
use outspike_storage::paths::thumb_file_path_in;
use std::path::{Path, PathBuf};

impl SwipeLibraryView {
    pub(super) fn render_swipe_atom_card(
        atom: SwipeAtom,
        thumb_dir: &Path,
        thumb_cache: &Entity<BoundedImageCache>,
        locale: Locale,
        mono_font: &SharedString,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);

        let kind_color = match atom.atom_kind {
            SwipeAtomKind::Hook => pal.hot,
            SwipeAtomKind::TitleFormula | SwipeAtomKind::PeakClip => pal.accent,
            SwipeAtomKind::ThumbnailFrame => pal.cyan,
        };
        let local_thumb: Option<PathBuf> = (atom.atom_kind == SwipeAtomKind::ThumbnailFrame)
            .then_some(atom.source_video_id.as_deref())
            .flatten()
            .and_then(|vid| thumb_file_path_in(thumb_dir, vid));

        let ts_range = match (atom.start_sec, atom.end_sec) {
            (Some(s), Some(e)) => Some(format!(
                "{} - {}",
                format_duration(s.max(0.0).floor() as u32),
                format_duration(e.max(0.0).ceil() as u32)
            )),
            (Some(s), None) => Some(format_duration(s.max(0.0).floor() as u32)),
            _ => None,
        };

        let copy_payload = Self::format_copy_payload(&atom, locale);
        let atom_for_edit = atom.clone();
        let id_for_del = atom.id.clone();
        let title_for_del = atom.title_or_template.clone();
        let src_vid_open = atom.source_video_id.clone();
        let card_cache = thumb_cache.clone();

        v_flex()
            .id(ElementId::Name(
                format!("swipe-atom-card-{}", atom.id).into(),
            ))
            .test_support()
            .w_full()
            .gap_2()
            .p_3p5()
            .rounded(r_card)
            .bg(pal.bg_card)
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
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(r_pill)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(kind_color)
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(10.2, cx))
                                    .font_bold()
                                    .text_color(kind_color)
                                    .child(atom.atom_kind.label(locale)),
                            )
                            .when_some(atom.outlier_multiplier, |el, mult| {
                                el.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(r_pill)
                                        .bg(pal.accent_soft)
                                        .font_family(mono_font.clone())
                                        .text_size(scaled_f32(10.2, cx))
                                        .font_bold()
                                        .text_color(pal.accent)
                                        .child(format!("{mult:.1}x")),
                                )
                            })
                            .when_some(ts_range, |el, rng| {
                                el.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(r_pill)
                                        .bg(pal.bg_elevated)
                                        .font_family(mono_font.clone())
                                        .text_size(scaled_f32(10.0, cx))
                                        .text_color(pal.cyan)
                                        .child(format!("[{rng}]")),
                                )
                            })
                            .when_some(atom.source_channel, |el, ch| {
                                el.child(
                                    div()
                                        .text_size(scaled_f32(10.8, cx))
                                        .text_color(pal.text_muted)
                                        .child(ch),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new(SharedString::from(format!(
                                    "btn-swipe-copy-{}",
                                    atom.id
                                )))
                                .outline()
                                .h(ctrl_h)
                                .px(px(9.0))
                                .icon(IconName::Copy)
                                .label(common::action_copy(locale))
                                .on_click(
                                    move |_, window, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_payload.clone(),
                                        ));
                                        window.push_notification(
                                            (
                                                NotificationType::Success,
                                                swipe_notes::toast_atom_copied(locale),
                                            ),
                                            cx,
                                        );
                                    },
                                ),
                            )
                            .when_some(src_vid_open, |el, vid| {
                                el.child(
                                    Button::new(SharedString::from(format!(
                                        "btn-swipe-source-{}",
                                        atom.id
                                    )))
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .icon(IconName::Play)
                                    .label(swipe_notes::btn_source_video(locale))
                                    .on_click(
                                        move |_, _, cx| {
                                            let target = vid.clone();
                                            GlobalStore::get(cx).update(cx, |s, cx| {
                                                let _ = s
                                                    .open_source_video_from_swipe_atom(&target, cx);
                                            });
                                        },
                                    ),
                                )
                            })
                            .child(
                                Button::new(SharedString::from(format!(
                                    "btn-swipe-edit-{}",
                                    atom.id
                                )))
                                .outline()
                                .h(ctrl_h)
                                .px(px(9.0))
                                .icon(IconName::Pencil)
                                .label(common::action_edit(locale))
                                .on_click(
                                    move |_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            let _ = open_swipe_atom_dialog(
                                                atom_for_edit.clone(),
                                                true,
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                ),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "btn-swipe-delete-{}",
                                    atom.id
                                )))
                                .ghost()
                                .h(ctrl_h)
                                .px(px(8.0))
                                .icon(IconName::Trash)
                                .on_click(cx.listener(
                                    move |_, _, window, cx| {
                                        Self::request_delete_atom_confirmation(
                                            id_for_del.clone(),
                                            &title_for_del,
                                            locale,
                                            window,
                                            cx,
                                        );
                                    },
                                )),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .when_some(local_thumb, |el, thumb_path| {
                        el.child(
                            div()
                                .w(px(160.0))
                                .h(px(90.0))
                                .flex_shrink_0()
                                .rounded(r_ctrl)
                                .overflow_hidden()
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .child(
                                    img(thumb_path)
                                        .image_cache(&card_cache)
                                        .id(ElementId::Name(
                                            format!("swipe-thumb-{}", atom.id).into(),
                                        ))
                                        .w_full()
                                        .h_full()
                                        .aspect_ratio(16.0 / 9.0)
                                        .rounded(r_ctrl)
                                        .object_fit(ObjectFit::Cover)
                                        .with_fallback(|| div().size_full().into_any_element())
                                        .test_support(),
                                ),
                        )
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_size(scaled_f32(13.2, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(atom.title_or_template),
                            )
                            .when(!atom.content_body.trim().is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(scaled_f32(12.0, cx))
                                        .line_height(relative(1.42))
                                        .text_color(pal.text_sec)
                                        .child(atom.content_body),
                                )
                            })
                            .when(!atom.takeaway_note.trim().is_empty(), |el| {
                                el.child(
                                    h_flex()
                                        .items_start()
                                        .gap_1p5()
                                        .px(px(8.0))
                                        .py(px(5.0))
                                        .rounded(r_ctrl)
                                        .bg(pal.bg_elevated)
                                        .border_1()
                                        .border_color(pal.border)
                                        .text_size(scaled_f32(11.4, cx))
                                        .text_color(pal.text)
                                        .child(
                                            Icon::new(IconName::Pencil)
                                                .size(px(11.5))
                                                .mt(px(2.5))
                                                .text_color(pal.accent),
                                        )
                                        .child(atom.takeaway_note),
                                )
                            })
                            .when(!atom.tags.is_empty(), |el| {
                                el.child(h_flex().flex_wrap().gap_1().children(
                                    atom.tags.into_iter().map(|t| {
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(r_pill)
                                            .bg(pal.bg_elevated)
                                            .border_1()
                                            .border_color(pal.border)
                                            .font_family(mono_font.clone())
                                            .text_size(scaled_f32(9.8, cx))
                                            .text_color(pal.text_sec)
                                            .child(format!("#{t}"))
                                    }),
                                ))
                            }),
                    ),
            )
            .into_any_element()
    }
}
