use super::{
    LegacyDualNameSnapshot, PackEditorFormView, PackFormInit, build_pack_lang_options,
    build_pack_max_subs_options, find_lang_row, find_max_subs_row,
};
use crate::states::GlobalStore;
use crate::theme::{FORM_CONTROL_HEIGHT, scaled_px};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    IndexPath, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    h_flex,
    input::{InputState, TextareaState},
    notification::NotificationType,
    select::SelectState,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, Window, px,
};
use outspike_core::{i18n::tr, models::NichePack, niche_presets::CURATED_PACK_ICONS};
use std::cell::Cell;

/// Opens the Dual-Track Niche Pack Editor modal while strictly enforcing `BC-07`:
/// - `editing_pack = None`: creates a brand-new custom Niche Pack (`is_pinned = true` by default).
/// - `editing_pack = Some(pack)` with `!pack.is_builtin`: edits the existing custom Niche Pack in place.
/// - `editing_pack = Some(pack)` with `pack.is_builtin`: edits the built-in Niche Pack's dual-track seeds & pin in place.
pub fn open_pack_editor_dialog(editing_pack: Option<NichePack>, window: &mut Window, cx: &mut App) {
    let _ = open_pack_editor_dialog_with_handle(editing_pack, window, cx);
}

/// Opens the Dual-Track Niche Pack Editor pre-filled as a cloned new custom pack from `template_pack`.
pub fn open_clone_pack_editor_dialog(template_pack: NichePack, window: &mut Window, cx: &mut App) {
    let _ = open_clone_pack_editor_dialog_with_handle(template_pack, window, cx);
}

pub fn open_pack_editor_dialog_with_handle(
    editing_pack: Option<NichePack>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PackEditorFormView> {
    open_pack_editor_internal(editing_pack, false, window, cx)
}

pub fn open_clone_pack_editor_dialog_with_handle(
    template_pack: NichePack,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PackEditorFormView> {
    open_pack_editor_internal(Some(template_pack), true, window, cx)
}

#[expect(
    clippy::too_many_lines,
    reason = "BC-07 requires constructing all InputState/TextareaState/SelectState entities and wiring open_dialog footer actions in one lexical setup scope."
)]
fn open_pack_editor_internal(
    editing_pack: Option<NichePack>,
    force_clone_as_custom: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PackEditorFormView> {
    let locale = cx.global::<GlobalStore>().read(cx).locale;
    let is_editing_builtin =
        !force_clone_as_custom && editing_pack.as_ref().is_some_and(|p| p.is_builtin);
    let editing_existing_id: Option<String> = if force_clone_as_custom {
        None
    } else {
        editing_pack.as_ref().map(|p| p.id.clone())
    };
    let builtin_source_for_clone = editing_pack.clone();

    let (
        init_name,
        legacy_names,
        init_icon,
        init_queries,
        init_disabled,
        init_fresh_queries,
        init_disabled_fresh,
        init_lang,
        init_max_subs,
        init_pinned,
    ) = if let Some(pack) = editing_pack {
        let base_display = pack.display_name(locale).to_owned();
        let (displayed, legacy_snap) = if force_clone_as_custom {
            (tr::dialogs::pack_clone_suffix(locale, &base_display), None)
        } else {
            let snap =
                (pack.name_en.trim() != pack.name_zh.trim()).then(|| LegacyDualNameSnapshot {
                    initial_displayed: base_display.clone(),
                    name_en: pack.name_en.clone(),
                    name_zh: pack.name_zh.clone(),
                });
            (base_display, snap)
        };
        let icon = if CURATED_PACK_ICONS.contains(&pack.icon.as_str()) {
            SharedString::from(pack.icon)
        } else {
            SharedString::new_static("Camera")
        };
        let pinned = if force_clone_as_custom {
            true
        } else {
            pack.is_pinned
        };
        (
            displayed,
            legacy_snap,
            icon,
            pack.queries.join("\n"),
            pack.disabled_queries,
            pack.fresh_queries.join("\n"),
            pack.disabled_fresh_queries,
            pack.default_lang,
            pack.default_max_subs,
            pinned,
        )
    } else {
        (
            String::new(),
            None,
            SharedString::new_static("Camera"),
            String::new(),
            Vec::new(),
            String::new(),
            Vec::new(),
            "en".to_owned(),
            50_000_u64,
            true,
        )
    };

    // 1. CRITICAL BC-07 CONTRACT: Pre-create ALL stateful UI entities BEFORE window.open_dialog!
    let name_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(init_name.clone())
            .placeholder(tr::dialogs::pack_name_placeholder(locale))
    });
    let queries_input = cx.new(|cx| {
        TextareaState::new(window, cx)
            .rows(4)
            .default_value(init_queries)
            .placeholder(tr::dialogs::pack_queries_placeholder(locale))
    });
    let fresh_queries_input = cx.new(|cx| {
        TextareaState::new(window, cx)
            .rows(4)
            .default_value(init_fresh_queries)
            .placeholder(tr::dialogs::pack_fresh_queries_placeholder(locale))
    });

    let lang_opts = build_pack_lang_options();
    let lang_row = find_lang_row(&lang_opts, &init_lang);
    let lang_select = cx.new(|cx| {
        SelectState::new(
            lang_opts,
            Some(IndexPath::default().row(lang_row)),
            window,
            cx,
        )
    });

    let subs_opts = build_pack_max_subs_options();
    let subs_row = find_max_subs_row(&subs_opts, init_max_subs);
    let max_subs_select = cx.new(|cx| {
        SelectState::new(
            subs_opts,
            Some(IndexPath::default().row(subs_row)),
            window,
            cx,
        )
    });

    let show_starter_templates = editing_existing_id.is_none();
    let form_view = cx.new(|cx| {
        PackEditorFormView::new(
            locale,
            PackFormInit {
                editing_existing_id: editing_existing_id.clone(),
                is_editing_builtin,
                legacy_names,
                show_starter_templates,
                initial_icon: init_icon,
                is_pinned: init_pinned,
                disabled_queries: init_disabled,
                disabled_fresh_queries: init_disabled_fresh,
            },
            name_input.clone(),
            queries_input.clone(),
            fresh_queries_input.clone(),
            lang_select,
            max_subs_select,
            window,
            cx,
        )
    });

    let initial_focus = Cell::new(true);
    let dialog_form_handle = form_view.clone();
    let builtin_title_name = init_name;

    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            if is_editing_builtin {
                queries_input.focus_handle(cx).focus(window, cx);
            } else {
                name_input.focus_handle(cx).focus(window, cx);
            }
        }

        let title_str: SharedString = if is_editing_builtin {
            tr::dialogs::pack_dialog_title_edit_builtin(locale, &builtin_title_name).into()
        } else if editing_existing_id.is_some() {
            tr::dialogs::pack_dialog_title_edit_custom(locale).into()
        } else {
            tr::dialogs::pack_dialog_title_new(locale).into()
        };

        let form_for_save = dialog_form_handle.clone();
        let existing_for_save = editing_existing_id.clone();
        let existing_for_left = editing_existing_id.clone();
        let form_for_restore = dialog_form_handle.clone();
        let clone_src = builtin_source_for_clone.clone();
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);

        let left_action = if is_editing_builtin {
            let restore_id = existing_for_left.unwrap_or_default();
            h_flex()
                .items_center()
                .gap_1p5()
                .child(
                    Button::new("btn-restore-single-builtin")
                        .outline()
                        .h(ctrl_h)
                        .icon(IconName::RotateCw)
                        .label(tr::dialogs::pack_btn_reset_this_builtin(locale))
                        .on_click(move |_, window, cx| {
                            let restored_opt = GlobalStore::get(cx).update(cx, |store, cx| {
                                store.restore_single_builtin_pack(&restore_id, cx)
                            });
                            if let Some(restored) = restored_opt {
                                let toast = tr::dialogs::pack_toast_builtin_restored(
                                    locale,
                                    restored.display_name(locale),
                                );
                                form_for_restore.update(cx, |form, cx| {
                                    form.sync_from_pack(&restored, window, cx);
                                });
                                window.push_notification((NotificationType::Success, toast), cx);
                            }
                        }),
                )
                .when_some(clone_src, |el, src_pack| {
                    el.child(
                        Button::new("btn-clone-builtin-as-custom")
                            .ghost()
                            .h(ctrl_h)
                            .icon(IconName::Copy)
                            .label(tr::dialogs::pack_btn_clone_custom(locale))
                            .on_click(move |_, window, cx| {
                                let next_src = src_pack.clone();
                                window.close_dialog(cx);
                                open_clone_pack_editor_dialog(next_src, window, cx);
                            }),
                    )
                })
                .into_any_element()
        } else if let Some(del_id) = existing_for_left {
            Button::new("btn-delete-custom-pack")
                .outline()
                .h(ctrl_h)
                .icon(IconName::Trash)
                .label(tr::sidebar::action_delete_pack(locale))
                .on_click(move |_, window, cx| {
                    let res = GlobalStore::get(cx)
                        .update(cx, |store, cx| store.delete_custom_niche_pack(&del_id, cx));
                    if let Err(err_msg) = res {
                        window.push_notification((NotificationType::Warning, err_msg), cx);
                    } else {
                        window.close_dialog(cx);
                    }
                })
                .into_any_element()
        } else {
            Button::new("btn-reset-builtin-packs")
                .ghost()
                .h(ctrl_h)
                .icon(IconName::RotateCw)
                .label(tr::dialogs::pack_btn_reset_builtins(locale))
                .on_click(move |_, _window, cx| {
                    GlobalStore::get(cx).update(cx, |store, cx| {
                        store.reset_builtin_packs(cx);
                    });
                })
                .into_any_element()
        };

        dialog
            .title(title_str)
            .w(px(760.0))
            .overlay_closable(true)
            .child(dialog_form_handle.clone())
            .footer(
                DialogFooter::new().w_full().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(left_action)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("cancel-pack-editor")
                                        .outline()
                                        .h(ctrl_h)
                                        .label(tr::common::action_cancel(locale))
                                        .on_click(|_, window, cx| {
                                            window.close_dialog(cx);
                                        }),
                                )
                                .child(
                                    Button::new("save-pack-editor")
                                        .primary()
                                        .h(ctrl_h)
                                        .icon(IconName::Check)
                                        .label(tr::dialogs::pack_btn_save(locale))
                                        .on_click(move |_, window, cx| {
                                            let draft = form_for_save
                                                .read(cx)
                                                .build_draft(existing_for_save.as_deref(), cx);
                                            let save_res =
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    if is_editing_builtin {
                                                        store.save_builtin_niche_pack_seeds(
                                                            &draft, cx,
                                                        )
                                                    } else {
                                                        store.save_custom_niche_pack(
                                                            draft,
                                                            existing_for_save.as_deref(),
                                                            cx,
                                                        )
                                                    }
                                                });
                                            match save_res {
                                                Ok(saved) => {
                                                    let toast = if is_editing_builtin {
                                                        tr::dialogs::pack_toast_builtin_saved(
                                                            locale,
                                                            saved.display_name(locale),
                                                            saved.enabled_query_count(),
                                                            saved.queries.len(),
                                                            saved.enabled_fresh_query_count(),
                                                            saved.fresh_queries.len(),
                                                        )
                                                    } else {
                                                        tr::dialogs::pack_toast_saved(
                                                            locale,
                                                            saved.display_name(locale),
                                                            saved.enabled_query_count(),
                                                            saved.queries.len(),
                                                        )
                                                    };
                                                    window.push_notification(
                                                        (NotificationType::Success, toast),
                                                        cx,
                                                    );
                                                    window.close_dialog(cx);
                                                }
                                                Err(err_msg) => {
                                                    form_for_save.update(cx, |form, cx| {
                                                        form.set_validation_error(
                                                            err_msg.clone(),
                                                            cx,
                                                        );
                                                    });
                                                    window.push_notification(
                                                        (NotificationType::Warning, err_msg),
                                                        cx,
                                                    );
                                                }
                                            }
                                        }),
                                ),
                        ),
                ),
            )
    });

    form_view
}
