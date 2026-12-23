mod appearance_page;
mod general_page;
mod workbench;

pub use workbench::open_settings_dialog;

use crate::theme::ThemeCardEntry;
use gpui_kit::{Entity, ScrollHandle, SharedString, Subscription, component::input::InputState};
use outspike_core::i18n::Locale;
use outspike_storage::{paths::AppPaths, settings::AppSettings};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SettingsSection {
    #[default]
    General,
    Appearance,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ThemeFilter {
    #[default]
    All,
    Outspike,
    Light,
    Dark,
}

#[derive(Clone, Debug)]
pub(super) enum PingUiState {
    Idle,
    Testing,
    Reachable { latency_ms: u64, http_status: u16 },
    Unreachable { detail: SharedString },
}

pub(super) fn api_key_placeholder(locale: Locale, env_key_active: bool) -> &'static str {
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

pub(super) fn proxy_placeholder(locale: Locale) -> &'static str {
    locale.pick(
        "Empty = System proxy | http://127.0.0.1:7897 | 'none' = direct",
        "留空 = 自动系统代理 | http://127.0.0.1:7897 | none = 强制直连",
    )
}

pub(super) fn my_channel_placeholder(locale: Locale) -> &'static str {
    locale.pick(
        "@yourhandle or UC... channel ID (optional, for Creator Lab benchmarking)",
        "@yourhandle 或 UC... 频道 ID（可选，用于 Creator Lab 个人频道对标）",
    )
}

pub(super) fn theme_search_placeholder(locale: Locale) -> &'static str {
    locale.pick("Search themes...", "搜索主题名称...")
}

pub(super) struct SettingsFormView {
    pub(super) paths: AppPaths,
    pub(super) locale: Locale,
    pub(super) active_section: SettingsSection,
    pub(super) draft: AppSettings,
    pub(super) icon_previewed: Rc<Cell<bool>>,
    pub(super) theme_filter: ThemeFilter,
    pub(super) theme_catalog: Vec<ThemeCardEntry>,
    pub(super) api_key_input: Entity<InputState>,
    pub(super) proxy_input: Entity<InputState>,
    pub(super) my_channel_input: Entity<InputState>,
    pub(super) theme_search_input: Entity<InputState>,
    pub(super) content_scroll_handle: ScrollHandle,
    pub(super) had_stored_key: bool,
    pub(super) env_key_active: bool,
    pub(super) is_isolated_key_file: bool,
    pub(super) ping_state: PingUiState,
    pub(super) cache_bytes: u64,
    pub(super) db_display_path: SharedString,
    pub(super) clearing_cache: bool,
    pub(super) _subscriptions: Vec<Subscription>,
}
