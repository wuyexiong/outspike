use crate::{GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, scroll_into_view};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AppContext as _, ElementId, TestAppContext};
use outspike::core::{
    creator_lab::{ChannelDnaInput, analyze_channel_dna},
    models::{RadarViewMode, WatchedChannel},
    niche_presets::PACK_INDIE_SAAS,
};
use outspike::dialogs::open_settings_dialog;
use outspike::states::{AppStore, GlobalStore, NavTarget};
use outspike::storage::{
    db::{hide_video, list_hidden_video_ids, open_db},
    settings::AppSettings,
};
use std::sync::Arc;

/// Menu item index 2 inside the unified video context menu:
/// `0 = Open on YouTube`, `1 = Separator`, `2 = Hide / Restore this video`.
const CTX_MENU_TOGGLE_HIDE_IX: usize = 2;

/// Right-clicks `target_id`, flushes `ContextMenu`'s `window.defer`, asserts `"popup-menu"`
/// is visible, and clicks the Hide/Restore menu item.
fn right_click_and_toggle_hide(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    target_id: &'static str,
) {
    let open_res = cx.update_window(window, |_, window, cx| {
        window.right_click(target_id, cx);
    });
    assert!(open_res.is_ok(), "right_click on {target_id} failed");
    cx.run_until_parked();

    let click_res = cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.find("popup-menu").visible(),
            "context menu did not open on right_click({target_id})"
        );
        window
            .within("popup-menu")
            .click(ElementId::from(CTX_MENU_TOGGLE_HIDE_IX), cx);
        window.render_frame(cx);
    });
    assert!(
        click_res.is_ok(),
        "clicking Hide/Restore in popup-menu for {target_id} failed"
    );
    cx.run_until_parked();
}

#[gpui_kit::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end hidden-video context-menu integration suite covers Outlier Grid, Compact Table, Watchlist single-channel focus, Creator Lab Packaging Wall, Video Detail Studio, Settings reset, and SQLite persistence."
)]
fn hide_and_restore_video_cards_across_all_channels_and_views(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_tmp, paths, window, workspace) = mount_isolated_workspace(cx);
    let win_handle: AnyWindowHandle = window.into();
    let db_path = paths.sqlite_db_path();

    let alpha_first = make_fixture_outlier(
        "vid_hide_a1",
        "Solo Dev Built $18K MRR Tool",
        "UC_CH_ALPHA",
        PACK_INDIE_SAAS,
        8_400,
        142_000,
        14.2,
    );
    let alpha_second = make_fixture_outlier(
        "vid_hide_a2",
        "Why I Rewrote My SaaS In Rust",
        "UC_CH_ALPHA",
        PACK_INDIE_SAAS,
        8_400,
        96_000,
        9.6,
    );
    let beta_video = make_fixture_outlier(
        "vid_hide_b1",
        "Micro-SaaS Launch Teardown",
        "UC_CH_BETA",
        PACK_INDIE_SAAS,
        11_200,
        118_000,
        11.8,
    );

    // 1. Outlier Scout Grid: zero 4th thumbnail icon, right-click context menu hides & restores cleanly
    let seed_step = cx.update_window(win_handle, |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(
                &[
                    Arc::clone(&alpha_first),
                    Arc::clone(&alpha_second),
                    Arc::clone(&beta_video),
                ],
                cx,
            );
            store.toggle_compare_video("vid_hide_a1", cx);
        });
        window.render_frame(cx);

        assert!(window.find("outlier-card-vid_hide_a1").visible());
        assert!(
            window.find_all("outlier-hide-vid_hide_a1").is_empty(),
            "card thumbnail must NOT render a 4th hide icon to prevent misclicks"
        );
        assert!(window.find_all("btn-toggle-hidden-videos").is_empty());
    });
    assert!(seed_step.is_ok());

    // Right-click card -> click "Hide this video"
    right_click_and_toggle_hide(cx, win_handle, "outlier-card-vid_hide_a1");

    let verify_grid_hide = cx.update_window(win_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!workspace.read(cx).is_inspector_open());
        assert!(window.find_all("outlier-card-vid_hide_a1").is_empty());
        assert!(window.find("outlier-card-vid_hide_a2").visible());
        assert!(window.find("btn-toggle-hidden-videos").visible());
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert!(store.is_video_hidden("vid_hide_a1"));
            assert_eq!(store.outlier_pool_count(), 2);
            assert_eq!(store.visible_hidden_count(), 1);
            assert_eq!(store.compare_selected_ids.len(), 0);
        }

        // Toggle Hidden view -> banner & hidden card appear
        window.click("btn-toggle-hidden-videos", cx);
        window.render_frame(cx);
        assert!(window.find("hidden-videos-banner").visible());
        assert!(window.find("outlier-card-vid_hide_a1").visible());
        assert!(window.find_all("outlier-card-vid_hide_a2").is_empty());
    });
    assert!(verify_grid_hide.is_ok());

    // Right-click hidden card -> Restore brings it back & automatically exits hidden view
    right_click_and_toggle_hide(cx, win_handle, "outlier-card-vid_hide_a1");

    let switch_to_table = cx.update_window(win_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_all("hidden-videos-banner").is_empty());
        assert!(window.find("outlier-card-vid_hide_a1").visible());
        assert!(window.find("outlier-card-vid_hide_a2").visible());
        assert!(!cx.global::<GlobalStore>().read(cx).show_hidden_videos);

        // Switch to Compact Table -> no 3rd row icon
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_radar_view_mode(RadarViewMode::CompactTable, cx);
        });
        window.render_frame(cx);
        assert!(window.find("table-row-vid_hide_b1").visible());
        assert!(window.find_all("table-hide-vid_hide_b1").is_empty());
    });
    assert!(switch_to_table.is_ok());

    // Right-click Compact Table row -> Hide
    right_click_and_toggle_hide(cx, win_handle, "table-row-vid_hide_b1");

    let verify_table_and_open_wl = cx.update_window(win_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!workspace.read(cx).is_inspector_open());
        assert!(window.find_all("table-row-vid_hide_b1").is_empty());

        window.click("btn-toggle-hidden-videos", cx);
        window.render_frame(cx);
        assert!(window.find("table-row-vid_hide_b1").visible());
        window.click("btn-restore-view-hidden", cx);
        window.render_frame(cx);
        assert!(window.find("table-row-vid_hide_b1").visible());
        assert!(window.find("table-row-vid_hide_a1").visible());

        // 2. Watchlist focused single channel
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_radar_view_mode(RadarViewMode::Grid, cx);
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_CH_BETA".to_owned(),
                    channel_title: "Beta Channel".to_owned(),
                    channel_handle: "@betachannel".to_owned(),
                    subs: 11_200,
                    median_views: 10_000,
                    group_name: "SaaS".to_owned(),
                    added_at_unix: chrono::Utc::now().timestamp(),
                },
                cx,
            );
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
            store.set_watchlist_focused_channel(Some("UC_CH_BETA".to_owned()), cx);
        });
        window.render_frame(cx);
        assert!(window.find("outlier-card-vid_hide_b1").visible());
    });
    assert!(verify_table_and_open_wl.is_ok());

    // Right-click hide the only video in focused Watchlist channel
    right_click_and_toggle_hide(cx, win_handle, "outlier-card-vid_hide_b1");

    let verify_wl_and_open_lab = cx.update_window(win_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_all("outlier-card-vid_hide_b1").is_empty());
        assert!(window.find("empty-show-hidden").visible());
        assert!(window.find("empty-restore-all-hidden").visible());

        // Re-seeding / merging the same video (simulating a rescan or RSS refresh) MUST NOT resurrect it
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[Arc::clone(&beta_video)], cx);
        });
        window.render_frame(cx);
        assert!(window.find_all("outlier-card-vid_hide_b1").is_empty());
        assert!(
            cx.global::<GlobalStore>()
                .read(cx)
                .is_video_hidden("vid_hide_b1")
        );

        // Click empty-restore-all-hidden -> restores immediately
        window.click("empty-restore-all-hidden", cx);
        window.render_frame(cx);
        assert!(window.find("outlier-card-vid_hide_b1").visible());

        // 3. Creator Lab Packaging Wall
        let profile = analyze_channel_dna(
            ChannelDnaInput {
                channel_id: "UC_CH_ALPHA".to_owned(),
                channel_handle: "@alphacreator".to_owned(),
                channel_title: "Alpha Creator".to_owned(),
                channel_url: "https://www.youtube.com/@alphacreator".to_owned(),
                channel_published_at: Some("2025-01-01".to_owned()),
                subs: 8_400,
                video_count: 10,
                is_self_channel: false,
                raw_uploads: vec![(*alpha_first).clone(), (*alpha_second).clone()],
            },
            chrono::Utc::now(),
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_creator_profile(profile, true, cx);
        });
        window.render_frame(cx);
        scroll_into_view(window, "creator-lab-scroll", "wall-tile-vid_hide_a1", cx);
        assert!(window.find("wall-tile-vid_hide_a1").visible());
        assert!(window.find_all("wall-hide-vid_hide_a1").is_empty());
    });
    assert!(verify_wl_and_open_lab.is_ok());

    // Right-click Packaging Wall tile -> Hide
    right_click_and_toggle_hide(cx, win_handle, "wall-tile-vid_hide_a1");

    // 4. Verify Packaging Wall hide/restore + Video Detail Studio + Settings Restore All
    let step_lab_detail_settings = cx.update_window(win_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!workspace.read(cx).is_inspector_open());
        assert!(window.find_all("wall-tile-vid_hide_a1").is_empty());
        assert!(window.find("wall-tile-vid_hide_a2").visible());
        assert!(window.find("btn-wall-toggle-hidden").visible());

        window.click("btn-wall-toggle-hidden", cx);
        window.render_frame(cx);
        assert!(window.find("wall-tile-vid_hide_a1").visible());
        assert!(window.find("btn-wall-restore-hidden").visible());

        window.click("btn-wall-restore-hidden", cx);
        window.render_frame(cx);
        assert!(window.find("wall-tile-vid_hide_a1").visible());
        assert!(window.find("wall-tile-vid_hide_a2").visible());

        // Focused Video Detail Studio: hiding open video steps cleanly to next sibling
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::OutlierScout, cx);
            store.open_video_detail(Arc::clone(&alpha_first), cx);
        });
        window.render_frame(cx);
        assert!(workspace.read(cx).is_inspector_open());
        assert!(window.find("btn-detail-toggle-hide").visible());

        window.click("btn-detail-toggle-hide", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert!(store.is_video_hidden("vid_hide_a1"));
            assert_ne!(
                store.selected_video.as_ref().map(|v| v.video_id.as_str()),
                Some("vid_hide_a1"),
                "hiding currently inspected video must advance to next sibling"
            );
        }

        // Open Settings -> General and verify global Hidden Video Cards box & Restore All button
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        scroll_into_view(
            window,
            "settings-section-scroll",
            "btn-settings-restore-all-hidden",
            cx,
        );
        assert!(window.find("settings-hidden-videos-box").visible());
        assert!(window.find("settings-hidden-count-badge").visible());
        assert!(window.find("btn-settings-restore-all-hidden").visible());

        window.click("btn-settings-restore-all-hidden", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).hidden_videos_count(), 0);

        // Hide vid_hide_a2 to verify FIFO background SQLite persistence
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.hide_video("vid_hide_a2", Some("Rust Rewrite"), cx);
        });
    });
    assert!(step_lab_detail_settings.is_ok());

    // Wait for background SQLite write and verify persistence on disk
    cx.run_until_parked();
    let conn = open_db(&db_path).unwrap_or_else(|e| panic!("open db failed: {e}"));
    let persisted = list_hidden_video_ids(&conn).unwrap_or_else(|e| panic!("list failed: {e}"));
    assert_eq!(persisted, vec!["vid_hide_a2".to_owned()]);

    // Verify pre-existing SQLite hidden_videos hydrate on cold start of a fresh AppStore
    let _ = hide_video(&conn, "vid_cold_start_hidden");
    drop(conn);

    let cold_store =
        cx.new(|cx| AppStore::new_with_paths(AppSettings::default(), paths.clone(), cx));
    cx.run_until_parked();
    cx.read(|cx| {
        let s = cold_store.read(cx);
        assert!(s.is_video_hidden("vid_hide_a2"));
        assert!(s.is_video_hidden("vid_cold_start_hidden"));
        assert_eq!(s.hidden_videos_count(), 2);
    });
}
