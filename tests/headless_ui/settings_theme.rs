use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace,
    mount_isolated_workspace_with_size, scroll_into_view,
};
use gpui_kit::AppContext as _;
use gpui_kit::component::{Theme, WindowExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, px, size};
use outspike::actions;
use outspike::core::i18n::Locale;
use outspike::core::niche_presets::{PACK_BIZ_FINANCE, PACK_INDIE_SAAS, PACK_PETS_ANIMALS};
use outspike::dialogs::{open_settings_dialog, open_settings_dialog_with_handle};
use outspike::states::{AppStore, GlobalStore, NavTarget, PackScope};
use outspike::storage::settings::{
    AppIcon, AppSettings, DEFAULT_DARK_THEME_NAME, ThemePreference, UiScale, load_settings_from,
};
use outspike::theme::{
    CONTROL_RADIUS, DESKTOP_BASE_FONT_SIZE, FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT,
    SIDEBAR_ITEM_HEIGHT, TOPBAR_CONTROL_HEIGHT,
};

#[gpui_kit::test]
fn design_system_heights_filter_bar_layout_empty_pack_guard_and_clear_cache_confirmation(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    let v_biz = make_fixture_outlier(
        "vid_biz_cached",
        "Why Boring B2B Software Beats Consumer Apps",
        "ch_biz",
        PACK_BIZ_FINANCE,
        9_500,
        640_000,
        82.0,
    );
    let v_saved = make_fixture_outlier(
        "vid_indie_saved",
        "Solo Rust App Architecture Walkthrough",
        "ch_indie",
        PACK_INDIE_SAAS,
        4_100,
        280_000,
        46.0,
    );

    // 1. Seed 2 outliers (bookmarking 1) and verify topbar, sidebar, and filter-bar Design System geometry
    let geom_and_empty_pack = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[v_biz.clone(), v_saved.clone()], cx);
            store.toggle_bookmark(&v_saved, cx);
            store.apply_saved_settings(&"http://127.0.0.1:7897".into(), true, cx);
            // Re-enable auto_network_fetch to prove clicking an empty Niche Pack NEVER triggers a scan
            store.set_auto_network_fetch(true);
        });
        window.render_frame(cx);

        // Topbar controls all share TOPBAR_CONTROL_HEIGHT (30px); right drawer toggle button is gone
        assert!(window.try_find("btn-toggle-inspector").is_none());
        for id in [
            "btn-toggle-sidebar",
            "topbar-quick-search",
            "btn-toggle-locale",
            "btn-toggle-theme",
            "btn-open-settings",
        ] {
            let b = window.find(id).bounds();
            assert_eq!(
                b.size.height, TOPBAR_CONTROL_HEIGHT,
                "topbar control `{id}` height mismatch: {b:?}"
            );
        }
        for icon_id in [
            "btn-toggle-sidebar",
            "btn-toggle-theme",
            "btn-open-settings",
        ] {
            let b = window.find(icon_id).bounds();
            assert_eq!(
                b.size.width, TOPBAR_CONTROL_HEIGHT,
                "topbar icon button `{icon_id}` width mismatch: {b:?}"
            );
        }

        // Left sidebar items all respect SIDEBAR_ITEM_HEIGHT (34px):
        // V1 Intent-First 2-Group / 7-Item Primary Navigation (Outlier Scout, Fresh Breakouts, Watchlist | Saved, Swipe Library, My Channel, Recent Lookups)
        let sidebar_items = window.find_all("sidebar-item");
        assert_eq!(sidebar_items.len(), 7);
        for item in &sidebar_items {
            assert_eq!(
                item.bounds().size.height,
                SIDEBAR_ITEM_HEIGHT,
                "sidebar item `{:?}` height too short: {:?}",
                item.label(),
                item.bounds()
            );
        }
        for scope_pill in [
            "scope-pill-all",
            "scope-pill-indie_saas",
            "scope-pill-tech_ai",
            "scope-pill-biz_finance",
        ] {
            assert_eq!(
                window.find(scope_pill).bounds().size.height,
                FILTER_CONTROL_HEIGHT,
                "top scope pill `{scope_pill}` must match FILTER_CONTROL_HEIGHT"
            );
        }

        // Center filter-bar Select triggers all have exact FILTER_CONTROL_HEIGHT (28px)
        // and sit strictly in the compact top header (never overflowing downward behind the card list!)
        let filter_ids = [
            "filter-select-max-subs",
            "filter-select-min-mult",
            "filter-select-lang",
            "filter-select-window",
            "filter-select-per-channel",
            "filter-select-style",
            "filter-select-sort",
            "btn-export-outliers",
        ];
        for fid in filter_ids {
            let fb = window.find(fid).bounds();
            assert_eq!(
                fb.size.height, FILTER_CONTROL_HEIGHT,
                "filter control `{fid}` height mismatch: {fb:?}"
            );
            assert!(
                fb.bottom() <= px(176.0),
                "filter control `{fid}` overflowed vertically out of top filter bar: {fb:?}"
            );
        }
        // First two filter pills (`Subs` and `Mult`) sit horizontally side-by-side on the same top row
        let subs_b = window.find("filter-select-max-subs").bounds();
        let mult_b = window.find("filter-select-min-mult").bounds();
        assert_eq!(subs_b.origin.y, mult_b.origin.y);
        assert!(mult_b.origin.x > subs_b.right());

        // Clicking an empty Niche Pack (`pets_animals` has 0 cached hits) must NOT auto-start a scan
        let pets_pack_id: gpui_kit::SharedString = PACK_PETS_ANIMALS.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            assert_eq!(store.pack_hit_count(PACK_PETS_ANIMALS), 0);
            store.select_niche_pack(&pets_pack_id, cx);
        });
        window.render_frame(cx);

        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.active_nav, NavTarget::OutlierScout);
            assert_eq!(store.outlier_scope, PackScope::Pack(pets_pack_id));
            assert!(
                !store.scanning,
                "clicking an empty Niche Pack must NOT immediately trigger scanning"
            );
            assert!(store.visible_outliers.is_empty());
        }
        // Empty pack shows Scout CTA, NOT the misleading "Reset Filters" CTA
        assert!(window.find("empty-scout-active").visible());
        assert!(window.try_find("empty-reset-filters").is_none());
    });
    assert!(geom_and_empty_pack.is_ok());

    // 2. Open Preferences: verify Test Ping height == Proxy Input height, and Clear Cache requires 2-step confirmation
    let open_prefs_and_cancel_clear = cx.update_window(window.into(), |_, window, cx| {
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));

        let proxy_b = window.find("settings-proxy-uri").bounds();
        let ping_b = window.find("btn-test-proxy-ping").bounds();
        assert_eq!(proxy_b.size.height, FORM_CONTROL_HEIGHT);
        assert_eq!(
            ping_b.size.height, proxy_b.size.height,
            "Test Ping button must have exact same height as proxy input"
        );

        // First click on Clear 24h Cache opens confirmation AlertDialog instead of deleting immediately
        assert_eq!(cx.global::<GlobalStore>().read(cx).total_cached_count(), 2);
        window.click("btn-clear-local-cache", cx);
        window.render_frame(cx);
        assert!(window.find("confirm-clear-cache").visible());
        assert!(window.find("cancel-clear-cache").visible());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).total_cached_count(),
            2,
            "cache must NOT be cleared before secondary confirmation"
        );

        // Cancel confirmation -> closes only the AlertDialog; SettingsDialog stays open & cache stays intact
        window.click("cancel-clear-cache", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("settings-proxy-uri").visible());
        assert_eq!(cx.global::<GlobalStore>().read(cx).total_cached_count(), 2);

        // Click Clear 24h Cache again and confirm
        window.click("btn-clear-local-cache", cx);
        window.render_frame(cx);
        window.click("confirm-clear-cache", cx);
    });
    assert!(open_prefs_and_cancel_clear.is_ok());

    cx.run_until_parked();

    let after_confirm_clear = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        // SettingsDialog remains open; transient unbookmarked outlier was cleared while bookmarked outlier survived
        assert!(window.has_active_dialog(cx));
        assert_eq!(cx.global::<GlobalStore>().read(cx).total_cached_count(), 1);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).saved_bookmarks_count(),
            1
        );
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(after_confirm_clear.is_ok());
}

#[gpui_kit::test]
fn titlebar_responsive_geometry_empty_proxy_persistence_and_logs_button_work_bilingually(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // 1. Verify 1440x900 (full 396px search bar), 1120x640 (minimum desktop size), and 1088x640
    // (simulates 1120px on Windows where 3x34px native Min/Max/Close controls consume 32px more
    // horizontal chrome than macOS traffic lights) in both English and Simplified Chinese.
    for (win_w, win_h, expect_full_search) in [
        (1440.0_f32, 900.0_f32, true),
        (1120.0, 640.0, false),
        (1088.0, 640.0, false),
    ] {
        let (_temp, _paths, window, _ws) =
            mount_isolated_workspace_with_size(cx, size(px(win_w), px(win_h)));

        for step_locale in Locale::ALL {
            let check = cx.update_window(window.into(), |_, window, cx| {
                if cx.global::<GlobalStore>().read(cx).locale != step_locale {
                    GlobalStore::get(cx).update(cx, |store, cx| {
                        store.set_locale(step_locale, cx);
                    });
                }
                window.render_frame(cx);
                window.render_frame(cx);

                for id in [
                    "btn-toggle-sidebar",
                    "topbar-quick-search",
                    "btn-toggle-locale",
                    "btn-toggle-theme",
                    "btn-open-settings",
                ] {
                    let b = window.find(id).bounds();
                    assert_eq!(
                        b.size.height, TOPBAR_CONTROL_HEIGHT,
                        "[{win_w}x{win_h} {step_locale:?}] topbar control `{id}` height mismatch: {b:?}"
                    );
                }

                let sidebar_btn_b = window.find("btn-toggle-sidebar").bounds();
                let search_b = window.find("topbar-quick-search").bounds();
                let locale_btn_b = window.find("btn-toggle-locale").bounds();
                let settings_btn_b = window.find("btn-open-settings").bounds();

                if expect_full_search {
                    assert!(
                        (search_b.size.width - px(396.0)).abs() <= px(1.0),
                        "[{win_w}x{win_h} {step_locale:?}] expected full 396px search width, got {search_b:?}"
                    );
                } else {
                    assert!(
                        search_b.size.width >= px(180.0),
                        "[{win_w}x{win_h} {step_locale:?}] search width shrank below 180px: {search_b:?}"
                    );
                    assert!(
                        search_b.size.width <= px(396.0),
                        "[{win_w}x{win_h} {step_locale:?}] search width exceeded 396px: {search_b:?}"
                    );
                }

                assert!(
                    search_b.left() >= sidebar_btn_b.right(),
                    "[{win_w}x{win_h} {step_locale:?}] search box ({search_b:?}) overlapped sidebar toggle ({sidebar_btn_b:?})"
                );
                assert!(
                    locale_btn_b.left() > search_b.right(),
                    "[{win_w}x{win_h} {step_locale:?}] right controls ({locale_btn_b:?}) overlapped search box ({search_b:?})"
                );
                assert!(
                    settings_btn_b.right() <= px(win_w),
                    "[{win_w}x{win_h} {step_locale:?}] btn-open-settings ({settings_btn_b:?}) overflowed window width {win_w}"
                );

                // On Windows/Linux, verify right-side controls never collide with TitleBar window-controls
                if let Some(wc) = window.try_find("window-controls") {
                    let wc_b = wc.bounds();
                    if wc_b.size.width > px(0.0) {
                        assert!(
                            settings_btn_b.right() <= wc_b.left(),
                            "[{win_w}x{win_h} {step_locale:?}] btn-open-settings ({settings_btn_b:?}) collided with window-controls ({wc_b:?})"
                        );
                    }
                }
            });
            assert!(check.is_ok());
        }
    }

    // 2. Verify SettingsDialog persists empty proxy `""` (auto OS system proxy) instead of
    // snapping back to DEFAULT_LOCAL_PROXY, and `btn-open-logs-folder` creates logs dir safely.
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);
    let settings_step = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        open_settings_dialog(window, cx);
        window.render_frame(cx);

        // Verify Logs button and Clear Cache button are both visible and non-overlapping
        let logs_b = window.find("btn-open-logs-folder").bounds();
        let clear_b = window.find("btn-clear-local-cache").bounds();
        assert!(logs_b.size.width > px(30.0));
        assert!(clear_b.left() >= logs_b.right());

        // Click Logs button (isolated mode creates logs_dir without launching OS Explorer/Finder)
        window.click("btn-open-logs-folder", cx);
        window.render_frame(cx);
        assert!(paths.logs_dir().is_dir());

        // Clear proxy input and save -> must persist `""` (Sys Proxy), NOT `:7897`
        window.click("settings-proxy-uri", cx);
        let select_all = if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        };
        window.press(select_all, cx);
        window.press("backspace", cx);
        window.render_frame(cx);
        assert_eq!(window.find("settings-proxy-uri").value().unwrap_or(""), "");

        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert_eq!(cx.global::<GlobalStore>().read(cx).proxy_uri.as_ref(), "");

        // Verify TitleBar occluded controls remain interactive (click toggle sidebar, focus & type search, blur)
        window.click("btn-toggle-sidebar", cx);
        window.render_frame(cx);
        window.click("btn-toggle-sidebar", cx);
        window.render_frame(cx);
        window.click("topbar-quick-search", cx);
        window.input("windows test", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value(),
            Some("windows test")
        );

        // Also test OpenLogsFolder global action executes cleanly in isolated mode
        window.dispatch_action(Box::new(actions::OpenLogsFolder), cx);
    });
    assert!(settings_step.is_ok());

    cx.run_until_parked();
    let persisted = outspike::storage::settings::load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load persisted settings: {e}"));
    assert_eq!(
        persisted.proxy_url, "",
        "clearing proxy in SettingsDialog must persist empty string for OS system proxy auto-detection"
    );

    // 3. Verify ZhCn SettingsDialog also keeps Logs and Clear Cache non-overlapping inside dialog width
    let zh_settings_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        open_settings_dialog(window, cx);
        window.render_frame(cx);

        let logs_b = window.find("btn-open-logs-folder").bounds();
        let clear_b = window.find("btn-clear-local-cache").bounds();
        assert!(logs_b.size.width > px(40.0));
        assert!(clear_b.left() >= logs_b.right());
        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(zh_settings_step.is_ok());
}

#[gpui_kit::test]
fn settings_dual_page_appearance_125_scale_and_six_exit_rollback_work(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, _ws) =
        mount_isolated_workspace_with_size(cx, size(px(1120.0), px(640.0)));

    // Persist a known baseline settings.json on disk so we can assert zero premature disk writes
    let baseline = AppSettings::default();
    outspike::storage::settings::save_settings_to(&paths.settings_file_path(), &baseline)
        .unwrap_or_else(|e| panic!("seed baseline settings.json: {e}"));

    // Enable reduce motion so imperative window.close_dialog settles synchronously and fires observe_release
    cx.update(|cx| cx.set_reduce_motion(true));

    // 1. Open Settings at minimum 1120x640 viewport: check bounds, live bilingual refresh,
    //    Enter anti-accidental-close, global shortcut isolation, and Cancel rollback
    let cancel_flow = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let form = open_settings_dialog_with_handle(window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("settings-locale-select").visible());

        // 1a. Both Cancel & Save buttons stay fully inside 1120x640 viewport at 100%
        let cancel_b = window.find("cancel-settings").bounds();
        let save_b = window.find("save-settings").bounds();
        assert!(cancel_b.top() >= px(0.0) && cancel_b.bottom() <= px(640.0));
        assert!(save_b.top() >= px(0.0) && save_b.bottom() <= px(640.0));

        // 1b. Switch language across 5 locales inside Settings dialog -> updates placeholder & buttons same frame
        for (target_loc, expected_save_label) in [
            (Locale::ZhTw, "儲存設定"),
            (Locale::Ja, "設定を保存"),
            (Locale::Ko, "설정 저장"),
            (Locale::ZhCn, "保存设置"),
        ] {
            form.update(cx, |f, cx| {
                f.set_locale_choice_preview(Some(target_loc), window, cx);
            });
            window.render_frame(cx);
            assert_eq!(cx.global::<GlobalStore>().read(cx).locale, target_loc);
            assert_eq!(
                window.find("save-settings").label(),
                Some(expected_save_label)
            );
        }
        assert!(
            window
                .find("settings-api-key")
                .placeholder()
                .is_some_and(|p| p.contains("粘贴"))
        );

        // 1c. Switch to Appearance & Icon tab: Mode, Icon, Radius, and Scale are right at the top
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        assert!(window.find("mode-card-dark").visible());
        #[cfg(target_os = "macos")]
        window.click("icon-card-obsidian", cx);
        window.click("radius-opt-round", cx);
        window.click("scale-opt-125", cx);
        window.render_frame(cx);

        // 1d. Scroll down to Color Theme gallery, search "catppuccin", and press Enter -> dialog MUST remain open
        scroll_into_view(
            window,
            "settings-section-scroll",
            "settings-theme-search",
            cx,
        );
        assert!(window.find("settings-theme-search").visible());
        window.click("settings-theme-search", cx);
        window.input("catppuccin", cx);
        window.render_frame(cx);
        window.press("enter", cx);
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "pressing Enter inside SettingsDialog must NOT silently close the modal"
        );

        // 1e. Click Catppuccin Mocha card and assert live workbench preview
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-catppuccin-mocha",
            cx,
        );
        window.click("theme-card-catppuccin-mocha", cx);
        window.render_frame(cx);

        assert_eq!(Theme::global(cx).theme_name().as_ref(), "Catppuccin Mocha");
        assert_eq!(Theme::global(cx).radius, px(12.0));
        assert_eq!(Theme::global(cx).font_size, px(14.0 * 1.25));

        // Verify 125% scale + ZhCn still keeps Cancel/Save inside 1120x640 viewport with zero clip!
        let cancel_125 = window.find("cancel-settings").bounds();
        let save_125 = window.find("save-settings").bounds();
        assert!(
            cancel_125.bottom() <= px(640.0) && save_125.bottom() <= px(640.0),
            "Cancel/Save clipped at 1120x640 + 125% scale: cancel={cancel_125:?} save={save_125:?}"
        );

        // Verify global ToggleTheme / ToggleLocale shortcuts are blocked while modal is active
        window.dispatch_action(Box::new(actions::ToggleTheme), cx);
        window.dispatch_action(Box::new(actions::ToggleLocale), cx);
    });
    assert!(cancel_flow.is_ok());

    cx.run_until_parked();

    // Shortcuts dispatched while dialog was open must NOT have mutated theme/locale or written settings.json,
    // and now clicking Cancel rolls everything back to baseline
    let after_blocked_shortcuts_and_cancel = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
        assert_eq!(Theme::global(cx).theme_name().as_ref(), "Catppuccin Mocha");

        // Click Cancel -> full atomic rollback to initial_snapshot
        window.click("cancel-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(after_blocked_shortcuts_and_cancel.is_ok());

    cx.run_until_parked();

    // Assert complete state & disk rollback after Cancel (including 12px -> 6px radius reset!)
    let after_cancel = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(store.locale, Locale::En);
        assert_eq!(store.settings.theme_dark, DEFAULT_DARK_THEME_NAME);
        assert_eq!(store.settings.ui_radius, None);
        assert_eq!(store.settings.ui_scale, UiScale::Normal);
        assert_eq!(store.settings.app_icon, AppIcon::AmberIce);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            DEFAULT_DARK_THEME_NAME
        );
        assert_eq!(Theme::global(cx).radius, CONTROL_RADIUS);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
    });
    assert!(after_cancel.is_ok());

    let disk_after_cancel = load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load settings after cancel: {e}"));
    assert_eq!(disk_after_cancel, baseline);

    // 2. Test Escape key rollback path
    let esc_flow = cx.update_window(window.into(), |_, window, cx| {
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        window.click("radius-opt-round", cx);
        window.click("scale-opt-110", cx);
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-outspike-amber-ice-dark",
            cx,
        );
        window.click("theme-card-outspike-amber-ice-dark", cx);
        window.render_frame(cx);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            "Outspike Amber Ice Dark"
        );
        assert_eq!(Theme::global(cx).radius, px(12.0));
        assert_eq!(Theme::global(cx).font_size, px(14.0 * 1.10));

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            DEFAULT_DARK_THEME_NAME
        );
        assert_eq!(Theme::global(cx).radius, CONTROL_RADIUS);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
    });
    assert!(esc_flow.is_ok());

    // 3. Test imperative `window.close_dialog(cx)` rollback path (`observe_release` fallback)
    let imperative_close_flow = cx.update_window(window.into(), |_, window, cx| {
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        window.click("radius-opt-sharp", cx);
        window.click("scale-opt-110", cx);
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-outspike-indigo-dark",
            cx,
        );
        window.click("theme-card-outspike-indigo-dark", cx);
        window.render_frame(cx);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            "Outspike Indigo Dark"
        );
        assert_eq!(Theme::global(cx).radius, px(0.0));

        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(imperative_close_flow.is_ok());
    cx.run_until_parked();

    let after_imperative_close = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            DEFAULT_DARK_THEME_NAME
        );
        assert_eq!(Theme::global(cx).radius, CONTROL_RADIUS);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
    });
    assert!(after_imperative_close.is_ok());

    // 4. Commit path: save Amber Ice Dark + Round (12px) + 125% scale + ZhCn + Obsidian icon
    //    and verify TitleBar/FilterBar stay non-overlapping at 1120x640 + 125% + ZhCn
    let commit_flow = cx.update_window(window.into(), |_, window, cx| {
        let form = open_settings_dialog_with_handle(window, cx);
        window.render_frame(cx);
        form.update(cx, |f, cx| {
            f.set_locale_choice_preview(Some(Locale::ZhCn), window, cx);
        });
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        #[cfg(target_os = "macos")]
        window.click("icon-card-obsidian", cx);
        window.click("radius-opt-round", cx);
        window.click("scale-opt-125", cx);
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-outspike-amber-ice-dark",
            cx,
        );
        window.click("theme-card-outspike-amber-ice-dark", cx);
        window.render_frame(cx);
        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // Verify committed state survives dialog close
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            "Outspike Amber Ice Dark"
        );
        assert_eq!(Theme::global(cx).radius, px(12.0));
        assert_eq!(Theme::global(cx).font_size, px(14.0 * 1.25));

        // Verify 1120x640 + 125% + ZhCn TitleBar & FilterBar have zero overlap/clipping
        let tb = window.find("title-bar").bounds();
        let search_b = window.find("topbar-quick-search").bounds();
        let locale_b = window.find("btn-toggle-locale").bounds();
        let settings_b = window.find("btn-open-settings").bounds();
        assert!(search_b.right() <= locale_b.left());
        assert!(settings_b.right() <= tb.right() + px(1.0));
        assert!(search_b.bottom() <= tb.bottom() + px(1.0));

        let f_subs = window.find("filter-select-max-subs").bounds();
        let f_mult = window.find("filter-select-min-mult").bounds();
        assert!(f_subs.size.height > FILTER_CONTROL_HEIGHT);
        assert!(f_mult.left() >= f_subs.right() || f_mult.top() >= f_subs.bottom());

        // 5. After dialog closes, global ToggleTheme (`Cmd/Ctrl+Shift+L`) flips Dark -> Light cleanly
        window.dispatch_action(Box::new(actions::ToggleTheme), cx);
    });
    assert!(commit_flow.is_ok());

    cx.run_until_parked();

    let after_toggle_theme = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!Theme::global(cx).mode.is_dark());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).settings.theme,
            ThemePreference::Light
        );
    });
    assert!(after_toggle_theme.is_ok());

    cx.run_until_parked();
    let persisted = load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load committed settings.json: {e}"));
    assert_eq!(persisted.locale, Locale::ZhCn);
    assert_eq!(persisted.theme_dark, "Outspike Amber Ice Dark");
    assert_eq!(persisted.ui_radius, Some(12));
    assert_eq!(persisted.ui_scale, UiScale::ExtraLarge);
    #[cfg(target_os = "macos")]
    assert_eq!(persisted.app_icon, AppIcon::Obsidian);
}

#[gpui_kit::test]
fn undecryptable_vault_surfaces_localized_recovery_in_scan_and_settings_dialog(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);

    // Seed an undecryptable AEAD envelope (simulating cross-device copy or corrupted vault)
    std::fs::write(
        paths.fallback_secret_file_path(),
        "outspike-aead-v1:AAAAcorrupted_payload_bytes!!!\n",
    )
    .unwrap_or_else(|e| panic!("seed corrupted vault: {e}"));

    // 1. Switch to ZhCn + `最新热门` (`FreshBreakouts`), select a pack pill, and trigger live scan to hit vault decryption
    let notifications: std::rc::Rc<std::cell::RefCell<Vec<String>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let notes_sink = std::rc::Rc::clone(&notifications);
    let trigger_scan = cx.update_window(window.into(), |_, window, cx| {
        let store_entity = cx.global::<GlobalStore>().entity();
        cx.subscribe(
            &store_entity,
            move |_, ev: &outspike::states::StoreEvent, _| {
                if let outspike::states::StoreEvent::Notify { message, .. } = ev {
                    notes_sink.borrow_mut().push(message.to_string());
                }
            },
        )
        .detach();

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_locale(Locale::ZhCn, cx);
            store.apply_saved_settings(&"none".into(), true, cx);
        });
        window.render_frame(cx);
        window.click("sidebar-nav-fresh", cx);
        window.render_frame(cx);
        window.click("scope-pill-indie_saas", cx);
        window.render_frame(cx);

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(true);
            store.scout_active_pack(true, cx);
        });
    });
    assert!(trigger_scan.is_ok());

    cx.run_until_parked();

    // Verify localized Chinese vault-recovery toast fired and `has_api_key` reset to false
    let captured = notifications.borrow().clone();
    assert!(
        captured
            .iter()
            .any(|msg| msg.contains("本地加密 API 密钥库无法解锁")),
        "expected localized vault recovery toast, got: {captured:?}"
    );

    // 2. Open SettingsDialog: verify `settings-save-error` banner prompts re-saving key and Save heals vault
    let open_res = cx.update_window(window.into(), |_, window, cx| {
        assert!(!cx.global::<GlobalStore>().read(cx).has_api_key);
        GlobalStore::get(cx).update(cx, |store, _| store.set_auto_network_fetch(false));
        let handle = open_settings_dialog_with_handle(window, cx);
        window.render_frame(cx);
        handle
    });
    let _form_entity = open_res.unwrap_or_else(|e| panic!("open settings: {e}"));
    cx.run_until_parked();

    let type_res = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("settings-save-error").is_some(),
            "SettingsDialog must display recovery banner when local vault cannot be decrypted"
        );

        // Paste fresh valid key -> InputEvent::Change clears recovery banner
        window.click("settings-api-key", cx);
        window.input("AIzaSyHealedVaultKey888999", cx);
    });
    assert!(type_res.is_ok());
    cx.run_until_parked();

    let heal_res = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("settings-save-error").is_none(),
            "typing a new API key must clear the vault recovery error banner"
        );

        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(heal_res.is_ok());
    cx.run_until_parked();

    let healed_key =
        outspike::storage::secrets::read_youtube_api_key_with_paths_and_env(&paths, None)
            .unwrap_or_else(|e| panic!("healed vault must decrypt cleanly: {e}"));
    assert_eq!(healed_key, "AIzaSyHealedVaultKey888999");

    // Restore global English locale for subsequent tests
    cx.update(|cx| outspike::sync_runtime_ui_locale(Locale::En, cx));
}
