use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    Anchor, App, Div, Hsla, IntoElement, ParentElement as _, Pixels, Styled as _, div, px, rgb,
    rgba,
};
use outspike_core::i18n::Locale;
use outspike_storage::settings::ThemePreference;

// ── Layout Chrome Dimensions ──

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
///
/// Note: Under `1rem = 14px`, `gpui-kit`'s rem-derived `Size::Small` (`1.5rem = 21px`)
/// and `SidebarMenuItem`'s `h_7` (`1.75rem = 24.5px`) shrink below comfortable desktop
/// hit-targets. All interactive controls bind to the explicit pixel design tokens below.
pub const DESKTOP_BASE_FONT_SIZE: Pixels = px(14.0);

// ── Design System Control Sizing & Hit-Target Scale ──

/// Unified 30px height rail shared by ALL topbar items:
/// Quick Search input, Quota capsule, Proxy capsule, Locale button, and 30x30 icon buttons.
pub const TOPBAR_CONTROL_HEIGHT: Pixels = px(30.0);
/// Unified 28px toolbar & filter-bar control height (filter Select triggers, toolbar buttons, inspector compact inputs).
pub const FILTER_CONTROL_HEIGHT: Pixels = px(28.0);
/// Unified 32px modal form control height (Settings & Niche Pack Editor inputs, selects, and inline buttons like `Test Ping`).
pub const FORM_CONTROL_HEIGHT: Pixels = px(32.0);
/// Unified 34px primary full-width CTA button height (`Scout Active Pack`, `Copy Forensic Prompt`).
pub const PRIMARY_CTA_HEIGHT: Pixels = px(34.0);
/// Unified 34px left sidebar navigation row height (applied via `min_h` to override `SidebarMenuItem`'s `1.75rem` default).
pub const SIDEBAR_ITEM_HEIGHT: Pixels = px(34.0);
/// Tight 3px vertical gap between adjacent `SidebarMenuItem` rows (`docs/ui-prototype.html`).
pub const SIDEBAR_ITEM_GAP: Pixels = px(3.0);
/// Standard 6px corner radius across toolbar capsules, inputs, buttons, and select triggers.
pub const CONTROL_RADIUS: Pixels = px(6.0);

/// Wraps a `gpui-kit` `Select` in an explicit fixed-dimension box (`width` x `height`, `flex_shrink_0`).
///
/// Why this is part of the Design System: `gpui-component 1.0.0`'s `Select::render` mounts an outer
/// `BaseSelect::new(...).size_full()` (`width: 100%, height: 100%`), while `.w(...)` on `Select` only
/// refines its inner trigger `div`. Anchoring every `Select` inside an explicit `w x h` slot prevents
/// `flex_wrap` row explosion and vertical overflow behind sibling content panes.
pub fn fixed_select_box(width: Pixels, height: Pixels, select: impl IntoElement) -> Div {
    div().w(width).h(height).flex_shrink_0().child(select)
}

/// Wraps a full-width `gpui-kit` `Select` in an explicit fixed-height box (`100%` x `height`).
pub fn full_width_select_box(height: Pixels, select: impl IntoElement) -> Div {
    div().w_full().h(height).flex_shrink_0().child(select)
}

/// Applies an exact single-line pixel height to a `gpui-kit` `Input`.
///
/// Why this is part of the Design System: `Input` defines an inherent `.h(...)` method that only applies
/// `self.height` when `is_multi_line()` is true, leaving single-line inputs fixed at `2rem` (`28px`).
/// Routing through `gpui_kit::Styled::h` writes into `Input`'s `StyleRefinement`, guaranteeing 1:1
/// pixel height parity with adjacent `Button`s (such as `Test Ping`) and `Select`s.
pub fn fixed_height_input(
    input: gpui_kit::component::input::Input,
    height: Pixels,
) -> gpui_kit::component::input::Input {
    gpui_kit::Styled::h(input, height)
}

/// Exact dual-theme design tokens aligned 1:1 with `docs/ui-prototype.html`
/// (Obsidian Dark & Porcelain Light).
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
    pub lime_badge_bg: Hsla,
    pub lime_badge_fg: Hsla,
    pub cyan: Hsla,
    pub green: Hsla,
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

    pub fn current(cx: &App) -> Self {
        Self::for_mode(Theme::global(cx).mode)
    }

    pub fn dark() -> Self {
        Self {
            bg_app: rgb(0x000c_0e12).into(),
            bg_sidebar: rgb(0x0010_1318).into(),
            bg_panel: rgb(0x0014_1820).into(),
            bg_card: rgb(0x0017_1c25).into(),
            bg_elevated: rgb(0x001e_2530).into(),
            border: rgb(0x0025_2d3b).into(),
            text: rgb(0x00ee_f2f7).into(),
            text_sec: rgb(0x009a_a6ba).into(),
            text_muted: rgb(0x0066_7286).into(),
            accent: rgb(0x00c8_ff00).into(),
            accent_hover: rgb(0x00b4_e600).into(),
            accent_fg: rgb(0x0009_0b0e).into(),
            accent_soft: rgba(0xc8ff_001f).into(),
            hot: rgb(0x00ff_5a36).into(),
            mega_bg: rgb(0x00ff_5226).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            lime_badge_bg: rgb(0x00c8_ff00).into(),
            lime_badge_fg: rgb(0x0009_0b0e).into(),
            cyan: rgb(0x0038_bdf8).into(),
            green: rgb(0x0022_c55e).into(),
            thumb_overlay_dark: rgba(0x0a0c_10db).into(),
            thumb_overlay_border: rgba(0xffff_ff29).into(),
        }
    }

    pub fn light() -> Self {
        Self {
            bg_app: rgb(0x00f3_f5f8).into(),
            bg_sidebar: rgb(0x00eb_eef3).into(),
            bg_panel: rgb(0x00ff_ffff).into(),
            bg_card: rgb(0x00ff_ffff).into(),
            bg_elevated: rgb(0x00f1_f4f9).into(),
            border: rgb(0x00d7_dde8).into(),
            text: rgb(0x0011_1620).into(),
            text_sec: rgb(0x004e_5a6e).into(),
            text_muted: rgb(0x007b_879c).into(),
            accent: rgb(0x0018_181b).into(),
            accent_hover: rgb(0x0027_272a).into(),
            accent_fg: rgb(0x00ff_ffff).into(),
            accent_soft: rgba(0x1818_1b14).into(),
            hot: rgb(0x00ea_431f).into(),
            mega_bg: rgb(0x00ff_5226).into(),
            streak_bg: rgb(0x00fb_bf24).into(),
            streak_fg: rgb(0x0009_0b0e).into(),
            lime_badge_bg: rgb(0x00c8_ff00).into(),
            lime_badge_fg: rgb(0x0009_0b0e).into(),
            cyan: rgb(0x0002_84c7).into(),
            green: rgb(0x0016_a34a).into(),
            thumb_overlay_dark: rgba(0x0a0c_10db).into(),
            thumb_overlay_border: rgba(0xffff_ff29).into(),
        }
    }
}

pub const fn theme_mode_from_pref(pref: ThemePreference) -> ThemeMode {
    match pref {
        ThemePreference::Dark => ThemeMode::Dark,
        ThemePreference::Light => ThemeMode::Light,
    }
}

pub fn pref_from_theme_mode(mode: ThemeMode) -> ThemePreference {
    if mode.is_dark() {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    }
}

/// Applies Outspike's Dark or Porcelain Light theme tokens while enforcing `BC-10`
/// (`font_size = px(14.0)`) and BottomRight toast docking above the 27px StatusBar.
pub fn apply_outspike_theme(mode: ThemeMode, cx: &mut App) {
    Theme::change(mode, None, cx);
    let pal = OutspikePalette::for_mode(mode);

    Theme::update(cx, |theme| {
        // BC-10: Theme::change resets font_size to 16px; restore compact 14px desktop rem base.
        theme.font_size = DESKTOP_BASE_FONT_SIZE;
        theme.radius = px(6.0);
        theme.radius_lg = px(10.0);

        // Keep notifications docked above the 27px StatusBar so they never obscure top-right controls.
        theme.notification.placement = Anchor::BottomRight;
        theme.notification.margins.bottom = STATUSBAR_HEIGHT + px(8.0);

        theme.colors.background = pal.bg_app;
        theme.colors.foreground = pal.text;
        theme.colors.border = pal.border;
        theme.colors.input = pal.border;
        theme.colors.ring = pal.accent;
        theme.colors.caret = pal.accent;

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
        theme.colors.accent = pal.accent_soft;
        theme.colors.accent_foreground = pal.text;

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
    });
}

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

/// Summarizes a proxy URI for the compact 46px titlebar status chip (`"Proxy :7897"` / `"Direct"`).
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
