mod appearance_page;
mod general_page;
mod workbench;

pub use workbench::{open_settings_dialog, open_settings_dialog_with_handle};

use crate::theme::{LocalizedOption, ThemeCardEntry};
use gpui_kit::{
    Entity, ScrollHandle, SharedString, Subscription,
    component::{input::InputState, select::SelectState},
};
use outspike_core::i18n::{Locale, tr};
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

pub(super) fn build_settings_locale_options() -> Vec<LocalizedOption<Option<Locale>>> {
    let mut opts = Vec::with_capacity(1 + Locale::ALL.len());
    opts.push(LocalizedOption::dynamic(
        |loc| {
            let sys = crate::detect_system_locale();
            tr::common::follow_system_resolved(loc, sys.native_name()).into()
        },
        None,
    ));
    for candidate in Locale::ALL {
        opts.push(LocalizedOption::fixed(
            candidate.native_name(),
            Some(candidate),
        ));
    }
    opts
}

pub(super) fn find_settings_locale_row(
    options: &[LocalizedOption<Option<Locale>>],
    settings: &AppSettings,
) -> usize {
    let target = if settings.follow_system_locale {
        None
    } else {
        Some(settings.locale)
    };
    options
        .iter()
        .position(|opt| opt.value == target)
        .unwrap_or(0)
}

pub(super) fn api_key_placeholder(locale: Locale, env_key_active: bool) -> &'static str {
    if env_key_active {
        tr::dialogs::settings_api_key_placeholder_env(locale)
    } else {
        tr::dialogs::settings_api_key_placeholder_input(locale)
    }
}

pub(super) fn proxy_placeholder(locale: Locale) -> &'static str {
    tr::dialogs::settings_proxy_placeholder(locale)
}

pub(super) fn my_channel_placeholder(locale: Locale) -> &'static str {
    tr::dialogs::settings_my_channel_placeholder(locale)
}

pub(super) fn theme_search_placeholder(locale: Locale) -> &'static str {
    tr::dialogs::settings_theme_search_placeholder(locale)
}

pub struct SettingsFormView {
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
    pub(super) locale_select: Entity<SelectState<Vec<LocalizedOption<Option<Locale>>>>>,
    pub(super) content_scroll_handle: ScrollHandle,
    pub(super) secret_hydrated: bool,
    pub(super) hydrated_key_value: Option<String>,
    pub(super) had_stored_key: bool,
    pub(super) env_key_active: bool,
    pub(super) is_isolated_key_file: bool,
    pub(super) save_error: Option<SharedString>,
    pub(super) ping_state: PingUiState,
    pub(super) cache_bytes: u64,
    pub(super) db_display_path: SharedString,
    pub(super) clearing_cache: bool,
    pub(super) _subscriptions: Vec<Subscription>,
}
