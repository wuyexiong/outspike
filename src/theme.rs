use crate::platform::os;
use gpui_kit::component::{
    Theme, ThemeColor, ThemeConfig, ThemeMode, ThemeRegistry, try_parse_color,
};
use gpui_kit::{
    Anchor, App, Div, Hsla, IntoElement, ParentElement as _, Pixels, Rgba, SharedString,
    Styled as _, Window, div, px, rgb, rgba,
};
use outspike_core::i18n::Locale;
use outspike_storage::{
    paths::AppPaths,
    settings::{
        AppSettings, DEFAULT_DARK_THEME_NAME, DEFAULT_LIGHT_THEME_NAME, ThemePreference, UiScale,
    },
};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

// ── Embedded Built-in Theme Assets (23 JSON packs, zero external runtime path dependency) ──

pub const BUILTIN_OUTSPIKE_THEME_JSON: &str = include_str!("../themes/outspike.json");
pub const BUILTIN_OPENLOGI_THEME_JSON: &str = include_str!("../themes/openlogi.json");

pub const BUILTIN_UPSTREAM_THEME_JSONS: &[(&str, &str)] = &[
    (
        "upstream/adventure.json",
        include_str!("../themes/upstream/adventure.json"),
    ),
    (
        "upstream/alduin.json",
        include_str!("../themes/upstream/alduin.json"),
    ),
    (
        "upstream/asciinema.json",
        include_str!("../themes/upstream/asciinema.json"),
    ),
    (
        "upstream/aurora.json",
        include_str!("../themes/upstream/aurora.json"),
    ),
    (
        "upstream/ayu.json",
        include_str!("../themes/upstream/ayu.json"),
    ),
    (
        "upstream/catppuccin.json",
        include_str!("../themes/upstream/catppuccin.json"),
    ),
    (
        "upstream/everforest.json",
        include_str!("../themes/upstream/everforest.json"),
    ),
    (
        "upstream/fahrenheit.json",
        include_str!("../themes/upstream/fahrenheit.json"),
    ),
    (
        "upstream/flexoki.json",
        include_str!("../themes/upstream/flexoki.json"),
    ),
    (
        "upstream/gruvbox.json",
        include_str!("../themes/upstream/gruvbox.json"),
    ),
    (
        "upstream/harper.json",
        include_str!("../themes/upstream/harper.json"),
    ),
    (
        "upstream/hybrid.json",
        include_str!("../themes/upstream/hybrid.json"),
    ),
    (
        "upstream/jellybeans.json",
        include_str!("../themes/upstream/jellybeans.json"),
    ),
    (
        "upstream/kibble.json",
        include_str!("../themes/upstream/kibble.json"),
    ),
    (
        "upstream/macos-classic.json",
        include_str!("../themes/upstream/macos-classic.json"),
    ),
    (
        "upstream/mellifluous.json",
        include_str!("../themes/upstream/mellifluous.json"),
    ),
    (
        "upstream/molokai.json",
        include_str!("../themes/upstream/molokai.json"),
    ),
    (
        "upstream/solarized.json",
        include_str!("../themes/upstream/solarized.json"),
    ),
    (
        "upstream/spaceduck.json",
        include_str!("../themes/upstream/spaceduck.json"),
    ),
    (
        "upstream/tokyonight.json",
        include_str!("../themes/upstream/tokyonight.json"),
    ),
    (
        "upstream/twilight.json",
        include_str!("../themes/upstream/twilight.json"),
    ),
];

/// Display-ordered catalog of Outspike's 10 official zero-green brand themes.
pub const OUTSPIKE_BRAND_THEME_NAMES: [&str; 10] = [
    "Outspike Cobalt Dark",
    "Outspike Cobalt Light",
    "Outspike Amber Ice Dark",
    "Outspike Amber Ice Light",
    "Outspike Indigo Dark",
    "Outspike Indigo Light",
    "Outspike Flame Dark",
    "Outspike Flame Light",
    "Outspike Monochrome Dark",
    "Outspike Monochrome Light",
];

pub const OPENLOGI_THEME_NAMES: [&str; 2] = ["OpenLogi Dark", "OpenLogi Light"];

/// Returns all 23 embedded built-in theme JSON packs (`(label, json_str)`).
pub fn all_builtin_theme_jsons() -> Vec<(&'static str, &'static str)> {
    let mut packs = Vec::with_capacity(2 + BUILTIN_UPSTREAM_THEME_JSONS.len());
    packs.push(("outspike.json", BUILTIN_OUTSPIKE_THEME_JSON));
    packs.push(("openlogi.json", BUILTIN_OPENLOGI_THEME_JSON));
    packs.extend_from_slice(BUILTIN_UPSTREAM_THEME_JSONS);
    packs
}

// ── Layout Chrome Dimensions (100% baseline constants preserved for zero regression) ──

/// Fixed 46px unified macOS immersive titlebar height (`docs/ui-prototype.html`).
pub const TITLEBAR_HEIGHT: Pixels = px(46.0);
/// Default 236px left sidebar width (`docs/ui-prototype.html`).
pub const SIDEBAR_DEFAULT_WIDTH: Pixels = px(236.0);
/// Default 420px right teardown inspector width (`docs/ui-prototype.html`).
pub const INSPECTOR_DEFAULT_WIDTH: Pixels = px(420.0);
/// Fixed 40px section header height (Right Teardown Inspector header).
pub const PANEL_HEADER_HEIGHT: Pixels = px(40.0);
/// Fixed 27px bottom forensic status bar height (`docs/ui-prototype.html`).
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

// ── Dynamic Scale & Corner Radius Helpers (§5.2) ──

/// Derives the active UI scale multiplier (`0.90..=1.25`) directly from `Theme::global(cx).font_size`.
pub fn ui_scale_factor(cx: &App) -> f32 {
    (Theme::global(cx).font_size.as_f32() / DESKTOP_BASE_FONT_SIZE.as_f32()).clamp(0.90, 1.25)
}

/// Scales a pixel value with exact identity at `100%` (`UiScale::Normal`) and rounded pixels otherwise.
pub fn scaled_px(base: Pixels, cx: &App) -> Pixels {
    let factor = ui_scale_factor(cx);
    if (factor - 1.0).abs() < 0.001 {
        base
    } else {
        px((base.as_f32() * factor).round())
    }
}

/// Scales a raw `f32` font/spacing token with exact identity at `100%` (`UiScale::Normal`).
pub fn scaled_f32(base: f32, cx: &App) -> Pixels {
    let factor = ui_scale_factor(cx);
    if (factor - 1.0).abs() < 0.001 {
        px(base)
    } else {
        px((base * factor * 2.0).round() / 2.0)
    }
}

/// Returns the active general control radius (`Sharp = 0px` / `Default = 6px` / `Round = 12px`).
pub fn control_radius(cx: &App) -> Pixels {
    Theme::global(cx).radius
}

/// Returns the active card/container radius (`Sharp = 0px` / `Default = 10px` / `Round = 14px`).
pub fn card_radius(cx: &App) -> Pixels {
    Theme::global(cx).radius_lg
}

/// Returns a scaled badge/pill radius that snaps cleanly to `0px` in `Sharp` mode (`TI-BC-02`).
pub fn pill_radius(base: f32, cx: &App) -> Pixels {
    let ctrl = Theme::global(cx).radius.as_f32();
    if ctrl <= 0.01 {
        px(0.0)
    } else if (ctrl - CONTROL_RADIUS.as_f32()).abs() < 0.01 {
        px(base)
    } else {
        px((base * (ctrl / CONTROL_RADIUS.as_f32())).clamp(2.0, 99.0))
    }
}

/// Wraps a `gpui-kit` `Select` in an explicit fixed-dimension box (`width` x `height`, `flex_shrink_0`).
pub fn fixed_select_box(width: Pixels, height: Pixels, select: impl IntoElement) -> Div {
    div().w(width).h(height).flex_shrink_0().child(select)
}

/// Wraps a full-width `gpui-kit` `Select` in an explicit fixed-height box (`100%` x `height`).
pub fn full_width_select_box(height: Pixels, select: impl IntoElement) -> Div {
    div().w_full().h(height).flex_shrink_0().child(select)
}

/// Applies an exact single-line pixel height to a `gpui-kit` `Input`.
pub fn fixed_height_input(
    input: gpui_kit::component::input::Input,
    height: Pixels,
) -> gpui_kit::component::input::Input {
    gpui_kit::Styled::h(input, height)
}

// ── 24-Field Forensic OutspikePalette (Track 1 Exact + Track 2 Deterministic Derivation) ──

const THUMB_OVERLAY_DARK_HEX: u32 = 0x0a0c_10db;
const THUMB_OVERLAY_BORDER_HEX: u32 = 0xffff_ff29;

/// Complete 24-field Outspike design tokens supporting both Track 1 (10 zero-green brand themes)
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
    pub mega_bg: Hsla,
    pub streak_bg: Hsla,
    pub streak_fg: Hsla,
    pub spike_badge_bg: Hsla,
    pub spike_badge_fg: Hsla,
    pub cyan: Hsla,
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

    /// Looks up one of Outspike's 10 official zero-green brand palettes by exact theme name.
    pub fn named(theme_name: &str) -> Option<Self> {
        match theme_name {
            "Outspike Cobalt Dark" => Some(Self::cobalt_dark()),
            "Outspike Amber Ice Dark" => Some(Self::amber_ice_dark()),
            "Outspike Indigo Dark" => Some(Self::indigo_dark()),
            "Outspike Flame Dark" => Some(Self::flame_dark()),
            "Outspike Monochrome Dark" => Some(Self::monochrome_dark()),
            "Outspike Cobalt Light" => Some(Self::cobalt_light()),
            "Outspike Amber Ice Light" => Some(Self::amber_ice_light()),
            "Outspike Indigo Light" => Some(Self::indigo_light()),
            "Outspike Flame Light" => Some(Self::flame_light()),
            "Outspike Monochrome Light" => Some(Self::monochrome_light()),
            _ => None,
        }
    }

    pub fn dark() -> Self {
        Self::cobalt_dark()
    }

    pub fn light() -> Self {
        Self::cobalt_light()
    }

    pub fn cobalt_dark() -> Self {
        Self {
            bg_app: rgb(0x000c_0e12).into(),
            bg_sidebar: rgb(0x0010_1318).into(),
            bg_panel: rgb(0x0014_1820).into(),
            bg_card: rgb(0x0017_1c25).into(),
            bg_elevated: rgb(0x001e_2530).into(),
            border: rgb(0x0025_2d3b).into(),
            text: rgb(0x00ee_f2f7).into(),
            text_sec: rgb(0x009a_a6ba).into(),
            text_muted: rgb(0x007f_8ea3).into(),
            accent: rgb(0x003b_82f6).into(),
            accent_hover: rgb(0x0025_63eb).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0x3b82_f624).into(),
            hot: rgb(0x00ff_5a36).into(),
            mega_bg: rgb(0x00ff_5226).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x0025_63eb).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0038_bdf8).into(),
            status_ok: rgb(0x0038_bdf8).into(),
            bar_base: rgb(0x003b_4559).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn amber_ice_dark() -> Self {
        Self {
            bg_app: rgb(0x000b_0c0f).into(),
            bg_sidebar: rgb(0x000f_1116).into(),
            bg_panel: rgb(0x0014_161d).into(),
            bg_card: rgb(0x0017_1a22).into(),
            bg_elevated: rgb(0x001f_232e).into(),
            border: rgb(0x0028_2e3c).into(),
            text: rgb(0x00f1_f3f7).into(),
            text_sec: rgb(0x009c_a5b8).into(),
            text_muted: rgb(0x0080_8ba0).into(),
            accent: rgb(0x00f5_9e0b).into(),
            accent_hover: rgb(0x00d9_7706).into(),
            accent_fg: rgb(0x000b_0c0f).into(),
            accent_soft: rgba(0xf59e_0b26).into(),
            hot: rgb(0x00ff_6b2c).into(),
            mega_bg: rgb(0x00ea_580c).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x0003_69a1).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0038_bdf8).into(),
            status_ok: rgb(0x0038_bdf8).into(),
            bar_base: rgb(0x002e_475c).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn indigo_dark() -> Self {
        Self {
            bg_app: rgb(0x000b_0c10).into(),
            bg_sidebar: rgb(0x000f_1016).into(),
            bg_panel: rgb(0x0014_1620).into(),
            bg_card: rgb(0x0018_1a26).into(),
            bg_elevated: rgb(0x0020_2334).into(),
            border: rgb(0x0029_2d42).into(),
            text: rgb(0x00ee_f0f8).into(),
            text_sec: rgb(0x0098_a0be).into(),
            text_muted: rgb(0x0082_8aa8).into(),
            accent: rgb(0x005b_5ce6).into(),
            accent_hover: rgb(0x004f_46e5).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0x5b5c_e629).into(),
            hot: rgb(0x00ff_5a36).into(),
            mega_bg: rgb(0x00f4_3f5e).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x004f_46e5).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0038_bdf8).into(),
            status_ok: rgb(0x0081_8cf8).into(),
            bar_base: rgb(0x0038_3d56).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn flame_dark() -> Self {
        Self {
            bg_app: rgb(0x000c_0d10).into(),
            bg_sidebar: rgb(0x0011_1217).into(),
            bg_panel: rgb(0x0016_181f).into(),
            bg_card: rgb(0x0019_1c24).into(),
            bg_elevated: rgb(0x0022_2631).into(),
            border: rgb(0x002b_303d).into(),
            text: rgb(0x00f2_f1f0).into(),
            text_sec: rgb(0x00a2_a6b3).into(),
            text_muted: rgb(0x0086_8d9e).into(),
            accent: rgb(0x00ff_5a36).into(),
            accent_hover: rgb(0x00ea_431f).into(),
            accent_fg: rgb(0x000c_0d10).into(),
            accent_soft: rgba(0xff5a_3626).into(),
            hot: rgb(0x00ff_5a36).into(),
            mega_bg: rgb(0x00ff_3b1d).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x00b4_5309).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0038_bdf8).into(),
            status_ok: rgb(0x0038_bdf8).into(),
            bar_base: rgb(0x003b_4252).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn monochrome_dark() -> Self {
        Self {
            bg_app: rgb(0x0009_090b).into(),
            bg_sidebar: rgb(0x000e_0e11).into(),
            bg_panel: rgb(0x0013_1317).into(),
            bg_card: rgb(0x0017_171c).into(),
            bg_elevated: rgb(0x0020_2027).into(),
            border: rgb(0x0027_272f).into(),
            text: rgb(0x00fa_fafa).into(),
            text_sec: rgb(0x00a1_a1aa).into(),
            text_muted: rgb(0x008a_8a95).into(),
            accent: rgb(0x00f4_f4f5).into(),
            accent_hover: rgb(0x00d4_d4d8).into(),
            accent_fg: rgb(0x0009_090b).into(),
            accent_soft: rgba(0xf4f4_f51f).into(),
            hot: rgb(0x00ff_5a36).into(),
            mega_bg: rgb(0x00ff_5226).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x0027_272a).into(),
            spike_badge_fg: rgb(0x00fa_fafa).into(),
            cyan: rgb(0x0038_bdf8).into(),
            status_ok: rgb(0x0038_bdf8).into(),
            bar_base: rgb(0x003f_3f46).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn cobalt_light() -> Self {
        Self {
            bg_app: rgb(0x00f3_f5f8).into(),
            bg_sidebar: rgb(0x00eb_eef3).into(),
            bg_panel: rgb(0x00ff_ffff).into(),
            bg_card: rgb(0x00ff_ffff).into(),
            bg_elevated: rgb(0x00f1_f4f9).into(),
            border: rgb(0x00d7_dde8).into(),
            text: rgb(0x0011_1620).into(),
            text_sec: rgb(0x004e_5a6e).into(),
            text_muted: rgb(0x0059_6579).into(),
            accent: rgb(0x0025_63eb).into(),
            accent_hover: rgb(0x001d_4ed8).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0x2563_eb1a).into(),
            hot: rgb(0x00ea_431f).into(),
            mega_bg: rgb(0x00e0_3e1a).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x0025_63eb).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0002_84c7).into(),
            status_ok: rgb(0x0002_84c7).into(),
            bar_base: rgb(0x0094_a3b8).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn amber_ice_light() -> Self {
        Self {
            bg_app: rgb(0x00f5_f5f7).into(),
            bg_sidebar: rgb(0x00ec_eef2).into(),
            bg_panel: rgb(0x00ff_ffff).into(),
            bg_card: rgb(0x00ff_ffff).into(),
            bg_elevated: rgb(0x00f2_f4f8).into(),
            border: rgb(0x00da_dfe8).into(),
            text: rgb(0x0013_161c).into(),
            text_sec: rgb(0x0052_5b6a).into(),
            text_muted: rgb(0x005c_6474).into(),
            accent: rgb(0x00b4_5309).into(),
            accent_hover: rgb(0x0092_400e).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0xd977_061c).into(),
            hot: rgb(0x00ea_580c).into(),
            mega_bg: rgb(0x00c2_410c).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x0003_69a1).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0002_84c7).into(),
            status_ok: rgb(0x0002_84c7).into(),
            bar_base: rgb(0x0094_a3b8).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn indigo_light() -> Self {
        Self {
            bg_app: rgb(0x00f4_f4f9).into(),
            bg_sidebar: rgb(0x00ec_ecf4).into(),
            bg_panel: rgb(0x00ff_ffff).into(),
            bg_card: rgb(0x00ff_ffff).into(),
            bg_elevated: rgb(0x00f1_f2f9).into(),
            border: rgb(0x00d8_daf0).into(),
            text: rgb(0x0012_1324).into(),
            text_sec: rgb(0x0050_5472).into(),
            text_muted: rgb(0x005b_607b).into(),
            accent: rgb(0x004f_46e5).into(),
            accent_hover: rgb(0x0043_38ca).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0x4f46_e51a).into(),
            hot: rgb(0x00e1_1d48).into(),
            mega_bg: rgb(0x00e1_1d48).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x004f_46e5).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0002_84c7).into(),
            status_ok: rgb(0x004f_46e5).into(),
            bar_base: rgb(0x0094_a3b8).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn flame_light() -> Self {
        Self {
            bg_app: rgb(0x00f6_f5f4).into(),
            bg_sidebar: rgb(0x00ee_ecea).into(),
            bg_panel: rgb(0x00ff_ffff).into(),
            bg_card: rgb(0x00ff_ffff).into(),
            bg_elevated: rgb(0x00f3_f2f0).into(),
            border: rgb(0x00de_dad5).into(),
            text: rgb(0x0018_1615).into(),
            text_sec: rgb(0x005c_5752).into(),
            text_muted: rgb(0x0066_605b).into(),
            accent: rgb(0x00c8_3212).into(),
            accent_hover: rgb(0x009a_240b).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0xea43_1f1a).into(),
            hot: rgb(0x00c8_3212).into(),
            mega_bg: rgb(0x00dc_2626).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x00b4_5309).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0002_84c7).into(),
            status_ok: rgb(0x0002_84c7).into(),
            bar_base: rgb(0x0094_a3b8).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }

    pub fn monochrome_light() -> Self {
        Self {
            bg_app: rgb(0x00f6_f6f7).into(),
            bg_sidebar: rgb(0x00ed_edf0).into(),
            bg_panel: rgb(0x00ff_ffff).into(),
            bg_card: rgb(0x00ff_ffff).into(),
            bg_elevated: rgb(0x00f3_f3f6).into(),
            border: rgb(0x00dc_dce2).into(),
            text: rgb(0x0009_090b).into(),
            text_sec: rgb(0x0052_525b).into(),
            text_muted: rgb(0x005b_5b64).into(),
            accent: rgb(0x0018_181b).into(),
            accent_hover: rgb(0x0027_272a).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0x1818_1b14).into(),
            hot: rgb(0x00ea_431f).into(),
            mega_bg: rgb(0x00e0_3e1a).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            spike_badge_bg: rgb(0x0018_181b).into(),
            spike_badge_fg: rgb(0x00ff_ffff).into(),
            cyan: rgb(0x0002_84c7).into(),
            status_ok: rgb(0x0002_84c7).into(),
            bar_base: rgb(0x00a1_a1aa).into(),
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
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
                shift_lightness(bg_app, if is_dark { 0.025 } else { 0.03 })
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

        let cyan = legible_tint(composite_over(t.cyan, bg_app), bg_app, bg_elevated);
        let status_ok = legible_tint(composite_over(t.success, bg_app), bg_app, bg_elevated);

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
            mega_bg,
            streak_bg,
            streak_fg: streak_ink,
            spike_badge_bg,
            spike_badge_fg: spike_badge_ink,
            cyan,
            status_ok,
            bar_base,
            thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
            thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
        }
    }
}

// ── WCAG 2.1 Color Math & Self-Healing Engine ──

fn linearize_srgb(channel: f32) -> f32 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes sRGB relative luminance (`0.0..=1.0`) per WCAG 2.1.
pub fn relative_luminance(color: Hsla) -> f32 {
    let rgba: Rgba = color.into();
    0.2126 * linearize_srgb(rgba.r)
        + 0.7152 * linearize_srgb(rgba.g)
        + 0.0722 * linearize_srgb(rgba.b)
}

/// Composites `fg` (possibly translucent) over an opaque `bg`.
pub fn composite_over(fg: Hsla, bg: Hsla) -> Hsla {
    let f: Rgba = fg.into();
    let b: Rgba = bg.into();
    let a = f.a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    Rgba {
        r: (f.r * a + b.r * inv).clamp(0.0, 1.0),
        g: (f.g * a + b.g * inv).clamp(0.0, 1.0),
        b: (f.b * a + b.b * inv).clamp(0.0, 1.0),
        a: 1.0,
    }
    .into()
}

/// Computes WCAG 2.1 contrast ratio (`1.0..=21.0`) between `fg` (composited onto `bg`) and `bg`.
pub fn contrast_ratio(fg: Hsla, bg: Hsla) -> f32 {
    let eff_fg = if fg.a < 0.999 {
        composite_over(fg, bg)
    } else {
        fg
    };
    let l1 = relative_luminance(eff_fg);
    let l2 = relative_luminance(bg);
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

fn shift_lightness(mut color: Hsla, delta: f32) -> Hsla {
    color.l = (color.l + delta).clamp(0.0, 1.0);
    color.a = 1.0;
    color
}

fn mix_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let fa: Rgba = a.into();
    let fb: Rgba = b.into();
    let w = t.clamp(0.0, 1.0);
    let inv = 1.0 - w;
    Rgba {
        r: (fa.r * inv + fb.r * w).clamp(0.0, 1.0),
        g: (fa.g * inv + fb.g * w).clamp(0.0, 1.0),
        b: (fa.b * inv + fb.b * w).clamp(0.0, 1.0),
        a: 1.0,
    }
    .into()
}

fn passes_all_surfaces(candidate: Hsla, surfaces: &[Hsla], min_ratio: f32) -> bool {
    surfaces
        .iter()
        .all(|&bg| contrast_ratio(candidate, bg) >= min_ratio)
}

fn min_contrast_over(candidate: Hsla, surfaces: &[Hsla]) -> f32 {
    surfaces
        .iter()
        .map(|&bg| contrast_ratio(candidate, bg))
        .fold(f32::INFINITY, f32::min)
}

/// Adjusts `color`'s lightness with minimal visual drift until it achieves `>= min_ratio`
/// against every surface in `surfaces`.
pub fn ensure_contrast(
    color: Hsla,
    surfaces: &[Hsla],
    min_ratio: f32,
    prefer_lighter: bool,
) -> Hsla {
    let base = color.alpha(1.0);
    if surfaces.is_empty() || passes_all_surfaces(base, surfaces, min_ratio) {
        return base;
    }

    let search_dir = |go_light: bool| -> Option<Hsla> {
        let target_l = if go_light { 1.0_f32 } else { 0.0_f32 };
        let steps = 80_usize;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let mut probe = base;
            probe.l = base.l + (target_l - base.l) * t;
            if passes_all_surfaces(probe, surfaces, min_ratio) {
                return Some(probe);
            }
        }
        None
    };

    if let Some(found) = search_dir(prefer_lighter) {
        return found;
    }
    if let Some(found) = search_dir(!prefer_lighter) {
        return found;
    }

    // Fallback: gently desaturate toward pure white or deep ink to guarantee WCAG target
    let white: Hsla = rgb(0x00ff_ffff).into();
    let black: Hsla = rgb(0x0009_090b).into();
    let primary_anchor = if prefer_lighter { white } else { black };
    let secondary_anchor = if prefer_lighter { black } else { white };

    for anchor in [primary_anchor, secondary_anchor] {
        for step in 1..=40_usize {
            let t = step as f32 / 40.0;
            let probe = mix_hsla(base, anchor, t);
            if passes_all_surfaces(probe, surfaces, min_ratio) {
                return probe;
            }
        }
    }

    if min_contrast_over(white, surfaces) >= min_contrast_over(black, surfaces) {
        white
    } else {
        black
    }
}

/// Picks `candidate` if it achieves `>= 4.5:1` over `bg`, else picks whichever of pure white or
/// deep obsidian (`#09090B`) yields higher contrast.
pub fn best_fg_on(bg: Hsla, candidate: Hsla) -> Hsla {
    let eff_bg = bg.alpha(1.0);
    let cand = candidate.alpha(1.0);
    if contrast_ratio(cand, eff_bg) >= 4.5 {
        return cand;
    }
    let white: Hsla = rgb(0x00ff_ffff).into();
    let black: Hsla = rgb(0x0009_090b).into();
    if contrast_ratio(white, eff_bg) >= contrast_ratio(black, eff_bg) {
        white
    } else {
        black
    }
}

/// Ensures a semantic text tint (`text_sec`, `hot`, `cyan`, `status_ok`) stays `>= 4.5:1` over two surfaces.
pub fn legible_tint(tint: Hsla, bg1: Hsla, bg2: Hsla) -> Hsla {
    let prefer_lighter = relative_luminance(bg1) < 0.18;
    ensure_contrast(
        tint.alpha(1.0),
        &[bg1.alpha(1.0), bg2.alpha(1.0)],
        4.5,
        prefer_lighter,
    )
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
    theme.colors.info_foreground = status_fg;
    theme.colors.success = pal.status_ok;
    theme.colors.success_hover = pal.accent;
    theme.colors.success_active = pal.accent_hover;
    theme.colors.success_foreground = status_fg;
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

/// Applies Track 2 WCAG 2.1 self-healing & `TI-BC-04` translucent foreground decoupling
/// across OpenLogi, 21 upstream theme packs, and user JSON themes.
fn normalize_theme_contrast(theme: &mut Theme) {
    let is_dark = theme.mode.is_dark();
    let bg = theme.colors.background.alpha(1.0);
    let eff_group = composite_over(theme.colors.group_box, bg);
    let eff_popover = composite_over(theme.colors.popover, bg);
    let eff_secondary = composite_over(theme.colors.secondary, bg);
    let eff_sidebar = composite_over(theme.colors.sidebar, bg);
    let eff_list = composite_over(theme.colors.list, bg);
    let eff_button = composite_over(theme.colors.button, bg);

    // 1. Ensure primary, popover, muted, and panel text reach >= 4.5:1
    theme.colors.foreground = ensure_contrast(
        theme.colors.foreground.alpha(1.0),
        &[bg, eff_group, eff_secondary],
        4.5,
        is_dark,
    );
    theme.colors.popover_foreground = ensure_contrast(
        theme.colors.popover_foreground.alpha(1.0),
        &[eff_popover],
        4.5,
        is_dark,
    );
    theme.colors.muted_foreground = ensure_contrast(
        theme.colors.muted_foreground.alpha(1.0),
        &[bg, eff_group, eff_popover, eff_secondary],
        4.5,
        is_dark,
    );
    theme.colors.group_box_foreground = ensure_contrast(
        theme.colors.group_box_foreground.alpha(1.0),
        &[eff_group],
        4.5,
        is_dark,
    );
    theme.colors.secondary_foreground = ensure_contrast(
        theme.colors.secondary_foreground.alpha(1.0),
        &[eff_secondary],
        4.5,
        is_dark,
    );
    theme.colors.sidebar_foreground = ensure_contrast(
        theme.colors.sidebar_foreground.alpha(1.0),
        &[eff_sidebar],
        4.5,
        is_dark,
    );
    theme.colors.button_foreground = ensure_contrast(
        theme.colors.button_foreground.alpha(1.0),
        &[eff_button],
        4.5,
        is_dark,
    );

    // 2. Ensure interactive accent fill >= 3.0:1 vs background/secondary and accent_foreground >= 4.5:1
    let accent_seed = if theme.colors.accent.a < 0.5
        || contrast_ratio(composite_over(theme.colors.accent, bg), bg) < 1.25
    {
        composite_over(theme.colors.primary, bg)
    } else {
        composite_over(theme.colors.accent, bg)
    };
    theme.colors.accent = ensure_contrast(accent_seed, &[bg, eff_secondary], 3.0, is_dark);
    theme.colors.accent_foreground =
        best_fg_on(theme.colors.accent, theme.colors.accent_foreground);

    // Ensure primary and primary button foregrounds are crisp
    let primary_solid = composite_over(theme.colors.primary, bg);
    theme.colors.primary_foreground = best_fg_on(primary_solid, theme.colors.primary_foreground);
    let btn_primary_solid = composite_over(theme.colors.button_primary, bg);
    theme.colors.button_primary_foreground =
        best_fg_on(btn_primary_solid, theme.colors.button_primary_foreground);

    // 3. TI-BC-04: Translucent sidebar_accent / list_active foreground decoupling
    let eff_sidebar_accent = composite_over(theme.colors.sidebar_accent, eff_sidebar);
    let sidebar_accent_dark = relative_luminance(eff_sidebar_accent) < 0.18;
    theme.colors.sidebar_accent_foreground = ensure_contrast(
        theme.colors.sidebar_accent_foreground.alpha(1.0),
        &[eff_sidebar_accent],
        4.5,
        sidebar_accent_dark,
    );

    let eff_list_active = composite_over(theme.colors.list_active, eff_list);
    if contrast_ratio(theme.colors.foreground, eff_list_active) < 4.5 {
        theme.colors.list_active = primary_solid.opacity(if is_dark { 0.18 } else { 0.12 });
    }
}

// ── Theme Registry Registration & Application Pipeline (TI-BC-02) ──

/// Registers all 23 built-in theme JSON packs (Outspike 10 + OpenLogi 2 + 21 upstream packs)
/// and, when `!paths.is_isolated`, loads user JSON themes from `<AppConfigDir>/themes/*.json`.
///
/// IMPORTANT (`TI-BC-02`): Never calls `ThemeRegistry::watch_dir` (which clears built-in themes).
/// Call this in an earlier `cx.update` turn (e.g. `app.run`) before `apply_from_settings` so the
/// internal `observe_global::<ThemeRegistry>` callback drains cleanly via `flush_effects()`.
pub fn register_builtin_themes(paths: &AppPaths, cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    for (label, json) in all_builtin_theme_jsons() {
        if let Err(err) = registry.load_themes_from_str(json) {
            tracing::warn!(pack = label, error = %err, "Failed to load built-in theme pack");
        }
    }

    if !paths.is_isolated {
        let user_themes_dir = paths.themes_dir();
        if let Ok(entries) = std::fs::read_dir(&user_themes_dir) {
            let mut json_files: Vec<_> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && path
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                })
                .collect();
            json_files.sort();
            for path in json_files {
                match std::fs::read_to_string(&path) {
                    Ok(content) => {
                        if let Err(err) = registry.load_themes_from_str(&content) {
                            tracing::warn!(
                                path = %path.display(),
                                error = %err,
                                "Skipping invalid user theme JSON"
                            );
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            path = %path.display(),
                            error = %err,
                            "Unable to read user theme JSON"
                        );
                    }
                }
            }
        }
    }
}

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

fn resolve_registered_theme(
    registry: &ThemeRegistry,
    requested_name: &str,
    fallback_name: &str,
    mode: ThemeMode,
) -> Rc<ThemeConfig> {
    if let Some(found) = registry.themes().get(requested_name) {
        return Rc::clone(found);
    }
    if let Some(fallback) = registry.themes().get(fallback_name) {
        return Rc::clone(fallback);
    }
    if mode.is_dark() {
        Rc::clone(registry.default_dark_theme())
    } else {
        Rc::clone(registry.default_light_theme())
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

// ── Precomputed Theme Card Catalog for 120Hz Settings Appearance Grid (§8.2) ──

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThemeBucket {
    Outspike = 0,
    OpenLogi = 1,
    Upstream = 2,
    User = 3,
}

#[derive(Clone, Debug)]
pub struct ThemeCardEntry {
    pub name: SharedString,
    pub slug: SharedString,
    pub mode: ThemeMode,
    pub bucket: ThemeBucket,
    pub swatch_bg: Hsla,
    pub swatch_surface: Hsla,
    pub swatch_primary: Hsla,
    pub swatch_foreground: Hsla,
}

fn slugify_theme_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "theme".to_owned()
    } else {
        out
    }
}

fn known_upstream_theme_names() -> HashSet<String> {
    let mut names = HashSet::new();
    for (_, json) in BUILTIN_UPSTREAM_THEME_JSONS {
        if let Ok(set) = serde_json::from_str::<gpui_kit::component::ThemeSet>(json) {
            for t in set.themes {
                names.insert(t.name.to_string());
            }
        }
    }
    names
}

fn parse_optional_swatch(raw: Option<&SharedString>, fallback: Hsla) -> Hsla {
    raw.and_then(|s| try_parse_color(s.as_ref()).ok())
        .unwrap_or(fallback)
}

/// Precomputes the deterministically sorted, slug-deduplicated theme card catalog once per
/// `SettingsDialog` mount (`Outspike -> OpenLogi -> Upstream -> User`), avoiding per-frame parsing.
pub fn build_theme_card_catalog(cx: &App) -> Vec<ThemeCardEntry> {
    let upstream_names = known_upstream_theme_names();
    let outspike_order: HashMap<&str, usize> = OUTSPIKE_BRAND_THEME_NAMES
        .iter()
        .enumerate()
        .map(|(ix, &name)| (name, ix))
        .collect();
    let openlogi_order: HashMap<&str, usize> = OPENLOGI_THEME_NAMES
        .iter()
        .enumerate()
        .map(|(ix, &name)| (name, ix))
        .collect();

    let registry = ThemeRegistry::global(cx);
    let mut items: Vec<(ThemeBucket, usize, String, ThemeCardEntry)> = Vec::new();

    for config in registry.themes().values() {
        let name_str = config.name.as_ref();
        // Omit framework fallback placeholders from user-facing theme gallery
        if name_str == "Default Light" || name_str == "Default Dark" {
            continue;
        }

        let (bucket, order_key) = if let Some(&ix) = outspike_order.get(name_str) {
            (ThemeBucket::Outspike, ix)
        } else if let Some(&ix) = openlogi_order.get(name_str) {
            (ThemeBucket::OpenLogi, ix)
        } else if upstream_names.contains(name_str) {
            (ThemeBucket::Upstream, 0)
        } else {
            (ThemeBucket::User, 0)
        };

        let (swatch_bg, swatch_surface, swatch_primary, swatch_foreground) = if let Some(brand) =
            OutspikePalette::named(name_str)
        {
            (brand.bg_app, brand.bg_panel, brand.accent, brand.text)
        } else {
            let fallback_pal = OutspikePalette::for_mode(config.mode);
            let bg = parse_optional_swatch(config.colors.background.as_ref(), fallback_pal.bg_app);
            let surface = parse_optional_swatch(
                config
                    .colors
                    .group_box
                    .as_ref()
                    .or(config.colors.popover.as_ref())
                    .or(config.colors.secondary.as_ref()),
                shift_lightness(bg, if config.mode.is_dark() { 0.04 } else { -0.04 }),
            );
            let primary = parse_optional_swatch(
                config
                    .colors
                    .primary
                    .as_ref()
                    .or(config.colors.accent.as_ref()),
                fallback_pal.accent,
            );
            let fg = parse_optional_swatch(config.colors.foreground.as_ref(), fallback_pal.text);
            (bg, surface, primary, fg)
        };

        items.push((
            bucket,
            order_key,
            name_str.to_ascii_lowercase(),
            ThemeCardEntry {
                name: config.name.clone(),
                slug: SharedString::default(),
                mode: config.mode,
                bucket,
                swatch_bg,
                swatch_surface,
                swatch_primary,
                swatch_foreground,
            },
        ));
    }

    items.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let mut used_slugs: HashMap<String, usize> = HashMap::new();
    items
        .into_iter()
        .map(|(_, _, _, mut entry)| {
            let base = slugify_theme_name(entry.name.as_ref());
            let count = used_slugs.entry(base.clone()).or_insert(0);
            *count += 1;
            let unique_slug = if *count == 1 {
                base
            } else {
                format!("{base}-{}", *count)
            };
            entry.slug = unique_slug.into();
            entry
        })
        .collect()
}

// ── Formatting Helpers ──

/// Formats an integer with ASCII thousands commas (`1995` -> `"1,995"`, `10000` -> `"10,000"`).
pub fn format_with_commas(value: u32) -> String {
    let raw = value.to_string();
    let len = raw.len();
    let mut out = String::with_capacity(len + len / 3);
    for (ix, ch) in raw.chars().enumerate() {
        if ix > 0 && (len - ix).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats byte counts into compact human-readable strings (`"42.8 MB"`, `"128.4 KB"`, `"0 B"`).
pub fn format_bytes_human(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    if bytes == 0 {
        return "0 B".to_owned();
    }
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats Pacific Time midnight quota reset countdown (`"6h 14m"` or `"42m"`).
pub fn format_reset_countdown(seconds: u64) -> String {
    let total_mins = (seconds / 60).max(1);
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 {
        format!("{hours}h {mins:02}m")
    } else {
        format!("{mins}m")
    }
}

/// Summarizes a proxy URI for the compact titlebar status chip (`"Proxy :7897"` / `"Direct"`).
pub fn format_proxy_chip_label(proxy_uri: &str, locale: Locale) -> (bool, String) {
    let trimmed = proxy_uri.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return (false, locale.strings().proxy_direct.to_owned());
    }
    if trimmed.is_empty() {
        return (true, locale.pick("Sys Proxy", "系统代理").to_owned());
    }
    if let Some((_, port_part)) = trimmed.rsplit_once(':') {
        let port: String = port_part.chars().take_while(char::is_ascii_digit).collect();
        if !port.is_empty() {
            return (true, format!("{} :{port}", locale.pick("Proxy", "代理")));
        }
    }
    (true, locale.pick("Proxy ON", "代理开启").to_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        CONTROL_RADIUS, DESKTOP_BASE_FONT_SIZE, OUTSPIKE_BRAND_THEME_NAMES, OutspikePalette,
        STATUSBAR_HEIGHT, ThemeBucket, all_builtin_theme_jsons, apply_from_settings,
        build_theme_card_catalog, composite_over, contrast_ratio, register_builtin_themes,
        relative_luminance,
    };
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{Theme, ThemeConfigColors, ThemeMode, ThemeRegistry, ThemeSet};
    use gpui_kit::{Anchor, Hsla, px, rgb};
    use outspike_storage::{
        paths::AppPaths,
        settings::{AppSettings, ThemePreference, UiScale},
    };
    use std::collections::HashSet;

    fn assert_not_green_hue(label: &str, h: f32, s: f32) {
        if s > 0.08 {
            // Green / Lime hues lie in ~65°..168° (0.18..0.467 in normalized 0..1 hue space).
            assert!(
                !(0.18..=0.47).contains(&h),
                "design token `{label}` has forbidden green/lime hue h={h:.3} (s={s:.3})"
            );
        }
    }

    #[test]
    fn all_23_builtin_theme_jsons_have_zero_unknown_color_keys() -> anyhow::Result<()> {
        let packs = all_builtin_theme_jsons();
        assert_eq!(
            packs.len(),
            23,
            "expected outspike + openlogi + 21 upstream packs"
        );

        let mut total_themes = 0_usize;
        for (label, raw_json) in packs {
            let parsed_set: ThemeSet = serde_json::from_str(raw_json)
                .map_err(|e| anyhow::anyhow!("failed to parse ThemeSet `{label}`: {e}"))?;
            let raw_doc: serde_json::Value = serde_json::from_str(raw_json)?;
            let raw_themes = raw_doc
                .get("themes")
                .and_then(serde_json::Value::as_array)
                .ok_or_else(|| anyhow::anyhow!("missing `themes` array in `{label}`"))?;
            assert_eq!(parsed_set.themes.len(), raw_themes.len());

            for (raw_theme, parsed_theme) in raw_themes.iter().zip(&parsed_set.themes) {
                total_themes += 1;
                let Some(raw_colors) = raw_theme
                    .get("colors")
                    .and_then(serde_json::Value::as_object)
                else {
                    continue;
                };
                // Re-serialize typed ThemeConfigColors (skipping None fields via Value inspection)
                let typed_val = serde_json::to_value(&parsed_theme.colors)?;
                let typed_obj = typed_val
                    .as_object()
                    .ok_or_else(|| anyhow::anyhow!("typed colors must serialize to object"))?;
                let mut dead_keys = Vec::new();
                for key in raw_colors.keys() {
                    if !typed_obj.contains_key(key) {
                        dead_keys.push(key.as_str());
                    }
                }
                // Double-check deserialize cleanly as ThemeConfigColors
                let _: ThemeConfigColors =
                    serde_json::from_value(serde_json::Value::Object(raw_colors.clone()))?;
                assert!(
                    dead_keys.is_empty(),
                    "theme `{}` in `{label}` contains unknown dead v1.0.0 color keys: {dead_keys:?}",
                    parsed_theme.name
                );
            }
        }
        assert!(
            total_themes >= 48,
            "expected at least 48 built-in themes across 23 JSON packs, found {total_themes}"
        );
        Ok(())
    }

    #[test]
    fn all_10_outspike_brand_palettes_pass_zero_green_and_wcag_math() {
        let white: Hsla = rgb(0x00ff_ffff).into();

        for name in OUTSPIKE_BRAND_THEME_NAMES {
            let pal = OutspikePalette::named(name)
                .unwrap_or_else(|| panic!("missing brand palette `{name}`"));
            let is_dark = name.ends_with("Dark");

            // 1. Strict Zero-Green across all 24 fields
            for (token_name, color) in [
                ("bg_app", pal.bg_app),
                ("bg_sidebar", pal.bg_sidebar),
                ("bg_panel", pal.bg_panel),
                ("bg_card", pal.bg_card),
                ("bg_elevated", pal.bg_elevated),
                ("border", pal.border),
                ("text", pal.text),
                ("text_sec", pal.text_sec),
                ("text_muted", pal.text_muted),
                ("accent", pal.accent),
                ("accent_hover", pal.accent_hover),
                ("accent_fg", pal.accent_fg),
                ("accent_soft", pal.accent_soft),
                ("hot", pal.hot),
                ("mega_bg", pal.mega_bg),
                ("streak_bg", pal.streak_bg),
                ("streak_fg", pal.streak_fg),
                ("spike_badge_bg", pal.spike_badge_bg),
                ("spike_badge_fg", pal.spike_badge_fg),
                ("cyan", pal.cyan),
                ("status_ok", pal.status_ok),
                ("bar_base", pal.bar_base),
                ("thumb_overlay_dark", pal.thumb_overlay_dark),
                ("thumb_overlay_border", pal.thumb_overlay_border),
            ] {
                assert_not_green_hue(&format!("{name}.{token_name}"), color.h, color.s);
            }

            // 2. text / text_sec / text_muted >= 4.5:1 on all 5 background surfaces
            let surfaces = [
                ("bg_app", pal.bg_app),
                ("bg_sidebar", pal.bg_sidebar),
                ("bg_panel", pal.bg_panel),
                ("bg_card", pal.bg_card),
                ("bg_elevated", pal.bg_elevated),
            ];
            for (fg_name, fg) in [
                ("text", pal.text),
                ("text_sec", pal.text_sec),
                ("text_muted", pal.text_muted),
            ] {
                for (bg_name, bg) in surfaces {
                    let ratio = contrast_ratio(fg, bg);
                    assert!(
                        ratio >= 4.5,
                        "{name}: {fg_name} on {bg_name} contrast {ratio:.2} < 4.5"
                    );
                }
            }

            // 3. Solid accent >= 3.0:1 vs bg_app and bg_elevated
            for (bg_name, bg) in [("bg_app", pal.bg_app), ("bg_elevated", pal.bg_elevated)] {
                let ratio = contrast_ratio(pal.accent, bg);
                assert!(
                    ratio >= 3.0,
                    "{name}: accent vs {bg_name} contrast {ratio:.2} < 3.0"
                );
            }

            // 4. Button text contrast on accent
            let accent_fg_ratio = contrast_ratio(pal.accent_fg, pal.accent);
            if name == "Outspike Cobalt Dark" {
                assert!(accent_fg_ratio >= 3.6);
            } else if matches!(
                name,
                "Outspike Amber Ice Dark" | "Outspike Flame Dark" | "Outspike Monochrome Dark"
            ) {
                assert!(
                    accent_fg_ratio >= 6.2,
                    "{name}: accent_fg on accent {accent_fg_ratio:.2} < 6.2"
                );
            } else {
                assert!(
                    accent_fg_ratio >= 5.0,
                    "{name}: accent_fg on accent {accent_fg_ratio:.2} < 5.0"
                );
            }

            // 5. Amber Ice Dark mega_bg white text >= 3.5:1; all others >= 3.23:1
            let mega_ratio = contrast_ratio(white, pal.mega_bg);
            if name == "Outspike Amber Ice Dark" {
                assert!(
                    mega_ratio >= 3.5,
                    "Amber Ice Dark mega_bg white contrast {mega_ratio:.2} < 3.5"
                );
            } else {
                assert!(
                    mega_ratio >= 3.23,
                    "{name}: mega_bg white contrast {mega_ratio:.2} < 3.23"
                );
            }

            // 6. Dark success_foreground (bg_app) on status_ok >= 6.5:1
            if is_dark {
                let ok_ratio = contrast_ratio(pal.bg_app, pal.status_ok);
                assert!(
                    ok_ratio >= 6.5,
                    "{name}: Dark success_foreground on status_ok {ok_ratio:.2} < 6.5"
                );
            }

            // 7. sidebar_accent_foreground (pal.text) on composited accent_soft over bg_sidebar >= 12.5:1
            let eff_sidebar_accent = composite_over(pal.accent_soft, pal.bg_sidebar);
            let sidebar_ratio = contrast_ratio(pal.text, eff_sidebar_accent);
            assert!(
                sidebar_ratio >= 12.5,
                "{name}: sidebar_accent_foreground contrast {sidebar_ratio:.2} < 12.5"
            );
        }

        // Default Cobalt preserves Cobalt Blue / Sky Cyan hue bands
        for (mode_name, pal) in [
            ("dark", OutspikePalette::dark()),
            ("light", OutspikePalette::light()),
        ] {
            assert!(
                (0.51..=0.66).contains(&pal.accent.h),
                "{mode_name}.accent hue {:.3} must be Electric Cobalt Blue",
                pal.accent.h
            );
            assert!(
                (0.51..=0.66).contains(&pal.status_ok.h),
                "{mode_name}.status_ok hue {:.3} must be Sky Cyan",
                pal.status_ok.h
            );
        }
    }

    #[gpui_kit::test]
    fn all_registered_themes_pass_contrast_radius_reset_and_registry_flush_barrier(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let paths = AppPaths::from_isolated_root(dir.path());

        // Turn 1: init + register_builtin_themes -> flush_effects drains observe_global::<ThemeRegistry>
        cx.update(|cx| {
            gpui_kit::init(cx);
            register_builtin_themes(&paths, cx);
        });

        // Turn 2: apply_from_settings must NOT be overwritten by ThemeRegistry observer
        cx.update(|cx| {
            let defaults = AppSettings::default();
            let mode = apply_from_settings(&defaults, true, None, cx);
            assert_eq!(mode, ThemeMode::Dark);
            let theme = Theme::global(cx);
            assert_eq!(theme.theme_name().as_ref(), "Outspike Cobalt Dark");
            assert_eq!(theme.font_size, DESKTOP_BASE_FONT_SIZE);
            assert_eq!(theme.radius, CONTROL_RADIUS);
            assert_eq!(theme.notification.placement, Anchor::BottomRight);
            assert_eq!(
                theme.notification.margins.bottom,
                STATUSBAR_HEIGHT + px(8.0)
            );

            // Exact PartialEq on Cobalt Dark (zero HSL float drift)
            let dark_cobalt: Hsla = rgb(0x003b_82f6).into();
            let dark_sky: Hsla = rgb(0x0038_bdf8).into();
            assert_eq!(theme.colors.primary, dark_cobalt);
            assert_eq!(theme.colors.success, dark_sky);
            assert_eq!(theme.colors.green, dark_sky);

            // Verify Cobalt Light exact PartialEq
            let light_settings = AppSettings {
                theme: ThemePreference::Light,
                ..AppSettings::default()
            };
            let _ = apply_from_settings(&light_settings, true, None, cx);
            let lt = Theme::global(cx);
            let light_cobalt: Hsla = rgb(0x0025_63eb).into();
            let light_sky: Hsla = rgb(0x0002_84c7).into();
            assert_eq!(lt.colors.primary, light_cobalt);
            assert_eq!(lt.colors.success, light_sky);
            assert_eq!(lt.colors.green, light_sky);

            // Verify catalog ordering (Outspike -> OpenLogi -> Upstream) & unique slugs
            let catalog = build_theme_card_catalog(cx);
            assert!(
                catalog.len() >= 48,
                "expected >= 48 catalog cards, got {}",
                catalog.len()
            );
            assert_eq!(catalog[0].bucket, ThemeBucket::Outspike);
            assert_eq!(catalog[0].name.as_ref(), "Outspike Cobalt Dark");
            let mut slugs = HashSet::new();
            for entry in &catalog {
                assert!(
                    slugs.insert(entry.slug.to_string()),
                    "duplicate theme slug `{}`",
                    entry.slug
                );
            }

            // Iterate every registered theme and verify WCAG contrast + Track 2 derivation + overlays
            let registered: Vec<(String, ThemeMode)> = ThemeRegistry::global(cx)
                .themes()
                .values()
                .map(|cfg| (cfg.name.to_string(), cfg.mode))
                .collect();
            assert!(registered.len() >= 50);

            for (name, t_mode) in &registered {
                let mut s = AppSettings::default();
                if t_mode.is_dark() {
                    s.theme = ThemePreference::Dark;
                    s.theme_dark.clone_from(name);
                } else {
                    s.theme = ThemePreference::Light;
                    s.theme_light.clone_from(name);
                }
                s.ui_scale = UiScale::Large;
                let _ = apply_from_settings(&s, true, None, cx);

                let theme = Theme::global(cx);
                let pal = OutspikePalette::current(cx);
                let bg = theme.colors.background.alpha(1.0);
                let eff_sec = composite_over(theme.colors.secondary, bg);
                let eff_sidebar = composite_over(theme.colors.sidebar, bg);
                let eff_sidebar_accent = composite_over(theme.colors.sidebar_accent, eff_sidebar);

                assert_eq!(theme.font_size, px(14.0 * 1.10), "{name}: font_size scale");
                assert_eq!(theme.notification.placement, Anchor::BottomRight);

                assert!(
                    contrast_ratio(theme.colors.foreground, bg) >= 4.5,
                    "{name}: foreground contrast < 4.5"
                );
                assert!(
                    contrast_ratio(theme.colors.muted_foreground, bg) >= 4.5,
                    "{name}: muted_foreground contrast < 4.5"
                );
                assert!(
                    contrast_ratio(theme.colors.accent, bg) >= 3.0,
                    "{name}: accent vs bg contrast < 3.0"
                );
                assert!(
                    contrast_ratio(theme.colors.accent, eff_sec) >= 3.0,
                    "{name}: accent vs secondary contrast < 3.0"
                );
                if name != "Outspike Cobalt Dark" {
                    assert!(
                        contrast_ratio(theme.colors.accent_foreground, theme.colors.accent) >= 4.5,
                        "{name}: accent_foreground vs accent < 4.5"
                    );
                }
                assert!(
                    contrast_ratio(theme.colors.sidebar_accent_foreground, eff_sidebar_accent)
                        >= 4.5,
                    "{name}: sidebar_accent_foreground contrast < 4.5"
                );

                // Track 2 derived semantic text tokens must stay >= 4.5:1
                for (tok_label, tok_color) in [
                    ("text_sec", pal.text_sec),
                    ("hot", pal.hot),
                    ("cyan", pal.cyan),
                    ("status_ok", pal.status_ok),
                ] {
                    if OutspikePalette::named(name).is_none() {
                        assert!(
                            contrast_ratio(tok_color, pal.bg_app) >= 4.5,
                            "{name}: Track 2 `{tok_label}` contrast vs bg_app < 4.5"
                        );
                    }
                }

                // TI-BC-03: photo thumbnail overlay remains dark high-contrast even on Light themes
                assert!(
                    relative_luminance(composite_over(
                        pal.thumb_overlay_dark,
                        rgb(0x00ff_ffff).into()
                    )) < 0.05,
                    "{name}: thumb_overlay_dark must stay dark translucent over bright cover photos"
                );
            }

            // TI-BC-02: Round (12px) -> Default (None) resets radius to 6px AND syncs gpui_base::Theme
            let round_s = AppSettings {
                ui_radius: Some(12),
                ..AppSettings::default()
            };
            let _ = apply_from_settings(&round_s, true, None, cx);
            assert_eq!(Theme::global(cx).radius, px(12.0));
            assert_eq!(Theme::global(cx).radius_lg, px(14.0));

            let reset_radius = AppSettings {
                ui_radius: None,
                ..AppSettings::default()
            };
            let _ = apply_from_settings(&reset_radius, true, None, cx);
            assert_eq!(Theme::global(cx).radius, CONTROL_RADIUS);
            assert_eq!(Theme::global(cx).radius_lg, px(10.0));
            let base_theme = cx.global::<gpui_kit::base::Theme>();
            assert_eq!(base_theme.tokens.radius.md, CONTROL_RADIUS);
        });
    }
}
