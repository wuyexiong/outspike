use crate::components::ChoiceCard;
use crate::platform::app_icon::{commit_app_icon, preview_dock_icon};
use crate::states::{GlobalStore, StoreEvent, app_store::clear_all_local_caches_blocking};
use crate::theme::{
    FORM_CONTROL_HEIGHT, OutspikePalette, ThemeBucket, ThemeCardEntry, build_theme_card_catalog,
    card_radius, control_radius, fixed_height_input, format_bytes_human, pill_radius, scaled_f32,
    scaled_px, ui_scale_factor,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Selectable as _, Sizable as _, StyledExt, Theme, ThemeMode, WindowExt as _,
    button::{Button, ButtonGroup, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    h_flex,
    input::{Input, InputContentType, InputEvent, InputState},
    notification::NotificationType,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, Focusable as _, Hsla,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription,
    TestSupportExt as _, Window, div, img, px, rgb,
};
use outspike_core::{
    i18n::{Locale, os_credential_vault_name},
    youtube_api::ping_youtube_proxy,
};
use outspike_storage::{
    paths::AppPaths,
    secrets::{
        ENV_YOUTUBE_API_KEY, delete_youtube_api_key_with_paths, env_youtube_api_key,
        is_env_youtube_api_key_active, read_persisted_youtube_api_key_with_paths,
        write_youtube_api_key_with_paths,
    },
    settings::{AppIcon, AppSettings, ThemePreference, UiScale},
    thumb_cache::measure_local_cache_bytes,
};
use std::cell::Cell;
use std::rc::Rc;

const THEME_GRID_COLS: usize = 4;

type RollbackCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SettingsSection {
    #[default]
    General,
    Appearance,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ThemeFilter {
    #[default]
    All,
    Outspike,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug)]
enum ModePreviewKind {
    Light,
    Dark,
    Auto,
}

#[derive(Clone, Debug)]
enum PingUiState {
    Idle,
    Testing,
    Reachable { latency_ms: u64, http_status: u16 },
    Unreachable { detail: SharedString },
}

fn api_key_placeholder(locale: Locale, env_key_active: bool) -> &'static str {
    if env_key_active {
        locale.pick(
            "Provided via OUTSPIKE_YOUTUBE_API_KEY (in-memory only)",
            "当前由环境变量 OUTSPIKE_YOUTUBE_API_KEY 注入（不落盘）",
        )
    } else {
        locale.pick(
            "Paste YouTube Data API v3 Key (AIzaSy...)",
            "粘贴 YouTube Data API v3 密钥 (AIzaSy...)",
        )
    }
}

fn proxy_placeholder(locale: Locale) -> &'static str {
    locale.pick(
        "Empty = System proxy | http://127.0.0.1:7897 | 'none' = direct",
        "留空 = 自动系统代理 | http://127.0.0.1:7897 | none = 强制直连",
    )
}

fn my_channel_placeholder(locale: Locale) -> &'static str {
    locale.pick(
        "@yourhandle or UC... channel ID (optional, for Creator Lab benchmarking)",
        "@yourhandle 或 UC... 频道 ID（可选，用于 Creator Lab 个人频道对标）",
    )
}

fn theme_search_placeholder(locale: Locale) -> &'static str {
    locale.pick("Search themes...", "搜索主题名称...")
}

fn app_icon_display_name(icon: AppIcon, locale: Locale) -> &'static str {
    match icon {
        AppIcon::AmberIce => locale.pick("Amber Ice", "琥珀冰晶"),
        AppIcon::Obsidian => locale.pick("Obsidian", "暗黑曜石"),
        AppIcon::Quartz => locale.pick("Quartz", "银白石英"),
        AppIcon::Prism => locale.pick("Cyber Prism", "赛博棱镜"),
    }
}

fn render_mini_window(dark: bool) -> impl IntoElement {
    let (bg, chrome, sidebar, card, accent, ink) = if dark {
        (
            rgb(0x000e_1117),
            rgb(0x0015_1a24),
            rgb(0x0012_1620),
            rgb(0x001c_2331),
            rgb(0x003b_82f6),
            rgb(0x0094_a3b8),
        )
    } else {
        (
            rgb(0x00f3_f5f8),
            rgb(0x00e6_ebf2),
            rgb(0x00eb_eef3),
            rgb(0x00ff_ffff),
            rgb(0x0025_63eb),
            rgb(0x0064_748b),
        )
    };

    v_flex()
        .w(px(104.0))
        .h(px(62.0))
        .bg(bg)
        .child(
            // Miniature titlebar with 3 monochrome dots
            h_flex()
                .w_full()
                .h(px(12.0))
                .px(px(6.0))
                .items_center()
                .gap(px(3.0))
                .bg(chrome)
                .child(div().size(px(3.5)).rounded(px(99.0)).bg(ink))
                .child(div().size(px(3.5)).rounded(px(99.0)).bg(ink))
                .child(div().size(px(3.5)).rounded(px(99.0)).bg(ink)),
        )
        .child(
            h_flex()
                .flex_1()
                .w_full()
                .child(
                    // Miniature sidebar
                    v_flex()
                        .w(px(26.0))
                        .h_full()
                        .p(px(4.0))
                        .gap(px(3.0))
                        .bg(sidebar)
                        .child(div().w_full().h(px(4.0)).rounded(px(2.0)).bg(accent))
                        .child(div().w(px(14.0)).h(px(3.0)).rounded(px(1.5)).bg(ink))
                        .child(div().w(px(16.0)).h(px(3.0)).rounded(px(1.5)).bg(ink)),
                )
                .child(
                    // Miniature content card grid
                    v_flex()
                        .flex_1()
                        .h_full()
                        .p(px(5.0))
                        .gap(px(4.0))
                        .child(
                            h_flex()
                                .w_full()
                                .gap(px(4.0))
                                .child(div().flex_1().h(px(18.0)).rounded(px(3.0)).bg(card))
                                .child(div().flex_1().h(px(18.0)).rounded(px(3.0)).bg(card)),
                        )
                        .child(div().w(px(44.0)).h(px(4.0)).rounded(px(2.0)).bg(accent))
                        .child(div().w_full().h(px(10.0)).rounded(px(3.0)).bg(card)),
                ),
        )
}

fn render_radio_dot(selected: bool, accent: Hsla, pal: &OutspikePalette) -> impl IntoElement {
    div()
        .size(px(13.0))
        .rounded(px(99.0))
        .border_1()
        .border_color(if selected { accent } else { pal.border })
        .bg(if selected { accent } else { pal.bg_app })
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |el| {
            el.child(div().size(px(5.0)).rounded(px(99.0)).bg(pal.accent_fg))
        })
}

struct SettingsFormView {
    paths: AppPaths,
    locale: Locale,
    active_section: SettingsSection,
    draft: AppSettings,
    icon_previewed: Rc<Cell<bool>>,
    theme_filter: ThemeFilter,
    theme_catalog: Vec<ThemeCardEntry>,
    api_key_input: Entity<InputState>,
    proxy_input: Entity<InputState>,
    my_channel_input: Entity<InputState>,
    theme_search_input: Entity<InputState>,
    content_scroll_handle: ScrollHandle,
    had_stored_key: bool,
    env_key_active: bool,
    is_isolated_key_file: bool,
    ping_state: PingUiState,
    cache_bytes: u64,
    db_display_path: SharedString,
    clearing_cache: bool,
    _subscriptions: Vec<Subscription>,
}

impl SettingsFormView {
    #[expect(
        clippy::too_many_arguments,
        reason = "BC-07 requires pre-creating all InputState entities outside open_dialog."
    )]
    fn new(
        paths: AppPaths,
        initial_settings: AppSettings,
        icon_previewed: Rc<Cell<bool>>,
        api_key_input: Entity<InputState>,
        proxy_input: Entity<InputState>,
        my_channel_input: Entity<InputState>,
        theme_search_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_isolated_key_file = paths.is_isolated;
        let db_display_path: SharedString = paths.sqlite_db_path().display().to_string().into();
        let locale = initial_settings.locale;
        let theme_catalog = build_theme_card_catalog(cx);
        let store_entity = cx.global::<GlobalStore>().entity();

        let mut subscriptions = Vec::with_capacity(2);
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
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| {
                if let StoreEvent::LocaleChanged(next_locale) = event {
                    this.apply_locale_to_inputs(*next_locale, window, cx);
                    cx.notify();
                }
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
            content_scroll_handle: ScrollHandle::new(),
            had_stored_key: false,
            env_key_active: is_env_youtube_api_key_active(),
            is_isolated_key_file,
            ping_state: PingUiState::Idle,
            cache_bytes: 0,
            db_display_path,
            clearing_cache: false,
            _subscriptions: subscriptions,
        };
        view.hydrate_secret_and_cache_size(window, cx);
        view
    }

    fn preview_draft_in_memory(&self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn apply_locale_to_inputs(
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

    fn set_mode_preview(
        &mut self,
        pref: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.theme = pref;
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn select_theme_card(
        &mut self,
        theme_name: &str,
        theme_mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if theme_mode.is_dark() {
            theme_name.clone_into(&mut self.draft.theme_dark);
            if self.draft.theme == ThemePreference::Light {
                self.draft.theme = ThemePreference::Dark;
            }
        } else {
            theme_name.clone_into(&mut self.draft.theme_light);
            if self.draft.theme == ThemePreference::Dark {
                self.draft.theme = ThemePreference::Light;
            }
        }
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn set_radius_preview(
        &mut self,
        radius: Option<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.ui_radius = radius;
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn set_scale_preview(&mut self, scale: UiScale, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.ui_scale = scale;
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn set_icon_preview(&mut self, icon: AppIcon, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.app_icon = icon;
        self.icon_previewed.set(true);
        let _ = preview_dock_icon(icon, self.paths.is_isolated);
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn hydrate_secret_and_cache_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn render_general_page(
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

    fn render_mode_card(
        &self,
        id: &'static str,
        label: &'static str,
        preview: ModePreviewKind,
        pref: ThemePreference,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = self.draft.theme == pref;
        let r_ctrl = control_radius(cx);

        let thumb = div()
            .w(px(104.0))
            .h(px(62.0))
            .rounded(r_ctrl)
            .overflow_hidden()
            .border_2()
            .border_color(if selected { pal.accent } else { pal.border })
            .map(|el| match preview {
                ModePreviewKind::Light => el.child(render_mini_window(false)),
                ModePreviewKind::Dark => el.child(render_mini_window(true)),
                ModePreviewKind::Auto => el.child(
                    h_flex()
                        .size_full()
                        .child(
                            div()
                                .w(px(50.0))
                                .h_full()
                                .overflow_hidden()
                                .child(render_mini_window(false)),
                        )
                        .child(
                            div()
                                .w(px(50.0))
                                .h_full()
                                .flex()
                                .justify_end()
                                .overflow_hidden()
                                .child(render_mini_window(true)),
                        ),
                ),
            });

        ChoiceCard::new(id, label)
            .selected(selected)
            .gap(px(6.0))
            .items_center()
            .cursor_pointer()
            .child(thumb)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(render_radio_dot(selected, pal.accent, pal))
                    .child(
                        div()
                            .text_size(scaled_f32(12.0, cx))
                            .font_medium()
                            .text_color(pal.text)
                            .child(label),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_mode_preview(pref, window, cx);
            }))
    }

    fn render_appearance_page(
        &self,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let r_ctrl = control_radius(cx);
        let r_card = card_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let search_h = scaled_px(px(28.0), cx);

        let search_query = self
            .theme_search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();

        let filtered_themes: Vec<&ThemeCardEntry> = self
            .theme_catalog
            .iter()
            .filter(|entry| match self.theme_filter {
                ThemeFilter::All => true,
                ThemeFilter::Outspike => entry.bucket == ThemeBucket::Outspike,
                ThemeFilter::Light => !entry.mode.is_dark(),
                ThemeFilter::Dark => entry.mode.is_dark(),
            })
            .filter(|entry| {
                search_query.is_empty() || entry.name.to_ascii_lowercase().contains(&search_query)
            })
            .collect();

        let active_dark = self.draft.theme_dark.as_str();
        let active_light = self.draft.theme_light.as_str();
        let row_count = filtered_themes.len().div_ceil(THEME_GRID_COLS);

        let fs_sec_title = scaled_f32(12.2, cx);
        let fs_sec_desc = scaled_f32(11.0, cx);
        let fs_card_name = scaled_f32(11.2, cx);
        let fs_badge = scaled_f32(9.5, cx);

        let mut page = v_flex()
            .w_full()
            .gap_3()
            .pb_2()
            .child(
                // 1. Appearance Mode (Light / Dark / Follow System)
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(fs_sec_title)
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(locale.pick("Appearance Mode", "外观模式")),
                            )
                            .child(
                                div()
                                    .text_size(fs_sec_desc)
                                    .text_color(pal.text_muted)
                                    .child(locale.pick(
                                        "Fixed Light/Dark mode or follow OS appearance automatically.",
                                        "固定浅色/深色主题，或随系统外观自动切换（支持原生标题栏材质同步）。",
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_4()
                            .items_start()
                            .child(self.render_mode_card(
                                "mode-card-light",
                                locale.pick("Light", "浅色"),
                                ModePreviewKind::Light,
                                ThemePreference::Light,
                                pal,
                                cx,
                            ))
                            .child(self.render_mode_card(
                                "mode-card-dark",
                                locale.pick("Dark", "深色"),
                                ModePreviewKind::Dark,
                                ThemePreference::Dark,
                                pal,
                                cx,
                            ))
                            .child(self.render_mode_card(
                                "mode-card-system",
                                locale.pick("Follow System", "跟随系统"),
                                ModePreviewKind::Auto,
                                ThemePreference::System,
                                pal,
                                cx,
                            )),
                    ),
            );

        // 2. Application Icon (macOS only — 4 high-res 3D icons with Channel 1 live Dock preview)
        if cfg!(target_os = "macos") {
            page = page.child(
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(fs_sec_title)
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(locale.pick("Application Icon", "应用图标 (macOS)")),
                            )
                            .child(
                                div()
                                    .text_size(fs_sec_desc)
                                    .text_color(pal.text_muted)
                                    .child(locale.pick(
                                        "Live Dock preview on click; Save Settings persists to Finder & Launchpad.",
                                        "点击即刻实时预览 Dock 图标；点击「保存设置」同步持久化至访达与启动台。",
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .children(AppIcon::ALL.into_iter().map(|icon| {
                                let selected = self.draft.app_icon == icon;
                                let label = app_icon_display_name(icon, locale);
                                let card_id = ElementId::Name(
                                    format!("icon-card-{}", icon.slug()).into(),
                                );
                                let preview_path = format!("icons/previews/{}.png", icon.slug());

                                div().flex_1().min_w_0().child(
                                    ChoiceCard::new(card_id, label)
                                        .selected(selected)
                                        .w_full()
                                        .p_2()
                                        .gap_1p5()
                                        .items_center()
                                        .rounded(r_card)
                                        .bg(if selected {
                                            pal.accent_soft
                                        } else {
                                            pal.bg_elevated
                                        })
                                        .border_2()
                                        .border_color(if selected {
                                            pal.accent
                                        } else {
                                            pal.border
                                        })
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(pal.accent))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.set_icon_preview(icon, window, cx);
                                        }))
                                        .child(
                                            // BC-09: apply `.rounded(...)` directly on `gpui::img(...)`
                                            img(preview_path)
                                                .size(px(64.0))
                                                .rounded(px(14.0))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .child(render_radio_dot(selected, pal.accent, pal))
                                                .child(
                                                    div()
                                                        .text_size(scaled_f32(11.5, cx))
                                                        .font_semibold()
                                                        .text_color(pal.text)
                                                        .child(label),
                                                ),
                                        ),
                                )
                            })),
                    ),
            );
        }

        // 3. Corner Radius + Interface Scale (compact controls placed before the variable-length 48-theme grid)
        let seg_h = scaled_px(px(28.0), cx);
        page = page.child(
            v_flex()
                .w_full()
                .gap_2()
                .p_2p5()
                .rounded(r_card)
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_size(fs_sec_title)
                                        .font_bold()
                                        .text_color(pal.text)
                                        .child(locale.pick("Corner Radius", "控件圆角档位")),
                                )
                                .child(
                                    div()
                                        .text_size(fs_sec_desc)
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "Roundness of buttons, cards, and inputs.",
                                            "统一切换全工作台按钮、卡片、输入框与胶囊圆角风格。",
                                        )),
                                ),
                        )
                        .child(
                            ButtonGroup::new("settings-radius-group")
                                .outline()
                                .child(
                                    Button::new("radius-opt-sharp")
                                        .h(seg_h)
                                        .selected(self.draft.ui_radius == Some(0))
                                        .label(locale.pick("Sharp (0px)", "直角 (0px)"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_radius_preview(Some(0), window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("radius-opt-default")
                                        .h(seg_h)
                                        .selected(self.draft.ui_radius.is_none())
                                        .label(locale.pick("Default", "默认"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_radius_preview(None, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("radius-opt-round")
                                        .h(seg_h)
                                        .selected(self.draft.ui_radius == Some(12))
                                        .label(locale.pick("Round (12px)", "圆润 (12px)"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_radius_preview(Some(12), window, cx);
                                        })),
                                ),
                        ),
                )
                .child(div().w_full().h(px(1.0)).bg(pal.border))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_size(fs_sec_title)
                                        .font_bold()
                                        .text_color(pal.text)
                                        .child(locale.pick("Interface Scale", "界面缩放比例")),
                                )
                                .child(
                                    div()
                                        .text_size(fs_sec_desc)
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "Scale workbench typography and control density.",
                                            "联动缩放全工作台基准字号与交互控件密度。",
                                        )),
                                ),
                        )
                        .child(ButtonGroup::new("settings-scale-group").outline().children(
                            UiScale::ALL.into_iter().map(|scale| {
                                let btn_id =
                                    SharedString::from(format!("scale-opt-{}", scale.percent()));
                                Button::new(btn_id)
                                    .h(seg_h)
                                    .selected(self.draft.ui_scale == scale)
                                    .label(format!("{}%", scale.percent()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_scale_preview(scale, window, cx);
                                    }))
                            }),
                        )),
                ),
        );

        // 4. Color Theme Gallery (Single unified scroll surface: filter pills + live search + 4-col swatch grid)
        page.child(
            v_flex()
                .w_full()
                .gap_2p5()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_size(fs_sec_title)
                                        .font_bold()
                                        .text_color(pal.text)
                                        .child(locale.pick("Color Theme", "配色主题")),
                                )
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(r_pill)
                                        .bg(pal.bg_elevated)
                                        .font_family(mono_font.clone())
                                        .text_size(fs_badge)
                                        .text_color(pal.text_muted)
                                        .child(format!("{}", filtered_themes.len())),
                                ),
                        )
                        .child(
                            div().w(px(200.0)).h(search_h).child(fixed_height_input(
                                Input::new(&self.theme_search_input)
                                    .id("settings-theme-search")
                                    .cleanable(true)
                                    .prefix(Icon::new(IconName::Search).size(px(13.0))),
                                search_h,
                            )),
                        ),
                )
                .child(
                    h_flex().w_full().items_center().gap_1p5().children(
                        [
                            (
                                "theme-filter-all",
                                ThemeFilter::All,
                                locale.pick("All", "全部"),
                            ),
                            ("theme-filter-outspike", ThemeFilter::Outspike, "Outspike"),
                            (
                                "theme-filter-light",
                                ThemeFilter::Light,
                                locale.pick("Light", "浅色"),
                            ),
                            (
                                "theme-filter-dark",
                                ThemeFilter::Dark,
                                locale.pick("Dark", "深色"),
                            ),
                        ]
                        .into_iter()
                        .map(|(id, filter, label)| {
                            Button::new(id)
                                .outline()
                                .xsmall()
                                .h(scaled_px(px(24.0), cx))
                                .selected(self.theme_filter == filter)
                                .label(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.theme_filter = filter;
                                    cx.notify();
                                }))
                        }),
                    ),
                )
                .child(if filtered_themes.is_empty() {
                    div()
                        .w_full()
                        .py_6()
                        .rounded(r_card)
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .text_center()
                        .text_size(fs_sec_desc)
                        .text_color(pal.text_muted)
                        .child(locale.pick("No matching themes found.", "未找到匹配的配色主题。"))
                        .into_any_element()
                } else {
                    v_flex()
                        .w_full()
                        .gap_2()
                        .children((0..row_count).map(|row_ix| {
                            let start = row_ix * THEME_GRID_COLS;
                            h_flex()
                                .w_full()
                                .gap_2()
                                .children((0..THEME_GRID_COLS).map(|col_ix| {
                                    let Some(entry) = filtered_themes.get(start + col_ix) else {
                                        return div().flex_1().min_w_0().into_any_element();
                                    };
                                    let is_selected = if entry.mode.is_dark() {
                                        entry.name.as_ref() == active_dark
                                    } else {
                                        entry.name.as_ref() == active_light
                                    };
                                    let card_id = ElementId::Name(
                                        format!("theme-card-{}", entry.slug).into(),
                                    );
                                    let entry_name = entry.name.clone();
                                    let entry_mode = entry.mode;
                                    let mode_tag = if entry.mode.is_dark() {
                                        locale.pick("Dark", "深")
                                    } else {
                                        locale.pick("Light", "浅")
                                    };

                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            ChoiceCard::new(card_id, entry.name.clone())
                                                .selected(is_selected)
                                                .w_full()
                                                .p(px(7.0))
                                                .gap(px(6.0))
                                                .rounded(r_ctrl)
                                                .bg(if is_selected {
                                                    pal.accent_soft
                                                } else {
                                                    pal.bg_elevated
                                                })
                                                .border_1()
                                                .border_color(if is_selected {
                                                    pal.accent
                                                } else {
                                                    pal.border
                                                })
                                                .cursor_pointer()
                                                .hover(|s| s.border_color(pal.accent))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.select_theme_card(
                                                            entry_name.as_ref(),
                                                            entry_mode,
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child(
                                                    // Swatch preview strip: bg + surface + primary + foreground dot
                                                    h_flex()
                                                        .w_full()
                                                        .h(px(24.0))
                                                        .rounded(r_pill)
                                                        .overflow_hidden()
                                                        .border_1()
                                                        .border_color(pal.border)
                                                        .bg(entry.swatch_bg)
                                                        .p(px(3.0))
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            h_flex()
                                                                .items_center()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    div()
                                                                        .w(px(14.0))
                                                                        .h(px(14.0))
                                                                        .rounded(r_pill)
                                                                        .bg(entry.swatch_surface),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .w(px(22.0))
                                                                        .h(px(10.0))
                                                                        .rounded(r_pill)
                                                                        .bg(entry.swatch_primary),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .size(px(7.0))
                                                                .rounded(px(99.0))
                                                                .bg(entry.swatch_foreground),
                                                        ),
                                                )
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .truncate()
                                                                .text_size(fs_card_name)
                                                                .font_semibold()
                                                                .text_color(pal.text)
                                                                .child(entry.name.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .px(px(4.0))
                                                                .py(px(1.0))
                                                                .rounded(r_pill)
                                                                .bg(pal.bg_panel)
                                                                .font_family(mono_font.clone())
                                                                .text_size(fs_badge)
                                                                .text_color(pal.text_muted)
                                                                .child(mode_tag),
                                                        ),
                                                ),
                                        )
                                        .into_any_element()
                                }))
                        }))
                        .into_any_element()
                }),
        )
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
                                    .child(locale.pick("General & Network", "通用与网络")),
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
                                    .child(locale.pick("Appearance & Icon", "外观与图标")),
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

    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            api_key_input.focus_handle(cx).focus(window, cx);
        }

        // Dynamic locale read on every redraw so in-dialog language toggles refresh immediately
        let locale = cx.global::<GlobalStore>().read(cx).locale;
        let s = locale.strings();
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let dialog_w = (window.viewport_size().width - px(48.0)).min(px(860.0));

        let api_key_for_save = api_key_input.clone();
        let proxy_for_save = proxy_input.clone();
        let my_channel_for_save = my_channel_input.clone();
        let form_for_save = form_view.clone();
        let paths_for_save = paths.clone();
        let committed_for_save = Rc::clone(&committed);
        let initial_icon = initial_snapshot.app_icon;

        let rollback_for_btn = Rc::clone(&rollback_fn);
        let rollback_for_cancel = Rc::clone(&rollback_fn);
        let rollback_for_close = Rc::clone(&rollback_fn);

        dialog
            .centered()
            .title(locale.pick("Outspike Preferences", "Outspike 系统偏好设置"))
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
            .child(form_view.clone())
            .footer(
                DialogFooter::new()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-settings")
                            .outline()
                            .h(ctrl_h)
                            .label(s.action_cancel)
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
                            .label(locale.pick("Save Settings", "保存设置"))
                            .on_click(move |_, window, cx| {
                                committed_for_save.set(true);

                                let raw_key = api_key_for_save.read(cx).value().trim().to_owned();
                                let raw_proxy = proxy_for_save.read(cx).value().trim().to_owned();
                                let raw_my_channel =
                                    my_channel_for_save.read(cx).value().trim().to_owned();
                                let (had_key, env_key_active, mut next_settings) = {
                                    let form = form_for_save.read(cx);
                                    (form.had_stored_key, form.env_key_active, form.draft.clone())
                                };
                                // WIN-BC-06: Preserve empty string "" for OS system proxy auto-detection
                                next_settings.proxy_url = raw_proxy;
                                next_settings.my_channel_handle = raw_my_channel;
                                let has_key_after = env_key_active || !raw_key.is_empty();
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

                                if !env_key_active {
                                    let paths_bg = paths_for_save.clone();
                                    cx.background_executor()
                                        .spawn(async move {
                                            if !raw_key.is_empty() {
                                                let _ = write_youtube_api_key_with_paths(
                                                    &paths_bg, &raw_key,
                                                );
                                            } else if had_key {
                                                let _ =
                                                    delete_youtube_api_key_with_paths(&paths_bg);
                                            }
                                        })
                                        .detach();
                                }

                                let saved_msg = next_locale.pick(
                                    "Settings saved securely.",
                                    "系统设置与外观偏好已安全保存。",
                                );
                                window
                                    .push_notification((NotificationType::Success, saved_msg), cx);
                                window.close_dialog(cx);
                            }),
                    ),
            )
    });
}
