use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, write_4x3_bmp_fixture,
};
use gpui_kit::component::{Theme, WindowExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ImageSource, Resource, TestAppContext, px};
use outspike::core::i18n::{Locale, PRIMARY_MOD, tr};
use outspike::core::niche_presets::PACK_INDIE_SAAS;
use outspike::image_cache::{INSPECTOR_THUMB_MAX_BYTES, INSPECTOR_THUMB_MAX_ENTRIES};
use outspike::states::{AppStore, GlobalStore};
use outspike::storage::db::{get_api_cache_at, open_db, put_api_cache_at};
use outspike::storage::paths::AppPaths;
use outspike::storage::settings::AppSettings;
use outspike::theme::{DESKTOP_BASE_FONT_SIZE, FILTER_CONTROL_HEIGHT};
use std::sync::Arc;
use tempfile::TempDir;

#[gpui_kit::test]
fn three_pane_workspace_mounts_and_hot_switches_bilingual_copy(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let initial_check = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);

        // 1. Verify 2-pane list workbench (no permanently open narrow right drawer) & isolated SQLite cold-start
        assert!(!ws.read(cx).is_inspector_open());
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
        assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 9);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::En);
        let expected_mod = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        assert_eq!(PRIMARY_MOD, expected_mod);
        assert_eq!(
            window.find("topbar-quick-search").placeholder(),
            Some(tr::workspace::search_placeholder(Locale::En, PRIMARY_MOD).as_str())
        );
        assert_eq!(
            window.find("btn-scout-active-pack").label(),
            Some("Scan \"Indie SaaS & Apps\" Outliers")
        );
        assert_eq!(window.find("btn-export-outliers").label(), Some("Export"));
        assert_eq!(window.find("btn-toggle-locale").label(), Some("EN"));

        // 2. Quick-toggle (Cmd+L / ToggleLocale) switches En -> ZhCn (default MRU pair)
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
    });
    assert!(initial_check.is_ok());

    let zh_check = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
        assert_eq!(&*gpui_kit::component::locale(), "zh-CN");
        assert_eq!(window.find("btn-toggle-locale").label(), Some("简"));
        assert_eq!(
            window.find("topbar-quick-search").placeholder(),
            Some(tr::workspace::search_placeholder(Locale::ZhCn, PRIMARY_MOD).as_str())
        );
        assert_eq!(
            window.find("btn-scout-active-pack").label(),
            Some("扫描「独立开发与赚钱应用」低粉爆款")
        );
        assert_eq!(window.find("btn-export-outliers").label(), Some("导出"));
        for fid in [
            "filter-select-max-subs",
            "filter-select-min-mult",
            "filter-select-lang",
            "filter-select-window",
            "filter-select-per-channel",
            "filter-select-style",
            "filter-select-sort",
            "btn-export-outliers",
        ] {
            let fb_zh = window.find(fid).bounds();
            assert_eq!(fb_zh.size.height, FILTER_CONTROL_HEIGHT);
            assert!(
                fb_zh.bottom() <= px(176.0),
                "ZhCn filter control `{fid}` overflowed vertically out of top filter bar: {fb_zh:?}"
            );
        }
        let zh_subs_b = window.find("filter-select-max-subs").bounds();
        let zh_mult_b = window.find("filter-select-min-mult").bounds();
        assert_eq!(zh_subs_b.origin.y, zh_mult_b.origin.y);
        assert!(zh_mult_b.origin.x > zh_subs_b.right());

        // 3. Hot-switch across Traditional Chinese, Japanese, and Korean, verifying MRU two-locale toggle (Ja <-> Ko)
        for &(target_loc, expected_badge, expected_gpui) in &[
            (Locale::ZhTw, "繁", "zh-TW"),
            (Locale::Ja, "JA", "ja"),
            (Locale::Ko, "KO", "en"),
        ] {
            GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(target_loc, cx));
            window.render_frame(cx);
            assert_eq!(cx.global::<GlobalStore>().read(cx).locale, target_loc);
            assert_eq!(&*gpui_kit::component::locale(), expected_gpui);
            assert_eq!(
                window.find("btn-toggle-locale").label(),
                Some(expected_badge)
            );
            for fid in [
                "filter-select-max-subs",
                "filter-select-min-mult",
                "filter-select-lang",
                "filter-select-window",
                "filter-select-per-channel",
                "filter-select-style",
                "filter-select-sort",
                "btn-export-outliers",
            ] {
                let fb = window.find(fid).bounds();
                assert_eq!(fb.size.height, FILTER_CONTROL_HEIGHT);
                assert!(
                    fb.bottom() <= px(176.0),
                    "{target_loc:?} filter control `{fid}` overflowed top filter bar: {fb:?}"
                );
            }
        }

        // MRU toggle right after Ja -> Ko swaps back to Ja, and toggling again swaps back to Ko
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::Ja);
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::Ko);

        // 4. Switch back to English (and click #btn-toggle-locale dropdown trigger cleanly without panic)
        window.click("btn-toggle-locale", cx);
        window.render_frame(cx);
        GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(Locale::En, cx));
    });
    assert!(zh_check.is_ok());

    let en_check = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::En);
        assert_eq!(&*gpui_kit::component::locale(), "en");
        assert_eq!(
            window.find("topbar-quick-search").placeholder(),
            Some(tr::workspace::search_placeholder(Locale::En, PRIMARY_MOD).as_str())
        );
        assert_eq!(
            window.find("btn-scout-active-pack").label(),
            Some("Scan \"Indie SaaS & Apps\" Outliers")
        );
    });
    assert!(en_check.is_ok());

    cx.run_until_parked();
    assert!(paths.sqlite_db_path().is_file());
    assert!(paths.settings_file_path().is_file());
}

#[gpui_kit::test]
fn cold_start_empty_settings_button_and_global_shortcuts_open_dialogs(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);
    let cmd_comma = if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    };
    let cmd_n = if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-n"
    };
    let cmd_k = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };

    // 1. Cold start with no API key: clicking the empty-state "Open Settings (Cmd+,)" button opens SettingsDialog
    let click_btn = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert!(window.find("empty-open-settings").visible());

        window.click("empty-open-settings", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("settings-api-key").visible());
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 2. Pressing Cmd+, (even with no input focused!) dispatches OpenSettings -> opens SettingsDialog
        window.press(cmd_comma, cx);
    });
    assert!(click_btn.is_ok());

    let after_cmd_comma = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("settings-api-key").visible());

        // Type an API key into SettingsDialog and click Save
        window.click("settings-api-key", cx);
        window.input("AIzaSyHeadlessRegressionKey123", cx);
        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 3. Clicking top scope bar "+ New" button opens PackEditorDialog immediately
        window.click("btn-new-custom-pack", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("pack-editor-name").visible());
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 4. Pressing Cmd+N opens PackEditorDialog via deferred global action
        window.press(cmd_n, cx);
    });
    assert!(after_cmd_comma.is_ok());

    let after_cmd_n = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("pack-editor-name").visible());
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 5. Pressing Cmd+K focuses topbar quick-search
        window.press(cmd_k, cx);
    });
    assert!(after_cmd_n.is_ok());

    let after_cmd_k = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.input("boring saas", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value(),
            Some("boring saas")
        );
    });
    assert!(after_cmd_k.is_ok());

    cx.run_until_parked();
    let saved_key =
        outspike::storage::secrets::read_youtube_api_key_with_paths_and_env(&paths, None)
            .unwrap_or_else(|e| panic!("saved key must persist: {e}"));
    assert_eq!(saved_key, "AIzaSyHeadlessRegressionKey123");
    let raw_on_disk = std::fs::read_to_string(paths.fallback_secret_file_path())
        .unwrap_or_else(|e| panic!("encrypted vault file must exist: {e}"));
    assert!(raw_on_disk.starts_with(outspike::storage::secrets::VAULT_ENVELOPE_PREFIX));
    assert!(!raw_on_disk.contains("AIzaSyHeadlessRegressionKey123"));
}

#[gpui_kit::test]
fn reset_filters_clears_topbar_quick_search_and_card_title_sits_strictly_below_4x3_cover(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (temp, _paths, window, ws) = mount_isolated_workspace(cx);
    let thumb_file = temp.path().join("hqdefault_4x3.bmp");
    write_4x3_bmp_fixture(&thumb_file);

    let mut v1_raw = (*make_fixture_outlier(
        "vid_cover_test",
        "Why Video Titles Must Never Overlap The 16:9 Thumbnail Stage",
        "ch_cover",
        PACK_INDIE_SAAS,
        8_200,
        510_000,
        64.5,
    ))
    .clone();
    v1_raw.local_thumb_path = Some(thumb_file);
    let v1 = Arc::new(v1_raw);

    let v2 = make_fixture_outlier(
        "vid_other_test",
        "Building Local-First Desktop Apps With GPUI",
        "ch_gpui",
        PACK_INDIE_SAAS,
        6_400,
        390_000,
        41.0,
    );
    let v3 = make_fixture_outlier(
        "vid_col3_test",
        "Solo Founder Bootstraps Boring Utility",
        "ch_col3",
        PACK_INDIE_SAAS,
        5_200,
        290_000,
        35.0,
    );
    let v4 = make_fixture_outlier(
        "vid_col4_test",
        "Reverse Engineering High Retention Storytelling",
        "ch_col4",
        PACK_INDIE_SAAS,
        4_800,
        260_000,
        32.0,
    );
    let v5 = make_fixture_outlier(
        "vid_col5_test",
        "Zero-Ad Organic Packaging Teardown Case Study",
        "ch_col5",
        PACK_INDIE_SAAS,
        3_900,
        240_000,
        30.0,
    );

    // 1. Seed 5 cards with a real 480x360 (4:3) cover image on disk so 2, 3, 4, and 5-column layouts are all populated
    let seed_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(
                &[v1.clone(), v2.clone(), v3.clone(), v4.clone(), v5.clone()],
                cx,
            );
        });
        window.render_frame(cx);
    });
    assert!(seed_step.is_ok());

    // Let GPUI's background image decoder load the 480x360 BMP so `Img` knows intrinsic 4:3 dimensions
    cx.run_until_parked();

    let toggle_sb = if cfg!(target_os = "macos") {
        "cmd-b"
    } else {
        "ctrl-b"
    };
    let toggle_insp = if cfg!(target_os = "macos") {
        "cmd-i"
    } else {
        "ctrl-i"
    };

    // Assert full-width 16:9 proportional cover (zero right-side gap!) + non-overlapping title across 2, 3, 4, and 5 columns:
    // - Initial (sidebar ON, inspector ON at 1440px) -> 2 columns
    // In full-width list mode (no narrow right drawer) at 1440px window width:
    // - Initial (sidebar ON) -> 4 columns
    // - Toggle sidebar OFF -> 5 columns
    // - Toggle sidebar ON -> 4 columns
    let _ = toggle_insp;
    let column_transitions: [(Option<&str>, usize); 3] =
        [(None, 4), (Some(toggle_sb), 5), (Some(toggle_sb), 4)];

    for (k1, expected_cols) in column_transitions {
        if let Some(key) = k1 {
            let step = cx.update_window(window.into(), |_, window, cx| {
                window.press(key, cx);
            });
            assert!(step.is_ok());
        }
        cx.run_until_parked();

        let verify_cols = cx.update_window(window.into(), |_, window, cx| {
            // Render twice so the live canvas width sensor flushes next-frame column geometry
            window.render_frame(cx);
            window.render_frame(cx);

            let cols = ws.read(cx).radar_grid_view().read(cx).active_column_count();
            assert_eq!(
                cols, expected_cols,
                "expected {expected_cols} columns at current pane configuration"
            );

            let card_bounds = window.find("outlier-card-vid_cover_test").bounds();
            let stage_bounds = window.find("outlier-thumb-stage-vid_cover_test").bounds();
            let img_bounds = window.find("outlier-thumb-img-vid_cover_test").bounds();
            let title_bounds = window.find("outlier-title-vid_cover_test").bounds();

            let expected_stage_w = card_bounds.size.width - px(2.0);
            let expected_16x9_h = px((stage_bounds.size.width.as_f32() * 9.0 / 16.0).round());

            assert!(
                (stage_bounds.size.width - expected_stage_w).abs() <= px(0.5),
                "[{expected_cols} cols] cover stage width ({stage_bounds:?}) must fill 100% of inner card width ({card_bounds:?})"
            );
            assert!(
                (stage_bounds.size.height - expected_16x9_h).abs() <= px(1.0),
                "[{expected_cols} cols] cover stage height ({stage_bounds:?}) must scale proportionally at 16:9 ({expected_16x9_h:?})"
            );
            assert!(
                (img_bounds.size.width - stage_bounds.size.width).abs() <= px(0.5),
                "[{expected_cols} cols] 4:3 cover image width ({img_bounds:?}) must span 100% left-to-right of stage ({stage_bounds:?}) with zero right-side empty gap"
            );
            assert!(
                (img_bounds.size.height - stage_bounds.size.height).abs() <= px(0.5),
                "[{expected_cols} cols] 4:3 cover image height ({img_bounds:?}) must match 16:9 stage ({stage_bounds:?})"
            );
            assert!(
                title_bounds.origin.y >= stage_bounds.bottom(),
                "[{expected_cols} cols] card title ({title_bounds:?}) must render strictly below video cover ({stage_bounds:?})"
            );
            assert!(
                title_bounds.origin.y >= img_bounds.bottom(),
                "[{expected_cols} cols] card title ({title_bounds:?}) must never overlap painted image ({img_bounds:?})"
            );
            assert!(window.find("outlier-channel-vid_cover_test").visible());
        });
        assert!(verify_cols.is_ok());
    }

    // 2a. Type a partial keyword in topbar-quick-search -> top filter-bar Reset button clears topbar-quick-search
    let type_partial = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("topbar-quick-search", cx);
        window.input("GPUI", cx);
    });
    assert!(type_partial.is_ok());

    let click_bar_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("topbar-quick-search").value(), Some("GPUI"));
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );
        assert!(window.find("filter-bar-reset").visible());
        assert!(
            window.find("filter-select-sort").bounds().bottom() <= px(176.0),
            "filter-select-sort must stay inside top header even when Reset is visible"
        );

        window.click("filter-bar-reset", cx);
        window.render_frame(cx);
    });
    assert!(click_bar_reset.is_ok());

    let verify_bar_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value().unwrap_or(""),
            "",
            "clicking filter-bar Reset must clear topbar-quick-search input"
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            5
        );

        // 2b. Type an unmatched keyword -> empty-state "Reset Filters" button ALSO clears topbar-quick-search
        window.click("topbar-quick-search", cx);
        window.input("UnmatchedZeroHitQuery999", cx);
    });
    assert!(verify_bar_reset.is_ok());

    let click_empty_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            0
        );
        assert!(window.find("empty-reset-filters").visible());

        window.click("empty-reset-filters", cx);
        window.render_frame(cx);
    });
    assert!(click_empty_reset.is_ok());

    let verify_empty_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value().unwrap_or(""),
            "",
            "clicking empty-state Reset Filters must also clear topbar-quick-search input"
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            5
        );
    });
    assert!(verify_empty_reset.is_ok());
}

#[gpui_kit::test]
fn workspace_thumbnail_caches_prevent_global_asset_leak_evict_lru_and_flush_on_clear(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    // Write 6 real 1280x720 PNG thumbnails to isolated cache dir
    let thumb_dir = paths.thumb_cache_dir();
    std::fs::create_dir_all(&thumb_dir).unwrap_or_else(|e| panic!("mkdir thumbs: {e}"));
    let mut outliers = Vec::with_capacity(6);
    let mut thumb_paths = Vec::with_capacity(6);
    for i in 0..6_u32 {
        let vid = format!("vid_mem_{i}");
        let p = thumb_dir.join(format!("{vid}.png"));
        let img =
            image::RgbImage::from_pixel(1280, 720, image::Rgb([30 + (i as u8) * 35, 90, 200]));
        img.save_with_format(&p, image::ImageFormat::Png)
            .unwrap_or_else(|e| panic!("write fixture thumb {vid}: {e}"));
        let mut rec = (*make_fixture_outlier(
            &vid,
            &format!("Memory Audit Video #{i}"),
            &format!("ch_mem_{i}"),
            PACK_INDIE_SAAS,
            4_000,
            240_000,
            30.0 - f64::from(i),
        ))
        .clone();
        rec.local_thumb_path = Some(p.clone());
        thumb_paths.push(p);
        outliers.push(Arc::new(rec));
    }

    // Seed all 6 cards into the Workspace and render through virtualized RadarGridView + InspectorView
    let seed_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&outliers, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
    });
    assert!(seed_step.is_ok());
    cx.run_until_parked();

    let after_grid_decode = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let grid_cache = ws.read(cx).radar_grid_view().read(cx).thumb_cache().clone();
        let grid_state = grid_cache.read(cx);
        assert!(
            grid_state.loaded_image_count() >= 4,
            "visible grid cards must decode via RadarGridView's bounded cache"
        );
        // Every visible 1280x720 card must be downscaled to 640x360 (921,600 bytes vs 3,686,400 bytes)
        let first_res = Resource::from(thumb_paths[0].clone());
        let grid_img = grid_state
            .get_loaded(&first_res)
            .unwrap_or_else(|| panic!("first grid thumbnail must be cached"));
        assert_eq!(grid_img.size(0).width.0, 640);
        assert_eq!(grid_img.size(0).height.0, 360);

        // Open VideoDetail so Focused Video Detail Studio decodes full 1280x720 legibility cover
        let first_pick = Arc::clone(&outliers[0]);
        GlobalStore::get(cx).update(cx, |store, cx| store.open_video_detail(first_pick, cx));
        window.render_frame(cx);
    });
    assert!(after_grid_decode.is_ok());
    cx.run_until_parked();

    let after_detail_decode = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let first_res = Resource::from(thumb_paths[0].clone());
        let insp_cache = ws.read(cx).inspector_view().read(cx).thumb_cache().clone();
        let insp_img = insp_cache
            .read(cx)
            .get_loaded(&first_res)
            .unwrap_or_else(|| panic!("selected inspector thumbnail must be cached"));
        assert_eq!(insp_img.size(0).width.0, 1280);
        assert_eq!(insp_img.size(0).height.0, 720);
    });
    assert!(after_detail_decode.is_ok());

    // Open all 6 videos sequentially in VideoDetail so Inspector cycles past its 4-entry LRU cap
    for outlier in &outliers {
        let pick = Arc::clone(outlier);
        let _ = cx.update_window(window.into(), |_, window, cx| {
            GlobalStore::get(cx).update(cx, |store, cx| store.open_video_detail(pick, cx));
            window.render_frame(cx);
        });
        cx.run_until_parked();
        let _ = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
        });
    }

    let verify_bounds_and_flush = cx.update_window(window.into(), |_, _window, cx| {
        let insp_cache = ws.read(cx).inspector_view().read(cx).thumb_cache().clone();
        let insp_state = insp_cache.read(cx);
        assert!(
            insp_state.len() <= INSPECTOR_THUMB_MAX_ENTRIES,
            "inspector cache len ({}) must never exceed cap ({})",
            insp_state.len(),
            INSPECTOR_THUMB_MAX_ENTRIES
        );
        assert!(
            insp_state.total_decoded_bytes() <= INSPECTOR_THUMB_MAX_BYTES,
            "inspector decoded bytes ({}) must stay <= budget ({})",
            insp_state.total_decoded_bytes(),
            INSPECTOR_THUMB_MAX_BYTES
        );
        // Oldest two videos must have been evicted from the 4-entry inspector LRU
        assert!(!insp_state.contains(&Resource::from(thumb_paths[0].clone())));
        assert!(!insp_state.contains(&Resource::from(thumb_paths[1].clone())));
        assert!(insp_state.contains(&Resource::from(thumb_paths[5].clone())));

        // Critical invariant: ZERO thumbnails may leak into GPUI's unbounded App::loading_assets
        for path in &thumb_paths {
            assert!(
                !ImageSource::from(path.clone()).is_asset_cached(cx),
                "thumbnail {} leaked into global App::loading_assets",
                path.display()
            );
        }

        // Clearing local caches emits StoreEvent::CachesCleared
        GlobalStore::get(cx).update(cx, AppStore::clear_local_caches_adopted);
    });
    assert!(verify_bounds_and_flush.is_ok());

    // After GPUI flushes StoreEvent subscribers, BOTH grid and inspector image caches must be empty
    cx.run_until_parked();
    let verify_flushed = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let grid_cache = ws.read(cx).radar_grid_view().read(cx).thumb_cache().clone();
        let insp_cache = ws.read(cx).inspector_view().read(cx).thumb_cache().clone();
        assert!(grid_cache.read(cx).is_empty());
        assert_eq!(grid_cache.read(cx).total_decoded_bytes(), 0);
        assert!(insp_cache.read(cx).is_empty());
        assert_eq!(insp_cache.read(cx).total_decoded_bytes(), 0);
    });
    assert!(verify_flushed.is_ok());
}

#[gpui_kit::test]
fn cold_start_hydration_prunes_expired_sqlite_api_cache(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let temp_dir = TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let paths = AppPaths::from_isolated_root(temp_dir.path());
    let db_path = paths.sqlite_db_path();

    // Pre-seed one expired (>24h old) and one fresh api_cache row before AppStore boots
    let now_unix = chrono::Utc::now().timestamp();
    let conn = open_db(&db_path).unwrap_or_else(|e| panic!("open db: {e}"));
    put_api_cache_at(
        &conn,
        "stale_key",
        "videos",
        "{\"stale\":true}",
        now_unix - 100_000,
    )
    .unwrap_or_else(|e| panic!("insert stale cache: {e}"));
    put_api_cache_at(
        &conn,
        "fresh_key",
        "videos",
        "{\"fresh\":true}",
        now_unix - 60,
    )
    .unwrap_or_else(|e| panic!("insert fresh cache: {e}"));
    drop(conn);

    cx.update(|cx| {
        gpui_kit::init(cx);
        let paths_for_store = paths.clone();
        let store = cx.new(|cx| {
            let mut s = AppStore::new_with_paths(AppSettings::default(), paths_for_store, cx);
            s.set_auto_network_fetch(false);
            s
        });
        cx.set_global(GlobalStore::new(store));
    });
    cx.run_until_parked();

    let verify_conn = open_db(&db_path).unwrap_or_else(|e| panic!("reopen db: {e}"));
    // Query with an unlimited TTL (i64::MAX) to prove the expired row was physically deleted
    let stale_row = get_api_cache_at(&verify_conn, "stale_key", now_unix, i64::MAX)
        .unwrap_or_else(|e| panic!("query stale: {e}"));
    let fresh_row = get_api_cache_at(&verify_conn, "fresh_key", now_unix, i64::MAX)
        .unwrap_or_else(|e| panic!("query fresh: {e}"));
    assert!(
        stale_row.is_none(),
        "expired api_cache entries must be deleted during cold-start hydration"
    );
    assert_eq!(fresh_row.as_deref(), Some("{\"fresh\":true}"));
}
