use gpui_kit::{App, WindowAppearance};
use outspike_storage::settings::ThemePreference;
use std::sync::atomic::{AtomicU8, Ordering};

static LAST_APPLIED_APPEARANCE: AtomicU8 = AtomicU8::new(u8::MAX);

/// Returns `true` when running under the headless/GPU first-frame smoke harness (`WIN-BC-05`).
pub fn is_smoke_test() -> bool {
    std::env::var_os("OUTSPIKE_SMOKE_TEST").is_some_and(|v| v == "1")
}

const fn appearance_code(pref: ThemePreference) -> u8 {
    match pref {
        ThemePreference::Dark => 0,
        ThemePreference::Light => 1,
        ThemePreference::System => 2,
    }
}

/// Synchronizes native window chrome appearance (`NSAppearance` on macOS) via `gpui 0.3.0`'s safe
/// `App::set_window_appearance` API with `AtomicU8` idempotency (`TI-BC-05`).
///
/// Zero `unsafe` code; safe no-op on Windows, Linux, isolated test runs, and smoke checks.
pub fn set_app_appearance(pref: ThemePreference, is_isolated: bool, cx: &mut App) {
    if cfg!(test) || is_isolated || is_smoke_test() {
        return;
    }

    let next_code = appearance_code(pref);
    if LAST_APPLIED_APPEARANCE.swap(next_code, Ordering::AcqRel) == next_code {
        return;
    }

    let target = match pref {
        ThemePreference::System => None,
        ThemePreference::Light => Some(WindowAppearance::Light),
        ThemePreference::Dark => Some(WindowAppearance::Dark),
    };
    cx.set_window_appearance(target);
}
