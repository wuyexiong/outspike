use crate::{GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, scroll_into_view};
use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use outspike::states::{AppStore, GlobalStore, NavTarget, PackScope};
use outspike::storage::db::open_db;
use outspike::theme::FILTER_CONTROL_HEIGHT;
use std::sync::Arc;

#[gpui_kit::test]
fn direct_url_inspect_bypasses_filters_reopens_inspector_and_channel_banner_watches(
    cx: &mut TestAppContext,
) {
    use outspike::states::DirectInspectBanner;
    use outspike_core::youtube_api::ChannelScoutResult;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, ws) = mount_isolated_workspace(cx);

    let big_video = make_fixture_outlier(
        "dQw4w9WgXcQ",
        "250K Creator Reference Breakdown",
        "UC_BIG_CREATOR",
        "direct_inspect",
        250_000,
        320_000,
        1.4,
    );
    let sibling_video = make_fixture_outlier(
        "sib_big_002",
        "250K Creator Normal Upload",
        "UC_BIG_CREATOR",
        "channel:UC_BIG_CREATOR",
        250_000,
        110_000,
        0.9,
    );

    let res = cx.update_window(window.into(), |_, window, cx| {
        // 1. Cold-start list mode has no right drawer; verify direct inspect opens full-width VideoDetail
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());

        // 2. Pasting a YouTube URL into quick_search must NOT pollute local filters.keyword on Change
        let qs = ws.read(cx).quick_search_state().clone();
        qs.update(cx, |s, cx| {
            s.set_value("https://youtu.be/dQw4w9WgXcQ", window, cx);
        });
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).filters.keyword, "");

        // 3. Apply direct video result (250K subs, 1.4x multiplier — exceeds default 50K / 3.5x caps)
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.apply_direct_video_result(Arc::clone(&big_video), cx);
        });
    });
    assert!(res.is_ok());

    // Flush GPUI's StoreEvent subscriber queue so WorkspaceView receives OpenInspectorRequested
    cx.run_until_parked();

    let res_after_direct = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            ws.read(cx).is_inspector_open(),
            "direct video inspect must reopen collapsed right inspector automatically"
        );
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "dQw4w9WgXcQ");
            assert!(matches!(
                store.active_direct_banner,
                Some(DirectInspectBanner::Video { .. })
            ));
        }

        // 4. Apply direct @handle channel scout result -> both high-sub uploads stay visible & watchable
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.apply_direct_channel_result(
                ChannelScoutResult {
                    channel_id: "UC_BIG_CREATOR".to_owned(),
                    channel_title: "Big Creator".to_owned(),
                    channel_handle: "@bigcreator".to_owned(),
                    channel_url: "https://www.youtube.com/@bigcreator".to_owned(),
                    subs: 250_000,
                    median_views: 110_000,
                    outliers: vec![Arc::clone(&big_video), Arc::clone(&sibling_video)],
                },
                cx,
            );
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers.len(), 2);
            assert!(matches!(
                store.active_direct_banner,
                Some(DirectInspectBanner::Channel { .. })
            ));
        }

        // 5. Bookmark the 250K-sub 1.4x direct video, leave direct view, and confirm Saved Bookmarks
        // keeps it visible without being hidden by default 50K-sub / 3.5x discovery thresholds!
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.toggle_bookmark(&big_video, cx);
            store.select_discover_nav(NavTarget::OutlierScout, cx);
        });
        window.render_frame(cx);
        assert!(
            cx.global::<GlobalStore>()
                .read(cx)
                .active_direct_banner
                .is_none()
        );

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::SavedBookmarks, cx);
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "dQw4w9WgXcQ");
            assert_eq!(store.visible_outliers[0].subs, 250_000);
        }
    });
    assert!(res_after_direct.is_ok());
}

#[gpui_kit::test]
fn creator_lab_watchlist_click_recent_lookups_my_channel_and_blitz_promote_work(
    cx: &mut TestAppContext,
) {
    use chrono::TimeZone as _;
    use outspike::views::PackagingWallSort;
    use outspike_core::creator_lab::{ChannelDnaInput, analyze_channel_dna};
    use outspike_core::models::{RecentLookup, WatchedChannel};
    use outspike_storage::db::list_niche_packs;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let now = chrono::Utc
        .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
        .single()
        .unwrap_or_else(chrono::Utc::now);

    let build_uploads = |cid: &str, handle: &str, prefix: &str, base_views: u64| {
        let specs = [
            (
                "fresh",
                "How This Fresh App Works",
                base_views * 4,
                3.0_f64,
                "2026-12-17",
                860_u32,
            ),
            (
                "v10",
                "How This Simple App Makes $80K/Mo (Math)",
                base_views * 5,
                12.0,
                "2026-12-08",
                1_000,
            ),
            (
                "v09",
                "How This Simple App Makes $50K/Mo?",
                base_views * 4,
                22.0,
                "2026-11-28",
                960,
            ),
            (
                "v08",
                "Stop Making These 4 SaaS Mistakes (2026)",
                base_views * 18,
                32.0,
                "2026-11-18",
                1_080,
            ),
            (
                "v07",
                "How This Simple App Beats Giants",
                base_views * 5,
                42.0,
                "2026-11-08",
                940,
            ),
            (
                "v06",
                "Case Study: Pricing Breakdown",
                base_views * 4,
                52.0,
                "2026-10-29",
                920,
            ),
            (
                "v05",
                "Stop Ignoring Retention (Real Numbers)",
                base_views * 14,
                62.0,
                "2026-10-19",
                1_100,
            ),
            (
                "v04",
                "Case Study: Onboarding Audit",
                base_views,
                72.0,
                "2026-10-09",
                540,
            ),
            (
                "v03",
                "Early Channel Roadmap",
                base_views,
                82.0,
                "2026-09-29",
                500,
            ),
            (
                "v02",
                "Studio Gear Walkthrough",
                base_views / 2 + 500,
                92.0,
                "2026-09-19",
                450,
            ),
            (
                "v01",
                "First Intro Video",
                base_views / 2 + 200,
                102.0,
                "2026-09-09",
                420,
            ),
        ];
        specs
            .into_iter()
            .map(|(suffix, title, views, age, pub_at, dur)| {
                let mut o = (*make_fixture_outlier(
                    &format!("{prefix}_{suffix}"),
                    title,
                    cid,
                    &format!("channel:{cid}"),
                    16_000,
                    views,
                    5.0,
                ))
                .clone();
                o.channel_handle = handle.to_owned();
                o.views = views;
                o.likes = views / 20;
                o.age_days = age;
                o.published_at = pub_at.to_owned();
                o.duration_sec = dur;
                o.duration_fmt = outspike_core::scoring::format_duration(dur);
                o.views_per_day = (views as f64 / age.max(1.0)).round() as u64;
                o
            })
            .collect::<Vec<_>>()
    };

    let peer_profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_EMERGING_PEER".to_owned(),
            channel_handle: "@emergingpeer".to_owned(),
            channel_title: "Emerging Peer".to_owned(),
            channel_url: "https://www.youtube.com/@emergingpeer".to_owned(),
            channel_published_at: Some("2026-06-01".to_owned()),
            subs: 16_000,
            video_count: 14,
            is_self_channel: false,
            raw_uploads: build_uploads("UC_EMERGING_PEER", "@emergingpeer", "peer", 10_000),
        },
        now,
    );

    let self_profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_MY_CHANNEL".to_owned(),
            channel_handle: "@mychannel".to_owned(),
            channel_title: "My Indie Channel".to_owned(),
            channel_url: "https://www.youtube.com/@mychannel".to_owned(),
            channel_published_at: Some("2025-10-01".to_owned()),
            subs: 4_200,
            video_count: 16,
            is_self_channel: true,
            raw_uploads: build_uploads("UC_MY_CHANNEL", "@mychannel", "self", 3_000),
        },
        now,
    );

    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_creator_profile(self_profile.clone(), false, cx);
            store.seed_test_creator_profile(peer_profile.clone(), false, cx);
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_EMERGING_PEER".to_owned(),
                    channel_title: "Emerging Peer".to_owned(),
                    channel_handle: "@emergingpeer".to_owned(),
                    subs: 16_000,
                    median_views: peer_profile.median_views,
                    group_name: String::new(),
                    added_at_unix: now.timestamp(),
                },
                cx,
            );
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_MY_CHANNEL".to_owned(),
                    channel_title: "My Indie Channel".to_owned(),
                    channel_handle: "@mychannel".to_owned(),
                    subs: 4_200,
                    median_views: self_profile.median_views,
                    group_name: String::new(),
                    added_at_unix: now.timestamp() + 1,
                },
                cx,
            );
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
        });
        window.render_frame(cx);

        // 1a. Clicking a left-roster Watchlist row (`watch-card-*`) focuses the right video stream on that creator
        let unfiltered_wl_count = cx.global::<GlobalStore>().read(cx).visible_outliers.len();
        assert!(unfiltered_wl_count > peer_profile.recent_uploads.len());
        assert!(window.find("watch-card-UC_EMERGING_PEER").visible());
        window.click("watch-card-UC_EMERGING_PEER", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.active_nav, NavTarget::ChannelWatchlist);
            assert_eq!(
                store.watchlist_focused_channel_id.as_deref(),
                Some("UC_EMERGING_PEER")
            );
            assert!(
                store
                    .visible_outliers
                    .iter()
                    .all(|v| v.channel_id == "UC_EMERGING_PEER")
            );
        }
        assert!(window.find("watchlist-focus-strip").visible());
        assert!(window.find("btn-wl-focus-lab").visible());
        assert!(window.find("btn-wl-focus-clear").visible());

        // Clicking Show All restores the full multi-creator Watchlist video feed
        window.click("btn-wl-focus-clear", cx);
        window.render_frame(cx);
        assert!(
            cx.global::<GlobalStore>()
                .read(cx)
                .watchlist_focused_channel_id
                .is_none()
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            unfiltered_wl_count
        );

        // 1b. Explicit row `Lab` button (`lab-watch-*`) opens Creator Lab directly (0 quota from cache)
        assert!(window.find("lab-watch-UC_EMERGING_PEER").visible());
        window.click("lab-watch-UC_EMERGING_PEER", cx);
        window.render_frame(cx);

        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_EMERGING_PEER".into())
        );
        assert!(window.find("center-creator-lab-pane").visible());
        assert_eq!(
            window.find("btn-creator-lab-back").bounds().size.height,
            FILTER_CONTROL_HEIGHT
        );
        assert_eq!(window.find("btn-creator-lab-back").label(), Some("Back"));
        assert!(window.find("creator-lab-self-comparison").visible());
        assert!(window.find("creator-lab-inflection-card").visible());
        assert!(window.find("creator-lab-contrast-card").visible());

        // 2. Scroll Creator Lab down to the 20-cover Packaging Wall, toggle sort, and click a cover tile
        scroll_into_view(window, "creator-lab-scroll", "wall-sort-newest", cx);
        assert!(window.find("creator-lab-packaging-wall").visible());
        window.click("wall-sort-newest", cx);
        window.render_frame(cx);
        assert_eq!(
            ws.read(cx).creator_lab_view().read(cx).wall_sort(),
            PackagingWallSort::Newest
        );
        window.click("wall-sort-views", cx);
        window.render_frame(cx);
        assert_eq!(
            ws.read(cx).creator_lab_view().read(cx).wall_sort(),
            PackagingWallSort::Views
        );

        scroll_into_view(window, "creator-lab-scroll", "wall-tile-peer_v08", cx);
        window.click("wall-tile-peer_v08", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::VideoDetail("peer_v08".into())
        );
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("peer_v08")
        );
        // Lossless return back to Creator Lab restores sidebar & Creator Lab pane
        window.click("btn-detail-back", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_EMERGING_PEER".into())
        );

        // 3. Switch to ZhCn inside Creator Lab to verify bilingual copy renders cleanly
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);

        // 4. Verify My Channel & Recent Lookups sidebar rows render, open My Channel, then unbind -> onboarding card
        let sidebar_items = window.find_all("sidebar-item");
        assert!(
            sidebar_items
                .iter()
                .any(|item| item.label() == Some("My Channel"))
        );
        assert!(
            sidebar_items
                .iter()
                .any(|item| item.label() == Some("Recent Lookups"))
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.open_my_channel_lab(cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_MY_CHANNEL".into())
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.unbind_my_channel(cx);
            store.open_my_channel_lab(cx);
        });
        window.render_frame(cx);
        assert!(window.find("creator-lab-my-channel-onboarding").visible());

        // 5. Recent Lookups view lists saved history, uses standardized FILTER_CONTROL_HEIGHT buttons,
        // requires secondary confirmation before clearing history, and reopens a cached video at 0 quota
        let recent_vid = RecentLookup::for_video(
            "peer_v08",
            "Stop Making These 4 SaaS Mistakes (2026)",
            "18.0x · @emergingpeer",
            now.timestamp(),
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_recent_lookups(vec![recent_vid], cx);
            store.select_discover_nav(NavTarget::RecentLookups, cx);
        });
        window.render_frame(cx);
        assert!(window.find("center-recent-lookups-pane").visible());
        for btn_id in [
            "recent-filter-all",
            "recent-filter-video",
            "recent-filter-channel",
            "recent-filter-keyword",
            "btn-clear-recent-lookups",
        ] {
            assert_eq!(
                window.find(btn_id).bounds().size.height,
                FILTER_CONTROL_HEIGHT,
                "Recent Lookups header control `{btn_id}` must match canonical FILTER_CONTROL_HEIGHT"
            );
        }

        // First click on Clear opens AlertDialog without wiping history; Cancel preserves records
        window.click("btn-clear-recent-lookups", cx);
        window.render_frame(cx);
        assert!(window.find("confirm-clear-recent-lookups").visible());
        assert!(window.find("cancel-clear-recent-lookups").visible());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).recent_lookups_count(),
            1,
            "recent lookups must NOT be cleared before secondary confirmation"
        );
        window.click("cancel-clear-recent-lookups", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).recent_lookups_count(),
            1
        );

        // Confirming clears history cleanly
        window.click("btn-clear-recent-lookups", cx);
        window.render_frame(cx);
        window.click("confirm-clear-recent-lookups", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).recent_lookups_count(),
            0
        );

        // Re-seed and verify click-to-reopen works at 0 quota
        let recent_vid_reopen = RecentLookup::for_video(
            "peer_v08",
            "Stop Making These 4 SaaS Mistakes (2026)",
            "18.0x · @emergingpeer",
            now.timestamp(),
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_recent_lookups(vec![recent_vid_reopen], cx);
        });
        window.render_frame(cx);
        window.click("recent-item-video:peer_v08", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::VideoDetail("peer_v08".into())
        );
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("peer_v08")
        );

        // 6. Clicking "Creator Lab" button in VideoDetail Hero stage jumps straight to the video's Creator Lab
        window.click("insp-open-creator-lab", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_EMERGING_PEER".into())
        );

        // 7. One-click promote keyword blitz via real "+ Save as Pack" banner button
        let blitz_hit = make_fixture_outlier(
            "blitz_rust_01",
            "Why Local Rust Desktop Apps Beat Electron",
            "UC_RUST_DEV",
            "custom:rust desktop",
            6_400,
            125_000,
            19.5,
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(std::slice::from_ref(&blitz_hit), cx);
            store.active_custom_query = Some("rust desktop".into());
            store.active_direct_banner = None;
            store.select_discover_nav(NavTarget::OutlierScout, cx);
            store.active_custom_query = Some("rust desktop".into());
        });
        window.render_frame(cx);
        assert!(window.find("btn-save-blitz-as-pack").visible());
        window.click("btn-save-blitz-as-pack", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.active_nav, NavTarget::OutlierScout);
            assert!(matches!(store.outlier_scope, PackScope::Pack(_)));
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "blitz_rust_01");
        }
    });
    assert!(step1.is_ok());

    // Confirm promoted custom pack persisted to SQLite
    cx.run_until_parked();
    let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
    let packs = list_niche_packs(&conn).unwrap_or_else(|e| panic!("list packs: {e}"));
    assert!(
        packs
            .iter()
            .any(|p| !p.is_builtin && p.name_en == "rust desktop")
    );
}
