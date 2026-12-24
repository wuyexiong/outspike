use crate::{GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, scroll_into_view};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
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

#[gpui_kit::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end hidden-video integration suite covers Outlier Grid, Compact Table, Watchlist single-channel focus, Creator Lab Packaging Wall, Video Detail Studio, Settings reset, and SQLite persistence."
)]
fn hide_and_restore_video_cards_across_all_channels_and_views(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_tmp, paths, window, workspace) = mount_isolated_workspace(cx);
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

    // 1. Outlier Scout Grid: hide card stops propagation, updates counts, removes from compare, toggles hidden view & restores
    let step_grid_and_table = cx.update_window(window.into(), |_, window, cx| {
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
        assert!(window.find("outlier-hide-vid_hide_a1").visible());
        assert!(window.find_all("btn-toggle-hidden-videos").is_empty());

        // Click Hide on vid_hide_a1 -> must NOT open Video Detail, must remove from visible & compare
        window.click("outlier-hide-vid_hide_a1", cx);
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

        // Toggle Hidden view -> banner & hidden card appear -> clicking restore button brings it back & exits hidden view
        window.click("btn-toggle-hidden-videos", cx);
        window.render_frame(cx);
        assert!(window.find("hidden-videos-banner").visible());
        assert!(window.find("outlier-card-vid_hide_a1").visible());
        assert!(window.find_all("outlier-card-vid_hide_a2").is_empty());

        window.click("outlier-hide-vid_hide_a1", cx);
        window.render_frame(cx);
        assert!(window.find_all("hidden-videos-banner").is_empty());
        assert!(window.find("outlier-card-vid_hide_a1").visible());
        assert!(window.find("outlier-card-vid_hide_a2").visible());
        assert!(!cx.global::<GlobalStore>().read(cx).show_hidden_videos);

        // Switch to Compact Table -> hide via table-hide-* -> toggle hidden -> restore via banner Restore All
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_radar_view_mode(RadarViewMode::CompactTable, cx);
        });
        window.render_frame(cx);
        assert!(window.find("table-hide-vid_hide_b1").visible());
        window.click("table-hide-vid_hide_b1", cx);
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

        // Restore Grid view for next steps
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_radar_view_mode(RadarViewMode::Grid, cx);
        });
    });
    assert!(step_grid_and_table.is_ok());

    // 2. Watchlist focused single channel: hide all videos -> empty-all-hidden CTA + stays hidden across rescan merge
    let step_watchlist = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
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

        // Hide the only video in focused channel -> shows dedicated empty-all-hidden CTA
        window.click("outlier-hide-vid_hide_b1", cx);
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
    });
    assert!(step_watchlist.is_ok());

    // 3. Creator Lab Packaging Wall: hide tile without opening Video Detail, toggle hidden wall, restore
    let step_creator_lab = cx.update_window(window.into(), |_, window, cx| {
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
        assert!(window.find("wall-hide-vid_hide_a1").visible());

        window.click("wall-hide-vid_hide_a1", cx);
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
    });
    assert!(step_creator_lab.is_ok());

    // 4. Focused Video Detail Studio: hiding open video steps cleanly to next sibling + Settings Restore All
    let step_detail_and_settings = cx.update_window(window.into(), |_, window, cx| {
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

        // Hide vid_hide_a2 to verify background SQLite persistence
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.hide_video("vid_hide_a2", Some("Rust Rewrite"), cx);
        });
    });
    assert!(step_detail_and_settings.is_ok());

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
