mod controls;
mod presets;
#[cfg(test)]
mod tests;

pub use controls::{
    LocalizedOption, best_fg_on, card_radius, composite_over, contrast_ratio, control_radius,
    ensure_contrast, fixed_height_input, fixed_select_box, format_bytes_human,
    format_proxy_chip_label, format_reset_countdown, format_with_commas, full_width_select_box,
    legible_tint, pill_radius, relative_luminance, scaled_f32, scaled_px, ui_scale_factor,
};
pub use presets::{
    BUILTIN_OPENLOGI_THEME_JSON, BUILTIN_OUTSPIKE_THEME_JSON, BUILTIN_UPSTREAM_THEME_JSONS,
    OPENLOGI_THEME_NAMES, OUTSPIKE_BRAND_THEME_NAMES, ThemeBucket, ThemeCardEntry,
    all_builtin_theme_jsons, build_theme_card_catalog, register_builtin_themes,
};

use crate::platform::os;
use controls::{mix_hsla, normalize_theme_contrast, shift_lightness};
use gpui_kit::component::{Theme, ThemeColor, ThemeMode, ThemeRegistry};
use gpui_kit::{Anchor, App, Hsla, Pixels, Window, px, rgb, rgba};
use outspike_storage::settings::{
    AppSettings, DEFAULT_DARK_THEME_NAME, DEFAULT_LIGHT_THEME_NAME, ThemePreference, UiScale,
};
use presets::resolve_registered_theme;
use std::rc::Rc;

// ── Layout Chrome Dimensions (100% baseline constants preserved for zero regression) ──

/// Fixed 46px unified macOS immersive titlebar height.
pub const TITLEBAR_HEIGHT: Pixels = px(46.0);
/// Default 236px left sidebar width.
pub const SIDEBAR_DEFAULT_WIDTH: Pixels = px(236.0);
/// Fixed 27px bottom forensic status bar height.
pub const STATUSBAR_HEIGHT: Pixels = px(27.0);
/// Pinned 14px desktop UI rem base (`BC-10`).
pub const DESKTOP_BASE_FONT_SIZE: Pixels = px(14.0);

// ── Design System Control Sizing & Hit-Target Scale ──

/// Unified 30px height rail shared by ALL topbar items at 100% scale.
pub const TOPBAR_CONTROL_HEIGHT: Pixels = px(30.0);
/// Unified 28px toolbar & filter-bar control height at 100% scale.
pub const FILTER_CONTROL_HEIGHT: Pixels = px(28.0);
/// Unified 32px modal form control height at 100% scale.
pub const FORM_CONTROL_HEIGHT: Pixels = px(32.0);
/// Unified 34px primary full-width CTA button height at 100% scale.
pub const PRIMARY_CTA_HEIGHT: Pixels = px(34.0);
/// Unified 34px left sidebar navigation row height at 100% scale.
pub const SIDEBAR_ITEM_HEIGHT: Pixels = px(34.0);
/// Tight 3px vertical gap between adjacent `SidebarMenuItem` rows.
pub const SIDEBAR_ITEM_GAP: Pixels = px(3.0);
/// Standard 6px corner radius across toolbar capsules, inputs, buttons, and select triggers.
pub const CONTROL_RADIUS: Pixels = px(6.0);
/// Standard 10px card corner radius.
pub const CARD_DEFAULT_RADIUS: Pixels = px(10.0);

// ── 24-Field Forensic OutspikePalette (Track 1 Exact + Track 2 Deterministic Derivation) ──

const THUMB_OVERLAY_DARK_HEX: u32 = 0x0a0c_10db;
const THUMB_OVERLAY_CHIP_BASE_HEX: u32 = 0x000a_0c10;
const THUMB_OVERLAY_BORDER_HEX: u32 = 0xffff_ff29;

/// Complete 28-field Outspike design tokens supporting both Track 1 (10 zero-green brand themes)
/// and Track 2 (OpenLogi, 21 upstream theme packs, and user JSON themes).
#[derive(Clone, Copy, Debug)]
pub struct OutspikePalette {
    pub bg_app: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_panel: Hsla,
    pub bg_card: Hsla,
    pub bg_elevated: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_sec: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_fg: Hsla,
    pub accent_soft: Hsla,
    pub hot: Hsla,
    pub hot_badge_fg: Hsla,
    pub mega_bg: Hsla,
    pub streak_bg: Hsla,
    pub streak_fg: Hsla,
    pub spike_badge_bg: Hsla,
    pub spike_badge_fg: Hsla,
    pub cyan: Hsla,
    pub cyan_badge_fg: Hsla,
    pub overlay_hot_fg: Hsla,
    pub overlay_cyan_fg: Hsla,
    pub status_ok: Hsla,
    pub bar_base: Hsla,
    pub thumb_overlay_dark: Hsla,
    pub thumb_overlay_border: Hsla,
}

impl OutspikePalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        if mode.is_dark() {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Resolves the active 24-field palette from `Theme::global(cx)` without breaking call sites.
    ///
    /// - Track 1: returns exact WCAG-calibrated `gpui::rgb` / `rgba` constants for all 10 official Outspike themes.
    /// - Track 2: deterministically derives all 24 fields from the normalized `ThemeColor` while locking
    ///   photo thumbnail overlays to high-contrast dark translucent tokens (`TI-BC-03`).
    pub fn current(cx: &App) -> Self {
        let theme = Theme::global(cx);
        if let Some(brand) = Self::named(theme.theme_name().as_ref()) {
            return brand;
        }
        Self::from_theme_colors(&theme.colors, theme.mode)
    }

    pub fn dark() -> Self {
        Self::cobalt_dark()
    }

    pub fn light() -> Self {
        Self::cobalt_light()
    }

    /// Track 2 deterministic 24-field derivation from a normalized `gpui-component` `ThemeColor` (§5.1.3).
    pub fn from_theme_colors(t: &ThemeColor, mode: ThemeMode) -> Self {
        let is_dark = mode.is_dark();
        let bg_app = t.background.alpha(1.0);

        let raw_sidebar = composite_over(t.sidebar, bg_app);
        let bg_sidebar = if (raw_sidebar.l - bg_app.l).abs() < 0.015 {
            shift_lightness(bg_app, if is_dark { 0.02 } else { -0.03 })
        } else {
            raw_sidebar
        };

        let raw_popover = composite_over(t.popover, bg_app);
        let raw_group = composite_over(t.group_box, bg_app);
        let bg_panel = if (raw_popover.l - bg_app.l).abs() < 0.008 {
            if (raw_group.l - bg_app.l).abs() >= 0.015 {
                raw_group
            } else {
                shift_lightness(bg_app, if is_dark { 0.025 } else { -0.025 })
            }
        } else {
            raw_popover
        };

        let bg_card = if (raw_group.l - bg_app.l).abs() < 0.015 {
            bg_panel
        } else {
            raw_group
        };

        let raw_secondary = composite_over(t.secondary, bg_app);
        let raw_muted = composite_over(t.muted, bg_app);
        let bg_elevated = if (raw_secondary.l - bg_card.l).abs() < 0.015 {
            if (raw_muted.l - bg_card.l).abs() >= 0.015 {
                raw_muted
            } else {
                shift_lightness(bg_card, if is_dark { 0.04 } else { -0.035 })
            }
        } else {
            raw_secondary
        };

        let border = composite_over(t.border, bg_app);
        let text = ensure_contrast(
            t.foreground.alpha(1.0),
            &[bg_app, bg_sidebar, bg_panel, bg_card, bg_elevated],
            4.5,
            is_dark,
        );
        let text_muted = ensure_contrast(
            t.muted_foreground.alpha(1.0),
            &[bg_app, bg_sidebar, bg_panel, bg_card, bg_elevated],
            4.5,
            is_dark,
        );
        let text_sec_raw = mix_hsla(text, text_muted, 0.35);
        let text_sec = legible_tint(text_sec_raw, bg_app, bg_card);

        let accent = ensure_contrast(
            composite_over(t.primary, bg_app),
            &[bg_app, bg_elevated],
            3.0,
            is_dark,
        );
        let accent_hover = composite_over(t.primary_hover, bg_app);
        let accent_fg = best_fg_on(accent, t.primary_foreground);
        let accent_soft = accent.opacity(if is_dark { 0.16 } else { 0.11 });

        let hot = legible_tint(composite_over(t.danger, bg_app), bg_app, bg_elevated);
        let white: Hsla = rgb(0x00ff_ffff).into();
        let mega_bg = ensure_contrast(
            composite_over(t.danger, bg_app),
            &[white],
            3.5,
            false, // darken until white text on mega_bg achieves >= 3.5:1
        );

        let raw_warn = composite_over(t.warning, bg_app);
        let streak_bg = if raw_warn.s < 0.1 {
            rgb(0x00fb_bf24).into()
        } else {
            raw_warn
        };
        let streak_ink = best_fg_on(streak_bg, t.warning_foreground);

        let spike_badge_bg = accent;
        let spike_badge_ink = best_fg_on(spike_badge_bg, accent_fg);

        let raw_cyan = composite_over(t.cyan, bg_app);
        let safe_cyan = if raw_cyan.s > 0.08 && (0.18..=0.47).contains(&raw_cyan.h) {
            rgb(if is_dark { 0x0038_bdf8 } else { 0x0002_84c7 }).into()
        } else {
            raw_cyan
        };
        let cyan = legible_tint(safe_cyan, bg_app, bg_elevated);
        let raw_ok = composite_over(t.success, bg_app);
        let status_ok = if raw_ok.s > 0.08 && (0.18..=0.47).contains(&raw_ok.h) {
            cyan
        } else {
            let tinted = legible_tint(raw_ok, bg_app, bg_elevated);
            if tinted.s > 0.08 && (0.18..=0.47).contains(&tinted.h) {
                cyan
            } else {
                tinted
            }
        };
        let hot_badge_fg = best_fg_on(hot, white);
        let cyan_badge_fg = best_fg_on(cyan, white);
        let overlay_chip_bg: Hsla = rgb(THUMB_OVERLAY_CHIP_BASE_HEX).into();
        let overlay_hot_fg = ensure_contrast(hot, &[overlay_chip_bg], 4.5, true);
        let overlay_cyan_fg = ensure_contrast(cyan, &[overlay_chip_bg], 4.5, true);

        let bar_base = composite_over(
            text_muted.opacity(if is_dark { 0.45 } else { 0.55 }),
            bg_elevated,
        );

        Self {
            bg_app,
            bg_sidebar,
            bg_panel,
            bg_card,
            bg_elevated,
            border,
            text,
            text_sec,
            text_muted,
            accent,
            accent_hover,
            accent_fg,
            accent_soft,
            hot,
            hot_badge_fg,
            mega_bg,
            streak_bg,
            streak_fg: streak_ink,
            spike_badge_bg,
            spike_badge_fg: spike_badge_ink,
            cyan,
            cyan_badge_fg,
            overlay_hot_fg,
            overlay_cyan_fg,
            status_ok,
            bar_base,
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }
}

/// Applies Track 1 exact brand colors into `Theme` with `TI-BC-04` solid vs translucent decoupling.
fn apply_outspike_brand_colors(theme: &mut Theme, pal: &OutspikePalette, is_dark: bool) {
    let status_fg: Hsla = if is_dark {
        pal.bg_app
    } else {
        rgb(0x00ff_ffff).into()
    };

    theme.colors.background = pal.bg_app;
    theme.colors.foreground = pal.text;
    theme.colors.border = pal.border;
    theme.colors.input = pal.border;
    theme.colors.ring = pal.accent;
    theme.colors.caret = pal.accent;

    theme.colors.group_box = pal.bg_card;
    theme.colors.group_box_foreground = pal.text;
    theme.colors.popover = pal.bg_panel;
    theme.colors.popover_foreground = pal.text;
    theme.colors.list = pal.bg_panel;
    theme.colors.list_hover = pal.bg_elevated;
    theme.colors.list_active = pal.accent_soft;
    theme.colors.list_active_border = pal.accent;

    theme.colors.primary = pal.accent;
    theme.colors.primary_hover = pal.accent_hover;
    theme.colors.primary_active = pal.accent_hover;
    theme.colors.primary_foreground = pal.accent_fg;
    theme.colors.button_primary = pal.accent;
    theme.colors.button_primary_hover = pal.accent_hover;
    theme.colors.button_primary_active = pal.accent_hover;
    theme.colors.button_primary_foreground = pal.accent_fg;

    theme.colors.secondary = pal.bg_elevated;
    theme.colors.secondary_hover = pal.border;
    theme.colors.secondary_active = pal.border;
    theme.colors.secondary_foreground = pal.text;
    theme.colors.button = pal.bg_panel;
    theme.colors.button_hover = pal.bg_elevated;
    theme.colors.button_active = pal.bg_elevated;
    theme.colors.button_foreground = pal.text;

    theme.colors.muted = pal.bg_elevated;
    theme.colors.muted_foreground = pal.text_muted;
    // TI-BC-04: solid interactive accent paired with high-contrast foreground
    theme.colors.accent = pal.accent;
    theme.colors.accent_foreground = pal.accent_fg;

    // Zero-green semantic projection for Outspike brand themes
    theme.colors.info = pal.cyan;
    theme.colors.info_foreground = pal.cyan_badge_fg;
    theme.colors.success = pal.status_ok;
    theme.colors.success_hover = pal.accent;
    theme.colors.success_active = pal.accent_hover;
    theme.colors.success_foreground = best_fg_on(pal.status_ok, status_fg);
    theme.colors.button_success = pal.accent;
    theme.colors.button_success_hover = pal.accent_hover;
    theme.colors.button_success_active = pal.accent_hover;
    theme.colors.button_success_foreground = pal.accent_fg;
    theme.colors.danger = pal.mega_bg;
    theme.colors.danger_foreground = rgb(0x00ff_ffff).into();
    theme.colors.warning = pal.streak_bg;
    theme.colors.warning_foreground = pal.streak_fg;
    theme.colors.green = pal.status_ok;
    theme.colors.green_light = pal.cyan;
    theme.colors.chart_bullish = pal.status_ok;
    theme.colors.chart_bearish = pal.hot;

    // TI-BC-04: soft translucent sidebar highlight paired with high-contrast pal.text
    theme.colors.sidebar = pal.bg_sidebar;
    theme.colors.sidebar_foreground = pal.text_sec;
    theme.colors.sidebar_border = pal.border;
    theme.colors.sidebar_accent = pal.accent_soft;
    theme.colors.sidebar_accent_foreground = pal.text;
    theme.colors.sidebar_primary = pal.accent;
    theme.colors.sidebar_primary_foreground = pal.accent_fg;

    theme.colors.title_bar = pal.bg_sidebar;
    theme.colors.title_bar_border = pal.border;
    theme.colors.status_bar = pal.bg_sidebar;
    theme.colors.status_bar_border = pal.border;

    theme.colors.tab_bar = pal.bg_sidebar;
    theme.colors.tab_bar_segmented = pal.bg_elevated;
    theme.colors.tab = pal.bg_sidebar;
    theme.colors.tab_foreground = pal.text_sec;
    theme.colors.tab_active = pal.bg_panel;
    theme.colors.tab_active_foreground = pal.text;
}

// ── Theme Mode Resolution & Authoritative Application Pipeline (TI-BC-02) ──

/// Resolves a `ThemePreference` to a concrete `ThemeMode` using the live window or app appearance.
pub fn resolve_theme_mode(pref: ThemePreference, window: Option<&Window>, cx: &App) -> ThemeMode {
    match pref {
        ThemePreference::Dark => ThemeMode::Dark,
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::System => window
            .map_or_else(|| cx.window_appearance(), Window::appearance)
            .into(),
    }
}

pub fn theme_mode_from_pref(pref: ThemePreference) -> ThemeMode {
    match pref {
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark | ThemePreference::System => ThemeMode::Dark,
    }
}

pub fn pref_from_theme_mode(mode: ThemeMode) -> ThemePreference {
    if mode.is_dark() {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    }
}

/// Single authoritative theme application entry point (`TI-BC-02`).
///
/// Handles cold start, OS appearance change, global shortcut toggle, and live SettingsDialog preview/rollback:
/// 1. Synchronizes macOS `NSAppearance` safely via `platform::os::set_app_appearance`;
/// 2. Resolves effective `ThemeMode` and binds `light_theme` / `dark_theme` from `ThemeRegistry`;
/// 3. Runs `Theme::change`, followed by a single `Theme::update(cx, ...)` that executes Track 1 or Track 2,
///    restores `14px * scale` typography, unconditionally resets `radius` / `radius_lg` / `shadow` / `window_radius`,
///    and locks BottomRight Toast margins above StatusBar (`BC-10`).
pub fn apply_from_settings(
    settings: &AppSettings,
    is_isolated: bool,
    window: Option<&mut Window>,
    cx: &mut App,
) -> ThemeMode {
    // 1. Sync native appearance first so System reads true OS appearance rather than stale override
    os::set_app_appearance(settings.theme, is_isolated, cx);

    // 2. Resolve effective dark/light mode
    let resolved_mode = resolve_theme_mode(settings.theme, window.as_deref(), cx);

    // 3. Resolve ThemeConfig Rc handles for both dark & light slots
    let (light_cfg, dark_cfg) = {
        let registry = ThemeRegistry::global(cx);
        let light = resolve_registered_theme(
            registry,
            &settings.theme_light,
            DEFAULT_LIGHT_THEME_NAME,
            ThemeMode::Light,
        );
        let dark = resolve_registered_theme(
            registry,
            &settings.theme_dark,
            DEFAULT_DARK_THEME_NAME,
            ThemeMode::Dark,
        );
        (light, dark)
    };

    let active_cfg = if resolved_mode.is_dark() {
        Rc::clone(&dark_cfg)
    } else {
        Rc::clone(&light_cfg)
    };

    {
        let theme_mut = Theme::global_mut(cx);
        theme_mut.light_theme = light_cfg;
        theme_mut.dark_theme = dark_cfg;
    }
    Theme::change(resolved_mode, None, cx);

    // 4. Single Theme::update -> reconciles ThemeTokens + sync_base(cx) + refresh_windows()
    let scale = settings.ui_scale.factor();
    let ui_radius_override = settings.ui_radius;
    let active_name = active_cfg.name.clone();
    let cfg_radius = active_cfg.radius;
    let cfg_radius_lg = active_cfg.radius_lg;
    let cfg_shadow = active_cfg.shadow;
    let cfg_window_radius = active_cfg.window_radius;

    Theme::update(cx, |theme| {
        if let Some(brand_pal) = OutspikePalette::named(active_name.as_ref()) {
            apply_outspike_brand_colors(theme, &brand_pal, resolved_mode.is_dark());
        } else {
            normalize_theme_contrast(theme);
        }

        // BC-10: Restore 14px * scale desktop rem base
        theme.font_size = px(DESKTOP_BASE_FONT_SIZE.as_f32() * scale);
        theme.mono_font_size = px(13.0 * scale);

        // TI-BC-02: Unconditionally set/reset radius, radius_lg, shadow, and window_radius
        match ui_radius_override {
            Some(0) => {
                theme.radius = px(0.0);
                theme.radius_lg = px(0.0);
            }
            Some(r) => {
                let r_f = f32::from(r.min(16));
                theme.radius = px(r_f);
                theme.radius_lg = px((r_f + 2.0).min(16.0));
            }
            None => {
                theme.radius = cfg_radius.map_or(CONTROL_RADIUS, |v| px(v as f32));
                theme.radius_lg = cfg_radius_lg.map_or(CARD_DEFAULT_RADIUS, |v| px(v as f32));
            }
        }
        theme.shadow = cfg_shadow.unwrap_or(true);
        theme.window_radius = cfg_window_radius.map_or(px(0.0), |v| px(v as f32));

        // Keep notifications docked above the StatusBar so they never obscure top-right controls
        let scaled_sb_h = if (scale - 1.0).abs() < 0.001 {
            STATUSBAR_HEIGHT
        } else {
            px((STATUSBAR_HEIGHT.as_f32() * scale).round())
        };
        theme.notification.placement = Anchor::BottomRight;
        theme.notification.margins.bottom = scaled_sb_h + px(8.0);
    });

    if let Some(w) = window {
        w.set_rem_size(Theme::global(cx).font_size);
    }

    resolved_mode
}

/// Backward-compatible helper applying Outspike's default Cobalt Dark or Light theme.
pub fn apply_outspike_theme(mode: ThemeMode, cx: &mut App) {
    let settings = AppSettings {
        theme: pref_from_theme_mode(mode),
        ui_scale: UiScale::Normal,
        ..AppSettings::default()
    };
    let _ = apply_from_settings(&settings, true, None, cx);
}
