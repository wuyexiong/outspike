use super::{CONTROL_RADIUS, DESKTOP_BASE_FONT_SIZE};
use gpui_kit::component::{Theme, input::Input, select::SelectItem};
use gpui_kit::{
    App, Div, Hsla, IntoElement, ParentElement as _, Pixels, Rgba, SharedString, Styled as _, div,
    px, rgb,
};
use outspike_core::i18n::{Locale, active_ui_locale};

// ── Dynamic Scale, Corner Radius & Control Sizing Helpers (§5.2) ──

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
pub fn fixed_height_input(input: Input, height: Pixels) -> Input {
    gpui_kit::Styled::h(input, height)
}

/// Zero-allocation / reactive label descriptor for [`LocalizedOption`].
///
/// Because [`SelectItem::title`] evaluates dynamically against [`active_ui_locale`] on every paint,
/// GPUI `SelectState` controls automatically relocalize across all 5 languages when windows refresh
/// without requiring manual `set_items` + `set_selected_value` synchronization per view.
#[derive(Clone, Copy)]
enum OptionLabelSource {
    Static(&'static str),
    Localized(fn(Locale) -> &'static str),
    Dynamic(fn(Locale) -> SharedString),
}

#[derive(Clone)]
pub struct LocalizedOption<V: Clone + PartialEq + 'static> {
    label: OptionLabelSource,
    pub value: V,
}

impl<V: Clone + PartialEq + 'static> std::fmt::Debug for LocalizedOption<V>
where
    V: std::fmt::Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalizedOption")
            .field("label", &self.resolve_label(active_ui_locale()))
            .field("value", &self.value)
            .finish()
    }
}

impl<V: Clone + PartialEq + 'static> PartialEq for LocalizedOption<V> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<V: Clone + Eq + 'static> Eq for LocalizedOption<V> {}

impl<V: Clone + PartialEq + 'static> LocalizedOption<V> {
    #[must_use]
    pub const fn fixed(label: &'static str, value: V) -> Self {
        Self {
            label: OptionLabelSource::Static(label),
            value,
        }
    }

    #[must_use]
    pub const fn localized(label_fn: fn(Locale) -> &'static str, value: V) -> Self {
        Self {
            label: OptionLabelSource::Localized(label_fn),
            value,
        }
    }

    #[must_use]
    pub const fn dynamic(label_fn: fn(Locale) -> SharedString, value: V) -> Self {
        Self {
            label: OptionLabelSource::Dynamic(label_fn),
            value,
        }
    }

    #[must_use]
    pub fn resolve_label(&self, locale: Locale) -> SharedString {
        match self.label {
            OptionLabelSource::Static(s) => SharedString::new_static(s),
            OptionLabelSource::Localized(f) => SharedString::new_static(f(locale)),
            OptionLabelSource::Dynamic(f) => f(locale),
        }
    }
}

impl<V: Clone + PartialEq + 'static> SelectItem for LocalizedOption<V> {
    type Value = V;

    fn title(&self) -> SharedString {
        self.resolve_label(active_ui_locale())
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

// ── WCAG 2.1 Color Math & Self-Healing Contrast Engine ──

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

pub(super) fn shift_lightness(mut color: Hsla, delta: f32) -> Hsla {
    color.l = (color.l + delta).clamp(0.0, 1.0);
    color.a = 1.0;
    color
}

pub(super) fn mix_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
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

/// Picks `candidate` if it achieves `>= 4.5:1` over `bg`, else picks deep obsidian (`#09090B`),
/// pure white (`#FFFFFF`), or pure black (`#000000`) so `contrast_ratio >= 4.5:1` is guaranteed
/// across the entire sRGB color gamut (`min_L max(C(white, L), C(black, L)) = sqrt(21) = 4.58`).
pub fn best_fg_on(bg: Hsla, candidate: Hsla) -> Hsla {
    let eff_bg = bg.alpha(1.0);
    let cand = candidate.alpha(1.0);
    if contrast_ratio(cand, eff_bg) >= 4.5 {
        return cand;
    }
    let white: Hsla = rgb(0x00ff_ffff).into();
    let obsidian: Hsla = rgb(0x0009_090b).into();
    let w_ratio = contrast_ratio(white, eff_bg);
    let ob_ratio = contrast_ratio(obsidian, eff_bg);
    if ob_ratio >= 4.5 && ob_ratio >= w_ratio {
        return obsidian;
    }
    if w_ratio >= 4.5 {
        return white;
    }
    let pure_black: Hsla = rgb(0x0000_0000).into();
    if contrast_ratio(pure_black, eff_bg) >= w_ratio {
        pure_black
    } else {
        white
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

/// Applies Track 2 WCAG 2.1 self-healing & `TI-BC-04` translucent foreground decoupling
/// across OpenLogi, 21 upstream theme packs, and user JSON themes.
pub(super) fn normalize_theme_contrast(theme: &mut Theme) {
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

// ── Chrome & Statusbar Formatting Helpers ──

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
    use outspike_core::i18n::tr::workspace;
    let trimmed = proxy_uri.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return (false, workspace::proxy_direct(locale).to_owned());
    }
    if trimmed.is_empty() {
        return (true, workspace::proxy_system(locale).to_owned());
    }
    if let Some((_, port_part)) = trimmed.rsplit_once(':') {
        let port: String = port_part.chars().take_while(char::is_ascii_digit).collect();
        if !port.is_empty() {
            return (true, workspace::proxy_port(locale, port));
        }
    }
    (true, workspace::proxy_on(locale).to_owned())
}
