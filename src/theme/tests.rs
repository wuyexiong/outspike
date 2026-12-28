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
            ("hot_badge_fg", pal.hot_badge_fg),
            ("mega_bg", pal.mega_bg),
            ("streak_bg", pal.streak_bg),
            ("streak_fg", pal.streak_fg),
            ("spike_badge_bg", pal.spike_badge_bg),
            ("spike_badge_fg", pal.spike_badge_fg),
            ("cyan", pal.cyan),
            ("cyan_badge_fg", pal.cyan_badge_fg),
            ("overlay_hot_fg", pal.overlay_hot_fg),
            ("overlay_cyan_fg", pal.overlay_cyan_fg),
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

        // 8. Badge & dark-overlay ink tokens must stay >= 4.5:1 in both dark and light modes
        let overlay_dark_chip: Hsla = rgb(0x000a_0c10).into();
        assert!(
            contrast_ratio(pal.cyan_badge_fg, pal.cyan) >= 4.5,
            "{name}: cyan_badge_fg on cyan < 4.5"
        );
        assert!(
            contrast_ratio(pal.hot_badge_fg, pal.hot) >= 4.5,
            "{name}: hot_badge_fg on hot < 4.5"
        );
        assert!(
            contrast_ratio(pal.overlay_hot_fg, overlay_dark_chip) >= 4.5,
            "{name}: overlay_hot_fg on 0x0a0c10 < 4.5"
        );
        assert!(
            contrast_ratio(pal.overlay_cyan_fg, overlay_dark_chip) >= 4.5,
            "{name}: overlay_cyan_fg on 0x0a0c10 < 4.5"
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
                contrast_ratio(theme.colors.sidebar_accent_foreground, eff_sidebar_accent) >= 4.5,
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

            let overlay_dark_chip: Hsla = rgb(0x000a_0c10).into();
            assert!(
                contrast_ratio(pal.cyan_badge_fg, pal.cyan) >= 4.5,
                "{name}: cyan_badge_fg on cyan < 4.5"
            );
            assert!(
                contrast_ratio(pal.hot_badge_fg, pal.hot) >= 4.5,
                "{name}: hot_badge_fg on hot < 4.5"
            );
            assert!(
                contrast_ratio(pal.overlay_hot_fg, overlay_dark_chip) >= 4.5,
                "{name}: overlay_hot_fg on 0x0a0c10 < 4.5"
            );
            assert!(
                contrast_ratio(pal.overlay_cyan_fg, overlay_dark_chip) >= 4.5,
                "{name}: overlay_cyan_fg on 0x0a0c10 < 4.5"
            );
            assert_not_green_hue(&format!("{name}.cyan"), pal.cyan.h, pal.cyan.s);
            assert_not_green_hue(
                &format!("{name}.status_ok"),
                pal.status_ok.h,
                pal.status_ok.s,
            );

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
