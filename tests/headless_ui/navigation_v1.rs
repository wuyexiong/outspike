//! Headless UI acceptance suite for V1 Intent-First Primary Navigation, Top Niche Scope Pill Bar,
//! Physically Isolated Dual Pools (`OutlierScout` vs `FreshBreakouts`), Clean Decoupled Toolbars
//! (`ChannelWatchlist` & `SavedBookmarks`), Dual-Track Seed Editor, and Lossless `VideoDetail` Scroll Restoration.

use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace,
    mount_isolated_workspace_with_size,
};
use gpui_kit::AppContext as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Focusable as _, ScrollDelta, TestAppContext, point, px, size};
use outspike::core::models::{RadarMode, RadarViewMode, WatchedChannel};
use outspike::core::niche_presets::{
    PACK_CYCLING_GEAR, PACK_INDIE_SAAS, PACK_TECH_AI, find_builtin_pack,
};
use outspike::states::{GlobalStore, NavTarget, PackScope};
use outspike::storage::db::{get_niche_pack, open_db};
use outspike::storage::settings::load_settings_from;
use std::sync::Arc;

#[gpui_kit::test]
fn v1_min_window_1120px_preserves_3_column_cover_wall_and_1440px_4_columns(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let cards: Vec<Arc<_>> = (0..6)
        .map(|ix| {
            make_fixture_outlier(
                &format!("vid_v1_col_{ix}"),
                &format!("V1 Column Breakpoint Verification Video #{ix}"),
                &format!("UC_V1_COL_{ix}"),
                PACK_INDIE_SAAS,
                10_000,
                250_000,
                25.0,
            )
        })
        .collect();

    // 1. Minimum desktop window 1120x640 with V1 236px left sidebar visible -> strictly 3 columns!
    let (_tmp_min, _paths_min, win_min, ws_min) =
        mount_isolated_workspace_with_size(cx, size(px(1120.0), px(640.0)));
    let check_1120 = cx.update_window(win_min.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&cards, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        assert_eq!(window.find_all("sidebar-item").len(), 7);
        assert_eq!(
            ws_min.read(cx).radar_grid_view().read(cx).active_column_count(),
            3,
            "1120px minimum window with V1 single left sidebar must preserve 3-column 16:9 cover wall"
        );
    });
    assert!(check_1120.is_ok());

    // 2. Default desktop window 1440x900 with V1 left sidebar visible -> strictly 4 columns!
    let (_tmp_std, _paths_std, win_std, ws_std) = mount_isolated_workspace(cx);
    let check_1440 = cx.update_window(win_std.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&cards, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        assert_eq!(
            ws_std
                .read(cx)
                .radar_grid_view()
                .read(cx)
                .active_column_count(),
            4,
            "1440px default window with V1 single left sidebar must render 4-column 16:9 cover wall"
        );
    });
    assert!(check_1440.is_ok());
}

#[gpui_kit::test]
fn v1_isolated_dual_pools_zero_cross_pollution_and_decoupled_four_toolbars(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);

    // Low-sub outlier hit (`14K` subs, `18.5x` median) in `indie_saas`
    let v_outlier_small = make_fixture_outlier(
        "vid_v1_lowsub_indie",
        "How My Boring App Hit $35K/Month With Zero Ads",
        "UC_V1_LOWSUB_01",
        PACK_INDIE_SAAS,
        14_000,
        260_000,
        18.5,
    );

    // Mega-channel Fresh Breakout surge (`2.8M` subs, `8h` old, `45,000 VPH`, `1.8x` cumulative) in `tech_ai`
    let mut v_fresh_mega_raw = (*make_fixture_outlier(
        "vid_v1_mega_fresh",
        "Claude 5 & Cursor Agents Live Benchmark",
        "UC_V1_MEGA_3M",
        PACK_TECH_AI,
        2_800_000,
        360_000,
        1.8,
    ))
    .clone();
    v_fresh_mega_raw.age_hours = 8.0;
    v_fresh_mega_raw.age_days = 0.33;
    v_fresh_mega_raw.views_per_hour = 45_000;
    v_fresh_mega_raw.velocity_multiplier = 19.4;
    let v_fresh_mega = Arc::new(v_fresh_mega_raw);

    let step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers_for_mode(
                RadarMode::Outlier,
                std::slice::from_ref(&v_outlier_small),
                cx,
            );
            store.seed_test_outliers_for_mode(
                RadarMode::FreshBreakout,
                std::slice::from_ref(&v_fresh_mega),
                cx,
            );
            store.toggle_bookmark(&v_fresh_mega, cx);
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_V1_LOWSUB_01".to_owned(),
                    channel_title: "Small Indie Builder".to_owned(),
                    channel_handle: "@smallindiebuilder".to_owned(),
                    subs: 14_000,
                    median_views: 14_000,
                    group_name: "Indie".to_owned(),
                    added_at_unix: 1_766_000_000,
                },
                cx,
            );
        });
        window.render_frame(cx);

        // 1. Default landing is `OutlierScout` (Grid view): 2.8M-sub Fresh hit NEVER pollutes Outlier pool or pack counts!
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.active_nav, NavTarget::OutlierScout);
            assert_eq!(store.radar_view_mode, RadarViewMode::Grid);
            assert_eq!(store.outlier_pool_count(), 1);
            assert_eq!(store.fresh_pool_count(), 1);
            assert_eq!(
                store.pack_hit_count_for_mode(RadarMode::Outlier, PACK_TECH_AI),
                0,
                "FreshBreakout 2.8M-sub mega-channel hit must never increment Outlier pack count"
            );
            assert_eq!(
                store.pack_hit_count_for_mode(RadarMode::FreshBreakout, PACK_TECH_AI),
                1
            );
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "vid_v1_lowsub_indie");
        }
        assert!(window.find("radar-scope-bar").visible());
        assert!(window.find("radar-filter-bar").visible());
        assert!(window.find("filter-select-min-mult").visible());
        assert!(window.try_find("fresh-window-pills").is_none());

        // 2. Click `sidebar-nav-fresh` -> switches to `FreshBreakouts` with default `CompactTable` + `24h/5d/7d/14d` pills!
        window.click("sidebar-nav-fresh", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.active_nav, NavTarget::FreshBreakouts);
            assert_eq!(
                store.radar_view_mode,
                RadarViewMode::CompactTable,
                "FreshBreakouts must default to 120Hz CompactTable leaderboard view"
            );
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "vid_v1_mega_fresh");
        }
        assert!(window.find("radar-scope-bar").visible());
        assert!(window.find("fresh-window-pills").visible());
        assert!(window.find("fresh-win-1d").visible());
        assert!(window.find("fresh-win-5d").visible());
        assert!(window.find("fresh-win-7d").visible());
        assert!(window.find("fresh-win-14d").visible());
        assert!(
            window.try_find("filter-select-min-mult").is_none(),
            "FreshBreakouts toolbar must omit cumulative median multiplier dropdown"
        );
        assert!(
            window.try_find("filter-select-window").is_none(),
            "FreshBreakouts toolbar must omit 180d/365d window dropdown"
        );
        assert!(window.find("table-row-vid_v1_mega_fresh").visible());

        // Toggle FreshBreakouts to Grid view -> persists independently without altering OutlierScout's view mode!
        window.click("btn-view-grid", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).fresh_view_mode,
            RadarViewMode::Grid
        );

        // 3. Click `sidebar-nav-watchlist` -> ZERO `radar-scope-bar`, ZERO `radar-filter-bar`, ZERO discovery dropdowns!
        window.click("sidebar-nav-watchlist", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::ChannelWatchlist
        );
        assert!(window.find("watchlist-header-banner").visible());
        assert!(window.find("radar-view-switcher").visible());
        assert!(window.find("btn-export-outliers").visible());
        assert!(window.try_find("radar-scope-bar").is_none());
        assert!(window.try_find("radar-filter-bar").is_none());
        assert!(window.try_find("filter-select-max-subs").is_none());
        assert!(window.try_find("filter-select-min-mult").is_none());

        // 4. Click `sidebar-nav-saved` -> ZERO `radar-scope-bar`, ZERO discovery caps, clean 3-status toolbar!
        window.click("sidebar-nav-saved", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::SavedBookmarks
        );
        assert!(window.find("saved-workflow-filter-banner").visible());
        assert!(window.find("saved-status-filter-all").visible());
        assert!(window.find("radar-view-switcher").visible());
        assert!(window.find("btn-export-outliers").visible());
        assert!(window.try_find("radar-scope-bar").is_none());
        assert!(window.try_find("radar-filter-bar").is_none());
        assert!(window.try_find("filter-select-max-subs").is_none());
        assert!(window.try_find("filter-select-min-mult").is_none());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "vid_v1_mega_fresh"
        );

        // 5. Switch back to `sidebar-nav-outlier` -> Outlier pool still has strictly 1 low-sub video!
        window.click("sidebar-nav-outlier", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.active_nav, NavTarget::OutlierScout);
            assert_eq!(store.outlier_pool_count(), 1);
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "vid_v1_lowsub_indie");
        }
    });
    assert!(step.is_ok());

    cx.run_until_parked();
    let saved_settings = load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load settings: {e}"));
    assert_eq!(saved_settings.outlier_view_mode, RadarViewMode::Grid);
    assert_eq!(saved_settings.fresh_view_mode, RadarViewMode::Grid);
}

#[gpui_kit::test]
fn v1_scope_pinning_builtin_dual_seed_editor_and_video_detail_esc_scroll_restoration(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    // Seed 28 low-sub outliers in `tech_ai` so the grid scrolls multiple rows vertically
    let many_tech: Vec<Arc<_>> = (0_u32..28)
        .map(|ix| {
            make_fixture_outlier(
                &format!("vid_v1_scroll_{ix:02}"),
                &format!("Rust & AI Systems Outlier Case #{ix:02}"),
                &format!("UC_V1_SCR_{ix:02}"),
                PACK_TECH_AI,
                9_000 + u64::from(ix) * 400,
                180_000 + u64::from(ix) * 5_000,
                14.0 + f64::from(ix) * 0.5,
            )
        })
        .collect();

    // 1. Temporary unpinned pack pill + 1-click Pin persistence + Built-in Dual-Track Seed Editor & Restore
    let step_pin_and_seeds = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&many_tech, cx);
        });
        window.render_frame(cx);

        // Unpinned `cycling_gear` is NOT in top pill rail initially
        assert!(window.try_find("scope-pill-cycling_gear").is_none());

        // Selecting `cycling_gear` renders it as a temporary tail pill with 1-click `btn-pin-pack-cycling_gear`
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_pack_scope(PackScope::Pack(PACK_CYCLING_GEAR.into()), cx);
        });
        window.render_frame(cx);
        assert!(window.find("scope-pill-cycling_gear").visible());
        assert!(window.find("btn-pin-pack-cycling_gear").visible());

        // Click `btn-pin-pack-cycling_gear` -> permanently pins `cycling_gear` (temporary pin button disappears)
        window.click("btn-pin-pack-cycling_gear", cx);
        window.render_frame(cx);
        assert!(window.find("scope-pill-cycling_gear").visible());
        assert!(window.try_find("btn-pin-pack-cycling_gear").is_none());

        // Switch to pinned `scope-pill-tech_ai` -> `cycling_gear` REMAINS visible in top rail because it is now pinned!
        window.click("scope-pill-tech_ai", cx);
        window.render_frame(cx);
        assert!(window.find("scope-pill-cycling_gear").visible());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_scope(),
            &PackScope::Pack(PACK_TECH_AI.into())
        );

        // Click `btn-open-pack-seeds` on built-in `tech_ai` -> opens Dual-Track Seed Editor with both Outlier & Fresh columns!
        window.click("btn-open-pack-seeds", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("pack-editor-builtin-notice").visible());
        assert!(window.find("pack-editor-dual-seed-grid").visible());
        assert!(window.find("pack-editor-outlier-col").visible());
        assert!(window.find("pack-editor-fresh-col").visible());

        // Pause 1 Fresh seed (`pack-fresh-seed-toggle-0`) and append a custom Fresh phrase, then Save!
        window.click("pack-fresh-seed-toggle-0", cx);
        window.render_frame(cx);
        window.click("save-pack-editor", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(step_pin_and_seeds.is_ok());

    cx.run_until_parked();
    {
        let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
        let cycling_db = get_niche_pack(&conn, PACK_CYCLING_GEAR)
            .unwrap_or_else(|e| panic!("get cycling: {e}"))
            .unwrap_or_else(|| panic!("cycling_gear exists"));
        assert!(cycling_db.is_pinned, "pin toggle must persist to SQLite");

        let tech_db = get_niche_pack(&conn, PACK_TECH_AI)
            .unwrap_or_else(|e| panic!("get tech_ai: {e}"))
            .unwrap_or_else(|| panic!("tech_ai exists"));
        assert_eq!(tech_db.disabled_fresh_queries.len(), 1);
    }

    // Reopen `tech_ai` Dual-Track Seed Editor, click `btn-restore-single-builtin`, Save, and verify factory restore!
    let step_restore_builtin = cx.update_window(window.into(), |_, window, cx| {
        let form = outspike::dialogs::open_pack_editor_dialog_with_handle(
            cx.global::<GlobalStore>().read(cx).active_pack(),
            window,
            cx,
        );
        window.render_frame(cx);
        form.read(cx)
            .fresh_queries_state()
            .focus_handle(cx)
            .focus(window, cx);
        window.click("btn-restore-single-builtin", cx);
        window.render_frame(cx);
        window.click("save-pack-editor", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        let factory = find_builtin_pack(PACK_TECH_AI).unwrap_or_else(|| panic!("factory tech_ai"));
        let active_tech = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_pack()
            .unwrap_or_else(|| panic!("active tech_ai"));
        assert_eq!(active_tech.fresh_queries, factory.fresh_queries);
        assert_eq!(active_tech.disabled_fresh_queries.len(), 0);
    });
    assert!(step_restore_builtin.is_ok());

    // 2. Scroll down in `OutlierScout` (`PackScope::Pack("tech_ai")`), enter `VideoDetail`, press `escape`,
    //    and verify 100% lossless restoration of BOTH `PackScope` AND exact vertical scroll offset!
    let step_scroll_detail_roundtrip = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);

        let top_card_selector: gpui_kit::SharedString = {
            let store = cx.global::<GlobalStore>().read(cx);
            let first_vid = &store
                .visible_outliers
                .front()
                .unwrap_or_else(|| panic!("visible tech_ai outliers exist"))
                .video_id;
            format!("outlier-card-{first_vid}").into()
        };
        window.scroll(
            top_card_selector,
            ScrollDelta::Pixels(point(px(0.0), px(-320.0))),
            cx,
        );
        window.render_frame(cx);

        let offset_before = ws.read(cx).radar_grid_view().read(cx).scroll_handle().offset();
        assert!(
            offset_before.y < px(-50.0),
            "expected non-zero downward scroll offset before entering VideoDetail, got {offset_before:?}"
        );

        // Open selected video in full-width VideoDetail Studio
        GlobalStore::get(cx).update(cx, |store, cx| {
            let target = store
                .visible_outliers
                .get(4)
                .cloned()
                .unwrap_or_else(|| panic!("5th outlier exists"));
            store.open_video_detail(target, cx);
        });
        window.render_frame(cx);
        assert!(ws.read(cx).is_inspector_open());

        // Press `escape` to return to `OutlierScout`
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());

        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(store.active_nav, NavTarget::OutlierScout);
        assert_eq!(store.outlier_scope, PackScope::Pack(PACK_TECH_AI.into()));

        let offset_after = ws.read(cx).radar_grid_view().read(cx).scroll_handle().offset();
        assert!(
            (offset_after.y - offset_before.y).abs() <= px(0.5),
            "returning from VideoDetail via Esc must preserve exact list scroll offset ({offset_before:?} vs {offset_after:?})"
        );
    });
    assert!(step_scroll_detail_roundtrip.is_ok());
}
