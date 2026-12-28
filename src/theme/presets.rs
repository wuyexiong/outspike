use super::controls::{best_fg_on, ensure_contrast, shift_lightness};
use super::{
    OutspikePalette, THUMB_OVERLAY_BORDER_HEX, THUMB_OVERLAY_CHIP_BASE_HEX, THUMB_OVERLAY_DARK_HEX,
};
use gpui_kit::component::{ThemeConfig, ThemeMode, ThemeRegistry, ThemeSet, try_parse_color};
use gpui_kit::{App, Hsla, SharedString, rgb, rgba};
use outspike_storage::paths::AppPaths;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

// ── Embedded Built-in Theme Assets (23 JSON packs, zero external runtime path dependency) ──

pub const BUILTIN_OUTSPIKE_THEME_JSON: &str = include_str!("../../themes/outspike.json");
pub const BUILTIN_OPENLOGI_THEME_JSON: &str = include_str!("../../themes/openlogi.json");

pub const BUILTIN_UPSTREAM_THEME_JSONS: &[(&str, &str)] = &[
    (
        "upstream/adventure.json",
        include_str!("../../themes/upstream/adventure.json"),
    ),
    (
        "upstream/alduin.json",
        include_str!("../../themes/upstream/alduin.json"),
    ),
    (
        "upstream/asciinema.json",
        include_str!("../../themes/upstream/asciinema.json"),
    ),
    (
        "upstream/aurora.json",
        include_str!("../../themes/upstream/aurora.json"),
    ),
    (
        "upstream/ayu.json",
        include_str!("../../themes/upstream/ayu.json"),
    ),
    (
        "upstream/catppuccin.json",
        include_str!("../../themes/upstream/catppuccin.json"),
    ),
    (
        "upstream/everforest.json",
        include_str!("../../themes/upstream/everforest.json"),
    ),
    (
        "upstream/fahrenheit.json",
        include_str!("../../themes/upstream/fahrenheit.json"),
    ),
    (
        "upstream/flexoki.json",
        include_str!("../../themes/upstream/flexoki.json"),
    ),
    (
        "upstream/gruvbox.json",
        include_str!("../../themes/upstream/gruvbox.json"),
    ),
    (
        "upstream/harper.json",
        include_str!("../../themes/upstream/harper.json"),
    ),
    (
        "upstream/hybrid.json",
        include_str!("../../themes/upstream/hybrid.json"),
    ),
    (
        "upstream/jellybeans.json",
        include_str!("../../themes/upstream/jellybeans.json"),
    ),
    (
        "upstream/kibble.json",
        include_str!("../../themes/upstream/kibble.json"),
    ),
    (
        "upstream/macos-classic.json",
        include_str!("../../themes/upstream/macos-classic.json"),
    ),
    (
        "upstream/mellifluous.json",
        include_str!("../../themes/upstream/mellifluous.json"),
    ),
    (
        "upstream/molokai.json",
        include_str!("../../themes/upstream/molokai.json"),
    ),
    (
        "upstream/solarized.json",
        include_str!("../../themes/upstream/solarized.json"),
    ),
    (
        "upstream/spaceduck.json",
        include_str!("../../themes/upstream/spaceduck.json"),
    ),
    (
        "upstream/tokyonight.json",
        include_str!("../../themes/upstream/tokyonight.json"),
    ),
    (
        "upstream/twilight.json",
        include_str!("../../themes/upstream/twilight.json"),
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

// ── Track 1 Official Zero-Green Brand Palettes ──

struct BrandPaletteSpec {
    bg_app: u32,
    bg_sidebar: u32,
    bg_panel: u32,
    bg_card: u32,
    bg_elevated: u32,
    border: u32,
    text: u32,
    text_sec: u32,
    text_muted: u32,
    accent: u32,
    accent_hover: u32,
    accent_fg: u32,
    accent_soft_rgba: u32,
    hot: u32,
    mega_bg: u32,
    streak_bg: u32,
    streak_fg: u32,
    spike_badge_bg: u32,
    spike_badge_fg: u32,
    cyan: u32,
    status_ok: u32,
    bar_base: u32,
}

fn build_brand_palette(spec: &BrandPaletteSpec) -> OutspikePalette {
    let white: Hsla = rgb(0x00ff_ffff).into();
    let overlay_chip_bg: Hsla = rgb(THUMB_OVERLAY_CHIP_BASE_HEX).into();
    let hot: Hsla = rgb(spec.hot).into();
    let cyan: Hsla = rgb(spec.cyan).into();
    OutspikePalette {
        bg_app: rgb(spec.bg_app).into(),
        bg_sidebar: rgb(spec.bg_sidebar).into(),
        bg_panel: rgb(spec.bg_panel).into(),
        bg_card: rgb(spec.bg_card).into(),
        bg_elevated: rgb(spec.bg_elevated).into(),
        border: rgb(spec.border).into(),
        text: rgb(spec.text).into(),
        text_sec: rgb(spec.text_sec).into(),
        text_muted: rgb(spec.text_muted).into(),
        accent: rgb(spec.accent).into(),
        accent_hover: rgb(spec.accent_hover).into(),
        accent_fg: rgb(spec.accent_fg).into(),
        accent_soft: rgba(spec.accent_soft_rgba).into(),
        hot,
        hot_badge_fg: best_fg_on(hot, white),
        mega_bg: rgb(spec.mega_bg).into(),
        streak_bg: rgb(spec.streak_bg).into(),
        streak_fg: rgb(spec.streak_fg).into(),
        spike_badge_bg: rgb(spec.spike_badge_bg).into(),
        spike_badge_fg: rgb(spec.spike_badge_fg).into(),
        cyan,
        cyan_badge_fg: best_fg_on(cyan, white),
        overlay_hot_fg: ensure_contrast(hot, &[overlay_chip_bg], 4.5, true),
        overlay_cyan_fg: ensure_contrast(cyan, &[overlay_chip_bg], 4.5, true),
        status_ok: rgb(spec.status_ok).into(),
        bar_base: rgb(spec.bar_base).into(),
        thumb_overlay_dark: rgba(THUMB_OVERLAY_DARK_HEX).into(),
        thumb_overlay_border: rgba(THUMB_OVERLAY_BORDER_HEX).into(),
    }
}

impl OutspikePalette {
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

    pub fn cobalt_dark() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x000c_0e12,
            bg_sidebar: 0x0010_1318,
            bg_panel: 0x0014_1820,
            bg_card: 0x0017_1c25,
            bg_elevated: 0x001e_2530,
            border: 0x0025_2d3b,
            text: 0x00ee_f2f7,
            text_sec: 0x009a_a6ba,
            text_muted: 0x007f_8ea3,
            accent: 0x003b_82f6,
            accent_hover: 0x0025_63eb,
            accent_fg: 0x00ff_ffff,
            accent_soft_rgba: 0x3b82_f624,
            hot: 0x00ff_5a36,
            mega_bg: 0x00ff_5226,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x0025_63eb,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0038_bdf8,
            status_ok: 0x0038_bdf8,
            bar_base: 0x003b_4559,
        })
    }

    pub fn amber_ice_dark() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x000b_0c0f,
            bg_sidebar: 0x000f_1116,
            bg_panel: 0x0014_161d,
            bg_card: 0x0017_1a22,
            bg_elevated: 0x001f_232e,
            border: 0x0028_2e3c,
            text: 0x00f1_f3f7,
            text_sec: 0x009c_a5b8,
            text_muted: 0x0080_8ba0,
            accent: 0x00f5_9e0b,
            accent_hover: 0x00d9_7706,
            accent_fg: 0x000b_0c0f,
            accent_soft_rgba: 0xf59e_0b26,
            hot: 0x00ff_6b2c,
            mega_bg: 0x00ea_580c,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x0003_69a1,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0038_bdf8,
            status_ok: 0x0038_bdf8,
            bar_base: 0x002e_475c,
        })
    }

    pub fn indigo_dark() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x000b_0c10,
            bg_sidebar: 0x000f_1016,
            bg_panel: 0x0014_1620,
            bg_card: 0x0018_1a26,
            bg_elevated: 0x0020_2334,
            border: 0x0029_2d42,
            text: 0x00ee_f0f8,
            text_sec: 0x0098_a0be,
            text_muted: 0x0082_8aa8,
            accent: 0x005b_5ce6,
            accent_hover: 0x004f_46e5,
            accent_fg: 0x00ff_ffff,
            accent_soft_rgba: 0x5b5c_e629,
            hot: 0x00ff_5a36,
            mega_bg: 0x00f4_3f5e,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x004f_46e5,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0038_bdf8,
            status_ok: 0x0081_8cf8,
            bar_base: 0x0038_3d56,
        })
    }

    pub fn flame_dark() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x000c_0d10,
            bg_sidebar: 0x0011_1217,
            bg_panel: 0x0016_181f,
            bg_card: 0x0019_1c24,
            bg_elevated: 0x0022_2631,
            border: 0x002b_303d,
            text: 0x00f2_f1f0,
            text_sec: 0x00a2_a6b3,
            text_muted: 0x0086_8d9e,
            accent: 0x00ff_5a36,
            accent_hover: 0x00ea_431f,
            accent_fg: 0x000c_0d10,
            accent_soft_rgba: 0xff5a_3626,
            hot: 0x00ff_5a36,
            mega_bg: 0x00ff_3b1d,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x00b4_5309,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0038_bdf8,
            status_ok: 0x0038_bdf8,
            bar_base: 0x003b_4252,
        })
    }

    pub fn monochrome_dark() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x0009_090b,
            bg_sidebar: 0x000e_0e11,
            bg_panel: 0x0013_1317,
            bg_card: 0x0017_171c,
            bg_elevated: 0x0020_2027,
            border: 0x0027_272f,
            text: 0x00fa_fafa,
            text_sec: 0x00a1_a1aa,
            text_muted: 0x008a_8a95,
            accent: 0x00f4_f4f5,
            accent_hover: 0x00d4_d4d8,
            accent_fg: 0x0009_090b,
            accent_soft_rgba: 0xf4f4_f51f,
            hot: 0x00ff_5a36,
            mega_bg: 0x00ff_5226,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x0027_272a,
            spike_badge_fg: 0x00fa_fafa,
            cyan: 0x0038_bdf8,
            status_ok: 0x0038_bdf8,
            bar_base: 0x003f_3f46,
        })
    }

    pub fn cobalt_light() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x00f3_f5f8,
            bg_sidebar: 0x00eb_eef3,
            bg_panel: 0x00ff_ffff,
            bg_card: 0x00ff_ffff,
            bg_elevated: 0x00f1_f4f9,
            border: 0x00d7_dde8,
            text: 0x0011_1620,
            text_sec: 0x004e_5a6e,
            text_muted: 0x0059_6579,
            accent: 0x0025_63eb,
            accent_hover: 0x001d_4ed8,
            accent_fg: 0x00ff_ffff,
            accent_soft_rgba: 0x2563_eb1a,
            hot: 0x00ea_431f,
            mega_bg: 0x00e0_3e1a,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x0025_63eb,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0002_84c7,
            status_ok: 0x0002_84c7,
            bar_base: 0x0094_a3b8,
        })
    }

    pub fn amber_ice_light() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x00f5_f5f7,
            bg_sidebar: 0x00ec_eef2,
            bg_panel: 0x00ff_ffff,
            bg_card: 0x00ff_ffff,
            bg_elevated: 0x00f2_f4f8,
            border: 0x00da_dfe8,
            text: 0x0013_161c,
            text_sec: 0x0052_5b6a,
            text_muted: 0x005c_6474,
            accent: 0x00b4_5309,
            accent_hover: 0x0092_400e,
            accent_fg: 0x00ff_ffff,
            accent_soft_rgba: 0xd977_061c,
            hot: 0x00ea_580c,
            mega_bg: 0x00c2_410c,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x0003_69a1,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0002_84c7,
            status_ok: 0x0002_84c7,
            bar_base: 0x0094_a3b8,
        })
    }

    pub fn indigo_light() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x00f4_f4f9,
            bg_sidebar: 0x00ec_ecf4,
            bg_panel: 0x00ff_ffff,
            bg_card: 0x00ff_ffff,
            bg_elevated: 0x00f1_f2f9,
            border: 0x00d8_daf0,
            text: 0x0012_1324,
            text_sec: 0x0050_5472,
            text_muted: 0x005b_607b,
            accent: 0x004f_46e5,
            accent_hover: 0x0043_38ca,
            accent_fg: 0x00ff_ffff,
            accent_soft_rgba: 0x4f46_e51a,
            hot: 0x00e1_1d48,
            mega_bg: 0x00e1_1d48,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x004f_46e5,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0002_84c7,
            status_ok: 0x004f_46e5,
            bar_base: 0x0094_a3b8,
        })
    }

    pub fn flame_light() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x00f6_f5f4,
            bg_sidebar: 0x00ee_ecea,
            bg_panel: 0x00ff_ffff,
            bg_card: 0x00ff_ffff,
            bg_elevated: 0x00f3_f2f0,
            border: 0x00de_dad5,
            text: 0x0018_1615,
            text_sec: 0x005c_5752,
            text_muted: 0x0066_605b,
            accent: 0x00c8_3212,
            accent_hover: 0x009a_240b,
            accent_fg: 0x00ff_ffff,
            accent_soft_rgba: 0xea43_1f1a,
            hot: 0x00c8_3212,
            mega_bg: 0x00dc_2626,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x00b4_5309,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0002_84c7,
            status_ok: 0x0002_84c7,
            bar_base: 0x0094_a3b8,
        })
    }

    pub fn monochrome_light() -> Self {
        build_brand_palette(&BrandPaletteSpec {
            bg_app: 0x00f6_f6f7,
            bg_sidebar: 0x00ed_edf0,
            bg_panel: 0x00ff_ffff,
            bg_card: 0x00ff_ffff,
            bg_elevated: 0x00f3_f3f6,
            border: 0x00dc_dce2,
            text: 0x0009_090b,
            text_sec: 0x0052_525b,
            text_muted: 0x005b_5b64,
            accent: 0x0018_181b,
            accent_hover: 0x0027_272a,
            accent_fg: 0x00ff_ffff,
            accent_soft_rgba: 0x1818_1b14,
            hot: 0x00ea_431f,
            mega_bg: 0x00e0_3e1a,
            streak_bg: 0x00fb_bf24,
            streak_fg: 0x0009_0b0e,
            spike_badge_bg: 0x0018_181b,
            spike_badge_fg: 0x00ff_ffff,
            cyan: 0x0002_84c7,
            status_ok: 0x0002_84c7,
            bar_base: 0x00a1_a1aa,
        })
    }
}

// ── Theme Registry Registration & Lookups (TI-BC-02) ──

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
        const MAX_USER_THEME_FILES: usize = 64;
        const MAX_USER_THEME_JSON_BYTES: u64 = 512 * 1024;
        let user_themes_dir = paths.themes_dir();
        if let Ok(entries) = std::fs::read_dir(&user_themes_dir) {
            let mut json_files: Vec<_> = entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry.file_type().is_ok_and(|ft| ft.is_file())
                        && entry
                            .metadata()
                            .is_ok_and(|m| m.len() <= MAX_USER_THEME_JSON_BYTES)
                })
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                })
                .collect();
            json_files.sort();
            for path in json_files.into_iter().take(MAX_USER_THEME_FILES) {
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

pub(super) fn resolve_registered_theme(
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
        if let Ok(set) = serde_json::from_str::<ThemeSet>(json) {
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
