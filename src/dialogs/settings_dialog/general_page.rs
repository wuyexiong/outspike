use crate::states::{GlobalStore, app_store::clear_all_local_caches_blocking};
use crate::theme::{
    FORM_CONTROL_HEIGHT, OutspikePalette, card_radius, fixed_height_input, fixed_select_box,
    format_bytes_human, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    h_flex,
    input::{Input, InputContentType},
    notification::NotificationType,
    select::Select,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _,
    TestSupportExt as _, Window, div, px,
};
use outspike_core::{
    i18n::{Locale, os_credential_vault_name, tr},
    youtube_api::ping_youtube_proxy,
};
use outspike_storage::{
    secrets::{
        ENV_YOUTUBE_API_KEY, env_youtube_api_key, read_persisted_youtube_api_key_with_paths,
    },
    thumb_cache::measure_app_cache_bytes,
};

use super::{
    PingUiState, SettingsFormView, api_key_placeholder, my_channel_placeholder, proxy_placeholder,
    theme_search_placeholder,
};

impl SettingsFormView {
    pub(super) fn apply_locale_to_inputs(
        &mut self,
        next_locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.locale = next_locale;
        self.draft.locale = next_locale;
        let env_active = self.env_key_active;
        self.api_key_input.update(cx, |state, cx| {
            state.set_placeholder(api_key_placeholder(next_locale, env_active), window, cx);
        });
        self.proxy_input.update(cx, |state, cx| {
            state.set_placeholder(proxy_placeholder(next_locale), window, cx);
        });
        self.my_channel_input.update(cx, |state, cx| {
            state.set_placeholder(my_channel_placeholder(next_locale), window, cx);
        });
        self.theme_search_input.update(cx, |state, cx| {
            state.set_placeholder(theme_search_placeholder(next_locale), window, cx);
        });
    }

    pub fn set_locale_choice_preview(
        &mut self,
        choice: Option<Locale>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (next_follow, next_locale) = match choice {
            None => (true, crate::detect_system_locale()),
            Some(loc) => (false, loc),
        };
        if self.draft.follow_system_locale == next_follow && self.draft.locale == next_locale {
            return;
        }
        self.draft.follow_system_locale = next_follow;
        self.apply_locale_to_inputs(next_locale, window, cx);
        self.locale_select.update(cx, |sel, cx| {
            sel.set_selected_value(&choice, window, cx);
        });
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    pub(super) fn hydrate_secret_and_cache_size(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input_handle = self.api_key_input.clone();
        let paths = self.paths.clone();
        let env_key_active = self.env_key_active;
        cx.spawn_in(window, async move |this, cx| {
            let (existing_key, vault_decrypt_failed, measured_bytes) = cx
                .background_executor()
                .spawn(async move {
                    let (secret, decrypt_failed) = if env_key_active {
                        (None, false)
                    } else {
                        match read_persisted_youtube_api_key_with_paths(&paths) {
                            Ok((k, _)) => (Some(k), false),
                            Err(outspike_storage::StorageError::Crypto(_)) => (None, true),
                            Err(_) => (None, false),
                        }
                    };
                    let bytes = measure_app_cache_bytes(&paths);
                    (secret, decrypt_failed, bytes)
                })
                .await;

            let _ = this.update_in(cx, |form, window, cx| {
                form.cache_bytes = measured_bytes;
                form.secret_hydrated = true;
                form.hydrated_key_value.clone_from(&existing_key);
                if let Some(secret) = existing_key {
                    form.had_stored_key = true;
                    let user_already_typed = !input_handle.read(cx).value().trim().is_empty();
                    if !user_already_typed {
                        input_handle.update(cx, |state, cx| {
                            state.set_value(secret, window, cx);
                        });
                    }
                } else if vault_decrypt_failed {
                    form.had_stored_key = true;
                    if form.save_error.is_none() && input_handle.read(cx).value().trim().is_empty()
                    {
                        form.save_error =
                            Some(tr::dialogs::settings_vault_decrypt_banner(form.locale).into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn run_proxy_ping(&mut self, cx: &mut Context<Self>) {
        if matches!(self.ping_state, PingUiState::Testing) {
            return;
        }
        let proxy_val = self.proxy_input.read(cx).value().to_string();
        let input_key = self.api_key_input.read(cx).value().to_string();
        let effective_key = if input_key.trim().is_empty() {
            env_youtube_api_key().unwrap_or_default()
        } else {
            input_key
        };
        self.ping_state = PingUiState::Testing;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move {
                    let opt_key =
                        (!effective_key.trim().is_empty()).then_some(effective_key.as_str());
                    ping_youtube_proxy(&proxy_val, opt_key)
                })
                .await;

            let _ = this.update(cx, |form, cx| {
                match report {
                    Ok(rep) if rep.reachable => {
                        form.ping_state = PingUiState::Reachable {
                            latency_ms: rep.latency_ms,
                            http_status: rep.http_status,
                        };
                    }
                    Ok(rep) => {
                        form.ping_state = PingUiState::Unreachable {
                            detail: format!("HTTP {} ({}ms)", rep.http_status, rep.latency_ms)
                                .into(),
                        };
                    }
                    Err(err) => {
                        form.ping_state = PingUiState::Unreachable {
                            detail: err.to_string().into(),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn request_clear_cache_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clearing_cache {
            return;
        }
        let locale = self.locale;
        let size_human = format_bytes_human(self.cache_bytes);
        // Hold only WeakEntity so AlertDialog never extends SettingsFormView lifetime past close (`§8.1`).
        let weak_form = cx.entity().downgrade();
        let hot_color = OutspikePalette::current(cx).hot;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);

        let title_str = tr::dialogs::settings_clear_cache_alert_title(locale);
        let desc_str = tr::dialogs::settings_clear_cache_alert_desc(locale, size_human);

        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak_for_confirm = weak_form.clone();
            alert
                .centered()
                .width(px(440.0))
                .icon(
                    Icon::new(IconName::TriangleAlert)
                        .size(px(18.0))
                        .text_color(hot_color),
                )
                .title(title_str)
                .description(desc_str.clone())
                .footer(
                    DialogFooter::new()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-clear-cache")
                                .outline()
                                .h(ctrl_h)
                                .label(tr::common::action_cancel(locale))
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-clear-cache")
                                .danger()
                                .h(ctrl_h)
                                .icon(IconName::Trash)
                                .label(tr::dialogs::settings_clear_cache_confirm(locale))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    if let Some(form) = weak_for_confirm.upgrade() {
                                        form.update(cx, |form, cx| {
                                            form.trigger_clear_cache(window, cx);
                                        });
                                    }
                                }),
                        ),
                )
        });
    }

    fn trigger_clear_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clearing_cache {
            return;
        }
        self.clearing_cache = true;
        GlobalStore::get(cx).update(cx, |store, cx| {
            let _ = store.begin_cache_clear(cx);
        });
        cx.notify();

        let paths = self.paths.clone();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { clear_all_local_caches_blocking(&paths) })
                .await;

            let _ = this.update_in(cx, |form, window, cx| {
                form.clearing_cache = false;
                match outcome {
                    Ok(remaining_bytes) => {
                        form.cache_bytes = remaining_bytes;
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.clear_local_caches_adopted(cx);
                        });
                        let msg = tr::dialogs::settings_toast_cache_cleared(form.locale);
                        window.push_notification((NotificationType::Success, msg), cx);
                    }
                    Err(err) => {
                        window.push_notification((NotificationType::Error, format!("{err:#}")), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_general_page(
        &self,
        pal: &OutspikePalette,
        mono_font: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let vault_name = os_credential_vault_name(locale);
        let hidden_count = cx.global::<GlobalStore>().read(cx).hidden_videos_count();

        let key_badge_text: String = if self.env_key_active {
            tr::dialogs::settings_key_badge_env(locale, ENV_YOUTUBE_API_KEY)
        } else if self.is_isolated_key_file {
            tr::dialogs::settings_key_badge_isolated(locale).to_owned()
        } else if self.had_stored_key {
            tr::dialogs::settings_key_badge_encrypted(locale, vault_name)
        } else {
            tr::dialogs::settings_key_badge_stored_in(locale, vault_name)
        };

        let key_description: String = if self.env_key_active {
            tr::dialogs::settings_key_desc_env(locale).to_owned()
        } else if cfg!(target_os = "macos") {
            tr::dialogs::settings_key_desc_macos(locale).to_owned()
        } else {
            tr::dialogs::settings_key_desc_vault(locale, vault_name, ENV_YOUTUBE_API_KEY)
        };

        let ping_feedback = match &self.ping_state {
            PingUiState::Idle => div().into_any_element(),
            PingUiState::Testing => h_flex()
                .items_center()
                .gap_1()
                .text_size(scaled_f32(11.5, cx))
                .text_color(pal.cyan)
                .child(Spinner::new().xsmall())
                .child(tr::dialogs::settings_ping_testing(locale))
                .into_any_element(),
            PingUiState::Reachable {
                latency_ms,
                http_status,
            } => h_flex()
                .items_center()
                .gap_1()
                .font_family(mono_font.clone())
                .text_size(scaled_f32(11.5, cx))
                .font_bold()
                .text_color(pal.status_ok)
                .child(Icon::new(IconName::ShieldCheck).size(px(13.0)))
                .child(format!("{latency_ms}ms OK (HTTP {http_status})"))
                .into_any_element(),
            PingUiState::Unreachable { detail } => div()
                .max_w(px(360.0))
                .truncate()
                .text_size(scaled_f32(11.0, cx))
                .text_color(pal.hot)
                .child(detail.clone())
                .into_any_element(),
        };

        v_flex()
            .w_full()
            .gap_4()
            .child(
                Form::new()
                    .child(
                        Field::new()
                            .label(format!(
                                "{} ({key_badge_text})",
                                tr::dialogs::settings_api_key_title(locale)
                            ))
                            .description(key_description)
                            .child(
                                div().w_full().h(ctrl_h).child(fixed_height_input(
                                    Input::new(&self.api_key_input)
                                        .id("settings-api-key")
                                        .content_type(InputContentType::Password)
                                        .disabled(self.env_key_active)
                                        .mask_toggle()
                                        .cleanable(!self.env_key_active),
                                    ctrl_h,
                                )),
                            ),
                    )
                    .child(
                        Field::new()
                            .label(tr::dialogs::settings_proxy_title(locale))
                            .description(tr::dialogs::settings_proxy_desc(locale))
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div().flex_1().h(ctrl_h).child(fixed_height_input(
                                                    Input::new(&self.proxy_input)
                                                        .id("settings-proxy-uri")
                                                        .cleanable(true),
                                                    ctrl_h,
                                                )),
                                            )
                                            .child(
                                                Button::new("btn-test-proxy-ping")
                                                    .outline()
                                                    .h(ctrl_h)
                                                    .px(px(12.0))
                                                    .icon(IconName::Activity)
                                                    .loading(matches!(
                                                        self.ping_state,
                                                        PingUiState::Testing
                                                    ))
                                                    .label(tr::dialogs::settings_btn_test_ping(
                                                        locale,
                                                    ))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.run_proxy_ping(cx);
                                                    })),
                                            ),
                                    )
                                    .child(ping_feedback),
                            ),
                    )
                    .child(
                        Field::new()
                            .label(tr::dialogs::settings_my_channel_label(locale))
                            .description(tr::dialogs::settings_my_channel_desc(locale))
                            .child(
                                div().w_full().h(ctrl_h).child(fixed_height_input(
                                    Input::new(&self.my_channel_input)
                                        .id("settings-my-channel")
                                        .cleanable(true),
                                    ctrl_h,
                                )),
                            ),
                    ),
            )
            .child(
                // Interface Language 5-locale + Follow System dropdown selector
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p_3()
                    .rounded(r_card)
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(scaled_f32(12.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(Icon::new(IconName::Languages).size(px(14.0)))
                                    .child(tr::dialogs::settings_lang_title(locale)),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(11.0, cx))
                                    .text_color(pal.text_muted)
                                    .child(tr::dialogs::settings_lang_desc(locale)),
                            ),
                    )
                    .child(fixed_select_box(
                        scaled_px(px(210.0), cx),
                        scaled_px(px(30.0), cx),
                        Select::new(&self.locale_select)
                            .id("settings-locale-select")
                            .w_full()
                            .h(scaled_px(px(30.0), cx)),
                    )),
            )
            .child(
                // Local SQLite & Thumbnail Cache Inspector Box
                v_flex()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(r_card)
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .text_size(scaled_f32(12.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(Icon::new(IconName::Database).size(px(14.0)))
                                    .child(
                                        div()
                                            .truncate()
                                            .child(tr::dialogs::settings_cache_box_title(locale)),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(scaled_f32(12.0, cx))
                                            .font_bold()
                                            .text_color(pal.cyan)
                                            .child(format_bytes_human(self.cache_bytes)),
                                    )
                                    .child(
                                        Button::new("btn-open-logs-folder")
                                            .outline()
                                            .small()
                                            .h(scaled_px(px(26.0), cx))
                                            .px(px(9.0))
                                            .icon(IconName::FolderOpen)
                                            .label(tr::dialogs::settings_btn_logs(locale))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let logs_dir = this.paths.logs_dir();
                                                let _ = std::fs::create_dir_all(&logs_dir);
                                                if !this.paths.is_isolated {
                                                    cx.open_with_system(&logs_dir);
                                                }
                                                window.push_notification(
                                                    (
                                                        NotificationType::Info,
                                                        tr::workspace::toast_logs_folder(
                                                            this.locale,
                                                            logs_dir.display(),
                                                        ),
                                                    ),
                                                    cx,
                                                );
                                            })),
                                    )
                                    .child(
                                        Button::new("btn-clear-local-cache")
                                            .outline()
                                            .small()
                                            .h(scaled_px(px(26.0), cx))
                                            .px(px(9.0))
                                            .icon(IconName::Trash)
                                            .loading(self.clearing_cache)
                                            .label(tr::dialogs::settings_btn_clear_24h_cache(
                                                locale,
                                            ))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.request_clear_cache_confirmation(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(scaled_f32(10.8, cx))
                            .text_color(pal.text_muted)
                            .truncate()
                            .child(self.db_display_path.clone()),
                    ),
            )
            .child(
                // Hidden Video Cards Global Reset Box
                h_flex()
                    .id("settings-hidden-videos-box")
                    .test_support()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p_3()
                    .rounded(r_card)
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(scaled_f32(12.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(Icon::new(IconName::EyeOff).size(px(14.0)))
                                    .child(tr::dialogs::settings_hidden_box_title(locale)),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(11.0, cx))
                                    .text_color(pal.text_muted)
                                    .child(tr::dialogs::settings_hidden_box_desc(locale)),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("settings-hidden-count-badge")
                                    .test_support()
                                    .font_family(mono_font)
                                    .text_size(scaled_f32(11.5, cx))
                                    .font_bold()
                                    .text_color(if hidden_count > 0 {
                                        pal.accent
                                    } else {
                                        pal.text_muted
                                    })
                                    .child(tr::dialogs::settings_hidden_count_badge(
                                        locale,
                                        hidden_count,
                                    )),
                            )
                            .child(
                                Button::new("btn-settings-restore-all-hidden")
                                    .outline()
                                    .small()
                                    .h(scaled_px(px(26.0), cx))
                                    .px(px(9.0))
                                    .icon(IconName::RotateCw)
                                    .disabled(hidden_count == 0)
                                    .label(tr::dialogs::settings_btn_restore_all_hidden(locale))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.clear_all_hidden_videos(cx);
                                        });
                                    }),
                            ),
                    ),
            )
    }
}
