use crate::states::{GlobalStore, app_store::clear_all_local_caches_blocking};
use crate::theme::{FORM_CONTROL_HEIGHT, OutspikePalette, fixed_height_input, format_bytes_human};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    h_flex,
    input::{Input, InputContentType, InputState},
    notification::NotificationType,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use outspike_core::{i18n::Locale, youtube_api::ping_youtube_proxy};
use outspike_storage::{
    paths::AppPaths,
    secrets::{
        delete_youtube_api_key_with_paths, read_youtube_api_key_with_paths,
        write_youtube_api_key_with_paths,
    },
    thumb_cache::measure_local_cache_bytes,
};
use std::cell::Cell;

#[derive(Clone, Debug)]
enum PingUiState {
    Idle,
    Testing,
    Reachable { latency_ms: u64, http_status: u16 },
    Unreachable { detail: SharedString },
}

struct SettingsFormView {
    paths: AppPaths,
    locale: Locale,
    api_key_input: Entity<InputState>,
    proxy_input: Entity<InputState>,
    had_stored_key: bool,
    is_isolated_key_file: bool,
    ping_state: PingUiState,
    cache_bytes: u64,
    db_display_path: SharedString,
    clearing_cache: bool,
}

impl SettingsFormView {
    fn new(
        paths: AppPaths,
        locale: Locale,
        api_key_input: Entity<InputState>,
        proxy_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_isolated_key_file = paths.is_isolated;
        let db_display_path: SharedString = paths.sqlite_db_path().display().to_string().into();

        let mut view = Self {
            paths,
            locale,
            api_key_input,
            proxy_input,
            had_stored_key: false,
            is_isolated_key_file,
            ping_state: PingUiState::Idle,
            cache_bytes: 0,
            db_display_path,
            clearing_cache: false,
        };
        view.hydrate_secret_and_cache_size(window, cx);
        view
    }

    fn hydrate_secret_and_cache_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input_handle = self.api_key_input.clone();
        let paths = self.paths.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (existing_key, measured_bytes) = cx
                .background_executor()
                .spawn(async move {
                    let secret = read_youtube_api_key_with_paths(&paths).ok();
                    let bytes = measure_local_cache_bytes(
                        &paths.sqlite_db_path(),
                        &paths.thumb_cache_dir(),
                    );
                    (secret, bytes)
                })
                .await;

            let _ = this.update_in(cx, |form, window, cx| {
                form.cache_bytes = measured_bytes;
                if let Some(secret) = existing_key {
                    form.had_stored_key = true;
                    input_handle.update(cx, |state, cx| {
                        state.set_value(secret, window, cx);
                    });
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
        let key_val = self.api_key_input.read(cx).value().to_string();
        self.ping_state = PingUiState::Testing;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move {
                    let opt_key = (!key_val.trim().is_empty()).then_some(key_val.as_str());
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
        let s = locale.strings();
        let size_human = format_bytes_human(self.cache_bytes);
        let form_entity = cx.entity();
        let hot_color = OutspikePalette::current(cx).hot;

        let title_str = locale.pick(
            "Clear Local API & Thumbnail Cache?",
            "确认清空本地缓存与缩略图？",
        );
        let desc_str = match locale {
            Locale::En => format!(
                "This will remove the 24h YouTube API response cache and downloaded thumbnails (currently {size_human}). Your Saved Bookmarks, Channel Watchlist, Custom Niche Packs, and API Key will be preserved."
            ),
            Locale::ZhCn => format!(
                "将清除 24 小时 API 响应缓存、未收藏的临时扫描结果及本地封面缩略图（当前占用 {size_human}）。已收藏样板视频、追踪频道库、自定义赛道包与 API 密钥均完整保留。"
            ),
        };

        window.open_alert_dialog(cx, move |alert, _, _| {
            let form_for_confirm = form_entity.clone();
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
                                .h(FORM_CONTROL_HEIGHT)
                                .label(s.action_cancel)
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-clear-cache")
                                .danger()
                                .h(FORM_CONTROL_HEIGHT)
                                .icon(IconName::Trash)
                                .label(locale.pick("Clear Cache", "确认清空"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    form_for_confirm.update(cx, |form, cx| {
                                        form.trigger_clear_cache(window, cx);
                                    });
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
                        let msg = form.locale.pick(
                            "Cleared 24h API cache and local thumbnails (bookmarks preserved).",
                            "已清空 24h API 缓存与本地封面文件（已收藏视频完整保留）。",
                        );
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
}

impl Render for SettingsFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let locale = self.locale;
        let s = locale.strings();

        let key_badge_text = if self.is_isolated_key_file {
            locale.pick("0600 Local Key Vault", "0600 本地隔离密钥")
        } else if self.had_stored_key {
            if cfg!(target_os = "macos") {
                locale.pick("macOS Keychain Encrypted", "macOS 钥匙串已加密存储")
            } else if cfg!(target_os = "windows") {
                locale.pick(
                    "Windows Credential Manager Encrypted",
                    "Windows 凭据管理器已加密存储",
                )
            } else {
                locale.pick("OS Secret Service Encrypted", "系统密钥环已加密存储")
            }
        } else if cfg!(target_os = "macos") {
            locale.pick("Stored in macOS Keychain", "将加密存入 macOS 钥匙串")
        } else if cfg!(target_os = "windows") {
            locale.pick(
                "Stored in Windows Credential Manager",
                "将加密存入 Windows 凭据管理器",
            )
        } else {
            locale.pick("Stored in OS Secret Service", "将加密存入系统密钥环")
        };

        let ping_feedback = match &self.ping_state {
            PingUiState::Idle => div().into_any_element(),
            PingUiState::Testing => h_flex()
                .items_center()
                .gap_1()
                .text_size(px(11.5))
                .text_color(pal.cyan)
                .child(Spinner::new().xsmall())
                .child(locale.pick("Testing...", "测速中..."))
                .into_any_element(),
            PingUiState::Reachable {
                latency_ms,
                http_status,
            } => h_flex()
                .items_center()
                .gap_1()
                .font_family(mono_font.clone())
                .text_size(px(11.5))
                .font_bold()
                .text_color(pal.status_ok)
                .child(Icon::new(IconName::ShieldCheck).size(px(13.0)))
                .child(format!("{latency_ms}ms OK (HTTP {http_status})"))
                .into_any_element(),
            PingUiState::Unreachable { detail } => div()
                .max_w(px(290.0))
                .truncate()
                .text_size(px(11.0))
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
                            .label(format!("{} ({key_badge_text})", s.settings_api_key))
                            .description(locale.pick(
                                "Free 10,000 daily quota units (resets Midnight PT). Zero backend servers.",
                                "官方每日免费赠送 10,000 点额度（太平洋午夜重置），密钥 100% 留存本机。",
                            ))
                            .child(
                                div().w_full().h(FORM_CONTROL_HEIGHT).child(fixed_height_input(
                                    Input::new(&self.api_key_input)
                                        .id("settings-api-key")
                                        .content_type(InputContentType::Password)
                                        .mask_toggle()
                                        .cleanable(true),
                                    FORM_CONTROL_HEIGHT,
                                )),
                            ),
                    )
                    .child(
                        Field::new()
                            .label(s.settings_proxy_url)
                            .description(locale.pick(
                                "Leave empty to auto-follow OS proxy (env vars & macOS/Windows manual system proxy; PAC scripts unsupported). Enter 'none' for direct connection.",
                                "留空自动跟随系统代理（支持环境变量与 macOS/Windows 系统手动代理，不含 PAC 脚本）；填入 none 强制直连。",
                            ))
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
                                                div().flex_1().h(FORM_CONTROL_HEIGHT).child(
                                                    fixed_height_input(
                                                        Input::new(&self.proxy_input)
                                                            .id("settings-proxy-uri")
                                                            .cleanable(true),
                                                        FORM_CONTROL_HEIGHT,
                                                    ),
                                                ),
                                            )
                                            .child(
                                                Button::new("btn-test-proxy-ping")
                                                    .outline()
                                                    .h(FORM_CONTROL_HEIGHT)
                                                    .px(px(12.0))
                                                    .icon(IconName::Activity)
                                                    .loading(matches!(
                                                        self.ping_state,
                                                        PingUiState::Testing
                                                    ))
                                                    .label(locale.pick("Test Ping", "测试 Ping"))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.run_proxy_ping(cx);
                                                    })),
                                            ),
                                    )
                                    .child(ping_feedback),
                            ),
                    ),
            )
            .child(
                // Local SQLite & Thumbnail Cache Inspector Box
                v_flex()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(px(8.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(px(12.0))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(Icon::new(IconName::Database).size(px(14.0)))
                                    .child(locale.pick(
                                        "Local SQLite & Thumbnail Cache",
                                        "本地 SQLite 与封面缩略图缓存",
                                    )),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(px(12.0))
                                            .font_bold()
                                            .text_color(pal.cyan)
                                            .child(format_bytes_human(self.cache_bytes)),
                                    )
                                    .child(
                                        Button::new("btn-open-logs-folder")
                                            .outline()
                                            .small()
                                            .h(px(26.0))
                                            .px(px(9.0))
                                            .icon(IconName::FolderOpen)
                                            .label(locale.pick("Logs", "打开日志"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let logs_dir = this.paths.logs_dir();
                                                let _ = std::fs::create_dir_all(&logs_dir);
                                                if !this.paths.is_isolated {
                                                    cx.open_with_system(&logs_dir);
                                                }
                                                window.push_notification(
                                                    (
                                                        NotificationType::Info,
                                                        format!(
                                                            "Logs folder: {}",
                                                            logs_dir.display()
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
                                            .h(px(26.0))
                                            .px(px(9.0))
                                            .icon(IconName::Trash)
                                            .loading(self.clearing_cache)
                                            .label(s.settings_clear_cache)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.request_clear_cache_confirmation(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .font_family(mono_font)
                            .text_size(px(10.8))
                            .text_color(pal.text_muted)
                            .truncate()
                            .child(self.db_display_path.clone()),
                    ),
            )
    }
}

/// Opens Outspike's Settings modal while strictly enforcing `BC-07`:
/// all `Entity<InputState>` and `Entity<SettingsFormView>` instances are pre-created
/// OUTSIDE the idempotent `window.open_dialog` render closure, with a `Cell::new(true)` focus guard.
pub fn open_settings_dialog(window: &mut Window, cx: &mut App) {
    let (paths, locale, current_proxy) = {
        let store = cx.global::<GlobalStore>().read(cx);
        (store.paths.clone(), store.locale, store.proxy_uri.clone())
    };

    // 1. CRITICAL BC-07 CONTRACT: Pre-create persistent entities BEFORE window.open_dialog!
    let api_key_input = cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .placeholder(locale.pick(
                "Paste YouTube Data API v3 Key (AIzaSy...)",
                "粘贴 YouTube Data API v3 密钥 (AIzaSy...)",
            ))
    });
    let proxy_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(current_proxy)
            .placeholder(locale.pick(
                "Empty = System proxy | http://127.0.0.1:7897 | 'none' = direct",
                "留空 = 自动系统代理 | http://127.0.0.1:7897 | none = 强制直连",
            ))
    });
    let paths_for_form = paths.clone();
    let form_view = cx.new(|cx| {
        SettingsFormView::new(
            paths_for_form,
            locale,
            api_key_input.clone(),
            proxy_input.clone(),
            window,
            cx,
        )
    });

    // 2. Single-shot focus guard so dialog layer rebuilds never steal focus.
    let initial_focus = Cell::new(true);

    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            api_key_input.focus_handle(cx).focus(window, cx);
        }

        let s = locale.strings();
        let api_key_for_save = api_key_input.clone();
        let proxy_for_save = proxy_input.clone();
        let form_for_save = form_view.clone();
        let paths_for_save = paths.clone();

        dialog
            .title(locale.pick("Outspike Preferences", "Outspike 系统偏好设置"))
            .w(px(580.0))
            .overlay_closable(true)
            .child(form_view.clone())
            .footer(
                DialogFooter::new()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-settings")
                            .outline()
                            .h(FORM_CONTROL_HEIGHT)
                            .label(s.action_cancel)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("save-settings")
                            .primary()
                            .h(FORM_CONTROL_HEIGHT)
                            .icon(IconName::ShieldCheck)
                            .label(locale.pick("Save Settings", "保存设置"))
                            .on_click(move |_, window, cx| {
                                let raw_key = api_key_for_save.read(cx).value().trim().to_owned();
                                let raw_proxy = proxy_for_save.read(cx).value().trim().to_owned();
                                // WIN-BC-06: Preserve empty string "" so users can persist automatic OS proxy detection.
                                let clean_proxy: SharedString = raw_proxy.into();
                                let had_key = form_for_save.read(cx).had_stored_key;
                                let has_key_after = !raw_key.is_empty();

                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.apply_saved_settings(&clean_proxy, has_key_after, cx);
                                });

                                let paths_bg = paths_for_save.clone();
                                cx.background_executor()
                                    .spawn(async move {
                                        if !raw_key.is_empty() {
                                            let _ = write_youtube_api_key_with_paths(
                                                &paths_bg, &raw_key,
                                            );
                                        } else if had_key {
                                            let _ = delete_youtube_api_key_with_paths(&paths_bg);
                                        }
                                    })
                                    .detach();

                                let saved_msg = locale
                                    .pick("Settings saved securely.", "系统设置与密钥已安全保存。");
                                window
                                    .push_notification((NotificationType::Success, saved_msg), cx);
                                window.close_dialog(cx);
                            }),
                    ),
            )
    });
}
