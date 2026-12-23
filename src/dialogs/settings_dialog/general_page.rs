use crate::states::{GlobalStore, app_store::clear_all_local_caches_blocking};
use crate::theme::{
    FORM_CONTROL_HEIGHT, OutspikePalette, card_radius, fixed_height_input, format_bytes_human,
    scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Selectable as _, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonGroup, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    h_flex,
    input::{Input, InputContentType},
    notification::NotificationType,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    Context, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use outspike_core::{
    i18n::{Locale, os_credential_vault_name},
    youtube_api::ping_youtube_proxy,
};
use outspike_storage::{
    secrets::{
        ENV_YOUTUBE_API_KEY, env_youtube_api_key, read_persisted_youtube_api_key_with_paths,
    },
    thumb_cache::measure_local_cache_bytes,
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

    fn set_locale_preview(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.locale == locale {
            return;
        }
        self.apply_locale_to_inputs(locale, window, cx);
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
            let (existing_key, measured_bytes) = cx
                .background_executor()
                .spawn(async move {
                    let secret = if env_key_active {
                        None
                    } else {
                        read_persisted_youtube_api_key_with_paths(&paths)
                            .ok()
                            .map(|(k, _)| k)
                    };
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
        let s = locale.strings();
        let size_human = format_bytes_human(self.cache_bytes);
        // Hold only WeakEntity so AlertDialog never extends SettingsFormView lifetime past close (`§8.1`).
        let weak_form = cx.entity().downgrade();
        let hot_color = OutspikePalette::current(cx).hot;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);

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
                                .label(s.action_cancel)
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-clear-cache")
                                .danger()
                                .h(ctrl_h)
                                .icon(IconName::Trash)
                                .label(locale.pick("Clear Cache", "确认清空"))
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

    pub(super) fn render_general_page(
        &self,
        pal: &OutspikePalette,
        mono_font: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let s = locale.strings();
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let vault_name = os_credential_vault_name(locale);

        let key_badge_text: String = if self.env_key_active {
            match locale {
                Locale::En => format!("{ENV_YOUTUBE_API_KEY} Env (Zero-Disk)"),
                Locale::ZhCn => format!("环境变量 {ENV_YOUTUBE_API_KEY}（不落盘）"),
            }
        } else if self.is_isolated_key_file {
            locale
                .pick("0600 Local AES-256-GCM Vault", "0600 本地隔离加密库")
                .to_owned()
        } else if self.had_stored_key {
            match locale {
                Locale::En => format!("{vault_name} Encrypted"),
                Locale::ZhCn => format!("{vault_name}已加密存储"),
            }
        } else {
            match locale {
                Locale::En => format!("Stored in {vault_name}"),
                Locale::ZhCn => format!("将加密存入{vault_name}"),
            }
        };

        let key_description: String = if self.env_key_active {
            locale
                .pick(
                    "Active via OUTSPIKE_YOUTUBE_API_KEY environment variable (in-memory only; never written to disk).",
                    "当前由环境变量 OUTSPIKE_YOUTUBE_API_KEY 注入（仅内存生效，绝不落盘）。",
                )
                .to_owned()
        } else if cfg!(target_os = "macos") {
            locale
                .pick(
                    "Free 10,000 daily quota units (resets Midnight PT). Machine-bound AES-256-GCM 0600 file; also supports OUTSPIKE_YOUTUBE_API_KEY.",
                    "官方每日免费赠送 10,000 点额度（太平洋午夜重置），本机 AES-256-GCM 加密存于 0600 隔离文件（亦支持 OUTSPIKE_YOUTUBE_API_KEY）。",
                )
                .to_owned()
        } else {
            match locale {
                Locale::En => format!(
                    "Free 10,000 daily quota units (resets Midnight PT). Encrypted in {vault_name}; also supports {ENV_YOUTUBE_API_KEY}."
                ),
                Locale::ZhCn => format!(
                    "官方每日免费赠送 10,000 点额度（太平洋午夜重置），加密托管于{vault_name}（亦支持 {ENV_YOUTUBE_API_KEY} 环境变量）。"
                ),
            }
        };

        let ping_feedback = match &self.ping_state {
            PingUiState::Idle => div().into_any_element(),
            PingUiState::Testing => h_flex()
                .items_center()
                .gap_1()
                .text_size(scaled_f32(11.5, cx))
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
                            .label(format!("{} ({key_badge_text})", s.settings_api_key))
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
                                                    .label(locale.pick("Test Ping", "测试 Ping"))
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
                            .label(locale.pick(
                                "My YouTube Channel (Creator Lab Benchmark)",
                                "我的 YouTube 频道（Creator Lab 个人对标）",
                            ))
                            .description(locale.pick(
                                "Bind your own @handle to track your true long-form median and benchmark peer channels side-by-side.",
                                "绑定你自己的频道 @handle，复盘自身真实长片中位数并在浏览对标同行时自动显示横向对照。",
                            ))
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
                // Interface Language segmented selector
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
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(scaled_f32(12.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(Icon::new(IconName::Languages).size(px(14.0)))
                                    .child(locale.pick("Interface Language", "界面显示语言")),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(11.0, cx))
                                    .text_color(pal.text_muted)
                                    .child(locale.pick(
                                        "Live preview across the entire studio (Cancel restores previous language).",
                                        "全工作台即时预览切换（点击取消可一键回滚至原语言）。",
                                    )),
                            ),
                    )
                    .child(
                        ButtonGroup::new("settings-locale-group")
                            .outline()
                            .child(
                                Button::new("settings-locale-en")
                                    .h(scaled_px(px(28.0), cx))
                                    .selected(self.draft.locale == Locale::En)
                                    .label("English")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_locale_preview(Locale::En, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("settings-locale-zh")
                                    .h(scaled_px(px(28.0), cx))
                                    .selected(self.draft.locale == Locale::ZhCn)
                                    .label("简体中文")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_locale_preview(Locale::ZhCn, window, cx);
                                    })),
                            ),
                    ),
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
                                    .child(div().truncate().child(locale.pick(
                                        "Local SQLite & Thumbnail Cache",
                                        "本地 SQLite 与封面缩略图缓存",
                                    ))),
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
                                            .h(scaled_px(px(26.0), cx))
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
                            .text_size(scaled_f32(10.8, cx))
                            .text_color(pal.text_muted)
                            .truncate()
                            .child(self.db_display_path.clone()),
                    ),
            )
    }
}
