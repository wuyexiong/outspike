use crate::components::DialogErrorBanner;
use crate::platform::app_icon::{commit_app_icon, preview_dock_icon};
use crate::states::{GlobalStore, StoreEvent};
use crate::theme::{
    FORM_CONTROL_HEIGHT, LocalizedOption, OutspikePalette, build_theme_card_catalog,
    control_radius, scaled_f32, scaled_px, ui_scale_factor,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, IndexPath, StyledExt, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    h_flex,
    input::{InputEvent, InputState},
    notification::NotificationType,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    select::{SelectEvent, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div, px,
};
use outspike_core::i18n::{Locale, tr};
use outspike_storage::{
    paths::AppPaths,
    secrets::{
        delete_youtube_api_key_with_paths, is_env_youtube_api_key_active,
        write_youtube_api_key_with_paths,
    },
    settings::AppSettings,
};
use std::cell::Cell;
use std::rc::Rc;

use super::{
    PingUiState, SettingsFormView, SettingsSection, ThemeFilter, api_key_placeholder,
    build_settings_locale_options, find_settings_locale_row, my_channel_placeholder,
    proxy_placeholder, theme_search_placeholder,
};

type RollbackCallback = Rc<dyn Fn(&mut Window, &mut App)>;

impl SettingsFormView {
    #[expect(
        clippy::too_many_arguments,
        reason = "BC-07 requires pre-creating all InputState entities outside open_dialog."
    )]
    pub(super) fn new(
        paths: AppPaths,
        initial_settings: AppSettings,
        icon_previewed: Rc<Cell<bool>>,
        api_key_input: Entity<InputState>,
        proxy_input: Entity<InputState>,
        my_channel_input: Entity<InputState>,
        theme_search_input: Entity<InputState>,
        locale_select: Entity<SelectState<Vec<LocalizedOption<Option<Locale>>>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_isolated_key_file = paths.uses_local_secret_file();
        let db_display_path: SharedString = paths.sqlite_db_path().display().to_string().into();
        let locale = initial_settings.locale;
        let theme_catalog = build_theme_card_catalog(cx);
        let store_entity = cx.global::<GlobalStore>().entity();

        let mut subscriptions = Vec::with_capacity(3);
        subscriptions.push(cx.subscribe_in(
            &api_key_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) && this.save_error.is_some() {
                    this.save_error = None;
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &theme_search_input,
            window,
            |_this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &locale_select,
            window,
            |this, _, event: &SelectEvent<Vec<LocalizedOption<Option<Locale>>>>, window, cx| {
                if let SelectEvent::Confirm(Some(choice)) = event {
                    this.set_locale_choice_preview(*choice, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, store, event: &StoreEvent, window, cx| match event {
                StoreEvent::LocaleChanged(next_locale) => {
                    let follow_sys = store.read(cx).settings.follow_system_locale;
                    this.draft.follow_system_locale = follow_sys;
                    let choice = (!follow_sys).then_some(*next_locale);
                    this.locale_select.update(cx, |sel, cx| {
                        sel.set_selected_value(&choice, window, cx);
                    });
                    this.apply_locale_to_inputs(*next_locale, window, cx);
                    cx.notify();
                }
                StoreEvent::OutliersUpdated => {
                    cx.notify();
                }
                _ => {}
            },
        ));

        let mut view = Self {
            paths,
            locale,
            active_section: SettingsSection::General,
            draft: initial_settings,
            icon_previewed,
            theme_filter: ThemeFilter::All,
            theme_catalog,
            api_key_input,
            proxy_input,
            my_channel_input,
            theme_search_input,
            locale_select,
            content_scroll_handle: ScrollHandle::new(),
            secret_hydrated: false,
            hydrated_key_value: None,
            had_stored_key: false,
            env_key_active: is_env_youtube_api_key_active(),
            is_isolated_key_file,
            save_error: None,
            ping_state: PingUiState::Idle,
            cache_bytes: 0,
            db_display_path,
            clearing_cache: false,
            _subscriptions: subscriptions,
        };
        view.hydrate_secret_and_cache_size(window, cx);
        view
    }

    pub(super) fn preview_draft_in_memory(&self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft.clone();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.preview_settings_in_memory(draft, Some(window), cx);
        });
    }

    fn set_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.active_section != section {
            self.active_section = section;
            self.content_scroll_handle
                .set_offset(gpui_kit::point(px(0.0), px(0.0)));
            cx.notify();
        }
    }
}

impl Render for SettingsFormView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let locale = self.locale;
        let r_ctrl = control_radius(cx);
        let scale = ui_scale_factor(cx);
        let chrome_reserve = px((188.0 * scale).round());
        let body_h = (window.viewport_size().height - chrome_reserve).clamp(px(260.0), px(420.0));
        let nav_item_h = scaled_px(px(34.0), cx);

        let is_general = self.active_section == SettingsSection::General;
        let is_appearance = self.active_section == SettingsSection::Appearance;

        v_flex()
            .w_full()
            .gap_2()
            .when_some(self.save_error.clone(), |el, err_msg| {
                el.child(DialogErrorBanner::new(err_msg).id("settings-save-error"))
            })
            .child(
                h_flex()
                    .id("settings-workbench-body")
                    .w_full()
                    .h(body_h)
                    .gap_3()
                    .child(
                        // Left 184px vertical section navigation rail
                        v_flex()
                            .w(px(184.0))
                            .h_full()
                            .flex_shrink_0()
                            .pr_3()
                            .gap_1()
                            .border_r_1()
                            .border_color(pal.border)
                            .child(
                                h_flex()
                                    .id("settings-nav-general")
                                    .test_support()
                                    .w_full()
                                    .h(nav_item_h)
                                    .px_2p5()
                                    .gap_2()
                                    .items_center()
                                    .rounded(r_ctrl)
                                    .cursor_pointer()
                                    .bg(if is_general {
                                        pal.accent_soft
                                    } else {
                                        pal.bg_panel.opacity(0.0)
                                    })
                                    .text_color(if is_general { pal.text } else { pal.text_sec })
                                    .text_size(scaled_f32(12.5, cx))
                                    .when(is_general, StyledExt::font_semibold)
                                    .hover(|el| el.bg(pal.bg_elevated).text_color(pal.text))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_section(SettingsSection::General, cx);
                                    }))
                                    .child(Icon::new(IconName::SlidersHorizontal).size(px(15.0)))
                                    .child(
                                        div()
                                            .truncate()
                                            .child(tr::dialogs::settings_nav_general(locale)),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .id("settings-nav-appearance")
                                    .test_support()
                                    .w_full()
                                    .h(nav_item_h)
                                    .px_2p5()
                                    .gap_2()
                                    .items_center()
                                    .rounded(r_ctrl)
                                    .cursor_pointer()
                                    .bg(if is_appearance {
                                        pal.accent_soft
                                    } else {
                                        pal.bg_panel.opacity(0.0)
                                    })
                                    .text_color(if is_appearance {
                                        pal.text
                                    } else {
                                        pal.text_sec
                                    })
                                    .text_size(scaled_f32(12.5, cx))
                                    .when(is_appearance, StyledExt::font_semibold)
                                    .hover(|el| el.bg(pal.bg_elevated).text_color(pal.text))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_section(SettingsSection::Appearance, cx);
                                    }))
                                    .child(Icon::new(IconName::Palette).size(px(15.0)))
                                    .child(
                                        div()
                                            .truncate()
                                            .child(tr::dialogs::settings_nav_appearance(locale)),
                                    ),
                            ),
                    )
                    .child(
                        // Right scrollable section body
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                div()
                                    .id("settings-section-scroll")
                                    .test_support()
                                    .size_full()
                                    .pr_2()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.content_scroll_handle)
                                    .child(match self.active_section {
                                        SettingsSection::General => self
                                            .render_general_page(&pal, mono_font, cx)
                                            .into_any_element(),
                                        SettingsSection::Appearance => self
                                            .render_appearance_page(&pal, &mono_font, cx)
                                            .into_any_element(),
                                    }),
                            )
                            .scrollbar(&self.content_scroll_handle, ScrollbarAxis::Vertical),
                    ),
            )
    }
}

/// Opens Outspike's dual-page Settings workbench while strictly enforcing `BC-07` and the
/// 6-exit atomic snapshot rollback contract (§8.3):
/// - All `Entity<InputState>` and `Entity<SettingsFormView>` instances are pre-created outside `open_dialog`.
/// - Centered responsive geometry (`<= 860px` wide, dynamically clamped body height) prevents clipping on
///   `1120x640` even at `125%` scale.
/// - Every non-save exit (`Cancel`, `Esc`, `X`, overlay click, imperative `close_dialog`) triggers the
///   shared idempotent rollback closure; `.on_ok(|_, _, _| false)` prevents `Enter` from closing without save.
pub fn open_settings_dialog(window: &mut Window, cx: &mut App) {
    let _ = open_settings_dialog_with_handle(window, cx);
}

/// Same as [`open_settings_dialog`], returning the pre-created `Entity<SettingsFormView>` so
/// headless `#[gpui_kit::test]` suites can drive 5-locale + Follow System preview & rollback deterministically.
pub fn open_settings_dialog_with_handle(
    window: &mut Window,
    cx: &mut App,
) -> Entity<SettingsFormView> {
    let (paths, initial_snapshot) = {
        let store = cx.global::<GlobalStore>().read(cx);
        (store.paths.clone(), store.settings.clone())
    };
    let initial_locale = initial_snapshot.locale;
    let current_proxy: SharedString = initial_snapshot.proxy_url.clone().into();
    let current_my_channel: SharedString = initial_snapshot.my_channel_handle.clone().into();
    let is_isolated = paths.is_isolated;

    // 1. CRITICAL BC-07 CONTRACT: Pre-create ALL stateful entities BEFORE window.open_dialog!
    let env_key_active = is_env_youtube_api_key_active();
    let api_key_input = cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .placeholder(api_key_placeholder(initial_locale, env_key_active))
    });
    let proxy_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(current_proxy)
            .placeholder(proxy_placeholder(initial_locale))
    });
    let my_channel_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(current_my_channel)
            .placeholder(my_channel_placeholder(initial_locale))
    });
    let theme_search_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(theme_search_placeholder(initial_locale))
            .clean_on_escape()
    });
    let locale_options = build_settings_locale_options();
    let locale_row = find_settings_locale_row(&locale_options, &initial_snapshot);
    let locale_select = cx.new(|cx| {
        SelectState::new(
            locale_options,
            Some(IndexPath::default().row(locale_row)),
            window,
            cx,
        )
    });

    // 2. Shared transaction guards for all 6 close exits
    let committed = Rc::new(Cell::new(false));
    let rolled_back = Rc::new(Cell::new(false));
    let icon_previewed = Rc::new(Cell::new(false));

    let form_view = cx.new(|cx| {
        SettingsFormView::new(
            paths.clone(),
            initial_snapshot.clone(),
            Rc::clone(&icon_previewed),
            api_key_input.clone(),
            proxy_input.clone(),
            my_channel_input.clone(),
            theme_search_input.clone(),
            locale_select.clone(),
            window,
            cx,
        )
    });

    let rollback_fn: RollbackCallback = {
        let committed = Rc::clone(&committed);
        let rolled_back = Rc::clone(&rolled_back);
        let icon_previewed = Rc::clone(&icon_previewed);
        let snapshot = initial_snapshot.clone();
        Rc::new(move |window: &mut Window, cx: &mut App| {
            if committed.get() || rolled_back.replace(true) {
                return;
            }
            let snap = snapshot.clone();
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.preview_settings_in_memory(snap, Some(window), cx);
            });
            if icon_previewed.get() {
                // TI-BC-07: Channel 1 only on rollback -> zero disk writes, preserves Finder custom icon
                let _ = preview_dock_icon(snapshot.app_icon, is_isolated);
            }
        })
    };

    // Exit 6 fallback: imperative `window.close_dialog(cx)` / `close_all_dialogs(cx)`
    {
        let rollback_on_release = Rc::clone(&rollback_fn);
        window
            .observe_release(&form_view, cx, move |_, window, cx| {
                rollback_on_release(window, cx);
            })
            .detach();
    }

    // 3. Single-shot focus guard so re-entrant dialog redraws never steal focus
    let initial_focus = Cell::new(true);
    let dialog_form_view = form_view.clone();

    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            api_key_input.focus_handle(cx).focus(window, cx);
        }

        // Dynamic locale read on every redraw so in-dialog language toggles refresh immediately
        let locale = cx.global::<GlobalStore>().read(cx).locale;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let dialog_w = (window.viewport_size().width - px(48.0)).min(px(860.0));

        let api_key_for_save = api_key_input.clone();
        let proxy_for_save = proxy_input.clone();
        let my_channel_for_save = my_channel_input.clone();
        let form_for_save = dialog_form_view.clone();
        let paths_for_save = paths.clone();
        let committed_for_save = Rc::clone(&committed);
        let initial_icon = initial_snapshot.app_icon;

        let rollback_for_btn = Rc::clone(&rollback_fn);
        let rollback_for_cancel = Rc::clone(&rollback_fn);
        let rollback_for_close = Rc::clone(&rollback_fn);

        dialog
            .centered()
            .title(tr::dialogs::settings_dialog_title(locale))
            .w(dialog_w)
            .overlay_closable(true)
            // Block gpui-base's default `Enter -> Confirm -> true` silent close without save (`§8.3`)
            .on_ok(|_, _, _| false)
            .on_cancel(move |_, window, cx| {
                rollback_for_cancel(window, cx);
                true
            })
            .on_close(move |_, window, cx| {
                rollback_for_close(window, cx);
            })
            .child(dialog_form_view.clone())
            .footer(
                DialogFooter::new()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-settings")
                            .outline()
                            .h(ctrl_h)
                            .label(tr::common::action_cancel(locale))
                            .on_click(move |_, window, cx| {
                                rollback_for_btn(window, cx);
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("save-settings")
                            .primary()
                            .h(ctrl_h)
                            .icon(IconName::ShieldCheck)
                            .label(tr::dialogs::settings_btn_save(locale))
                            .on_click(move |_, window, cx| {
                                let raw_key = api_key_for_save.read(cx).value().trim().to_owned();
                                let raw_proxy = proxy_for_save.read(cx).value().trim().to_owned();
                                let raw_my_channel =
                                    my_channel_for_save.read(cx).value().trim().to_owned();
                                let (
                                    secret_hydrated,
                                    hydrated_key_value,
                                    had_key,
                                    env_key_active,
                                    mut next_settings,
                                ) = {
                                    let form = form_for_save.read(cx);
                                    (
                                        form.secret_hydrated,
                                        form.hydrated_key_value.clone(),
                                        form.had_stored_key,
                                        form.env_key_active,
                                        form.draft.clone(),
                                    )
                                };

                                if !env_key_active
                                    && !raw_key.is_empty()
                                    && !raw_key.bytes().all(|b| (0x21..=0x7E).contains(&b))
                                {
                                    form_for_save.update(cx, |form, cx| {
                                        form.save_error = Some(
                                            "API key must contain only printable non-whitespace ASCII characters."
                                                .into(),
                                        );
                                        cx.notify();
                                    });
                                    return;
                                }

                                let store_had_api_key =
                                    cx.global::<GlobalStore>().read(cx).has_api_key;
                                let should_write_key = !env_key_active
                                    && !raw_key.is_empty()
                                    && hydrated_key_value.as_deref() != Some(raw_key.as_str());
                                let should_delete_key = !env_key_active
                                    && raw_key.is_empty()
                                    && secret_hydrated
                                    && had_key;
                                let has_key_after = if env_key_active || !raw_key.is_empty() {
                                    true
                                } else if !secret_hydrated {
                                    store_had_api_key
                                } else {
                                    false
                                };

                                if paths_for_save.uses_local_secret_file() {
                                    let vault_res = if should_write_key {
                                        write_youtube_api_key_with_paths(&paths_for_save, &raw_key)
                                    } else if should_delete_key {
                                        delete_youtube_api_key_with_paths(&paths_for_save)
                                    } else {
                                        Ok(())
                                    };
                                    if let Err(err) = vault_res {
                                        form_for_save.update(cx, |form, cx| {
                                            form.save_error = Some(err.to_string().into());
                                            cx.notify();
                                        });
                                        return;
                                    }
                                } else if should_write_key || should_delete_key {
                                    let paths_bg = paths_for_save.clone();
                                    let key_bg = raw_key.clone();
                                    cx.spawn(async move |cx| {
                                        let res = cx
                                            .background_executor()
                                            .spawn(async move {
                                                if should_write_key {
                                                    write_youtube_api_key_with_paths(
                                                        &paths_bg, &key_bg,
                                                    )
                                                } else {
                                                    delete_youtube_api_key_with_paths(&paths_bg)
                                                }
                                            })
                                            .await;
                                        if let Err(err) = res {
                                            cx.update(|cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    cx.emit(StoreEvent::Notify {
                                                        kind: NotificationType::Error,
                                                        message: format!(
                                                            "Credential vault error: {err}"
                                                        )
                                                        .into(),
                                                    });
                                                    let _ = store;
                                                });
                                            });
                                        }
                                    })
                                    .detach();
                                }

                                committed_for_save.set(true);
                                // WIN-BC-06: Preserve empty string "" for OS system proxy auto-detection
                                next_settings.proxy_url = raw_proxy;
                                next_settings.my_channel_handle = raw_my_channel;
                                let icon_changed = next_settings.app_icon != initial_icon;
                                let next_icon = next_settings.app_icon;
                                let next_locale = next_settings.locale;

                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.commit_all_settings(
                                        next_settings,
                                        has_key_after,
                                        Some(window),
                                        cx,
                                    );
                                });

                                if icon_changed {
                                    // TI-BC-07: Channel 1 + Channel 2 only on Save when icon changed
                                    let _ = commit_app_icon(next_icon, is_isolated);
                                }

                                let saved_msg = tr::dialogs::settings_toast_saved(next_locale);
                                window
                                    .push_notification((NotificationType::Success, saved_msg), cx);
                                window.close_dialog(cx);
                            }),
                    ),
            )
    });

    form_view
}
