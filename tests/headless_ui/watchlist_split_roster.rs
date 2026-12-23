use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace,
    mount_isolated_workspace_with_size,
};
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px, size};
use outspike::core::{
    i18n::Locale,
    models::{ChannelRecentUpload, VideoOutlier, WatchedChannel},
    niche_presets::{PACK_INDIE_SAAS, PACK_TECH_AI},
    watchlist::curated_seed_group_names,
};
use outspike::dialogs::open_watchlist_group_dialog;
use outspike::states::{GlobalStore, NavTarget};
use outspike::storage::{
    db::{list_watched_channels, open_db, upsert_watched_channels_batch},
    settings::load_settings_from,
};
use outspike::theme::{FILTER_CONTROL_HEIGHT, TOPBAR_CONTROL_HEIGHT};
use outspike::views::radar_grid::{WatchlistHealthFilter, WatchlistRosterSort};
use std::sync::Arc;

fn build_aged_outlier(
    video_id: &str,
    title: &str,
    channel_id: &str,
    channel_handle: &str,
    age_days: f64,
    views: u64,
    likes: u64,
) -> Arc<VideoOutlier> {
    let mut item = (*make_fixture_outlier(
        video_id,
        title,
        channel_id,
        PACK_TECH_AI,
        45_000,
        views,
        6.5,
    ))
    .clone();
    item.channel_handle = channel_handle.to_owned();
    let published = chrono::Utc::now() - chrono::Duration::hours((age_days * 24.0).round() as i64);
    item.published_at = published.to_rfc3339();
    item.age_days = age_days;
    item.age_hours = age_days * 24.0;
    item.likes = likes;
    item.duration_sec = 960;
    item.duration_fmt = "16:00".to_owned();
    item.views_per_hour = (views as f64 / item.age_hours.max(1.0)).round() as u64;
    item.views_per_day = (views as f64 / age_days.max(1.0)).round() as u64;
    Arc::new(item)
}

#[gpui_kit::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end 88-channel split-roster integration suite verifies 30px/28px sizing, independent 120Hz virtual scroll, 5 sorts, health filters, >90d/>180d/+LowSNR batch prune, SQLite persistence, and 80+ modal scroll."
)]
fn watchlist_split_roster_88_channels_independent_scroll_search_sort_and_batch_prune_work(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);
    let now_unix = chrono::Utc::now().timestamp();

    // Seed 80 built-in curated seed channels + 11 deterministic UC... audit channels = 91 tracked channels
    let mut audit_channels = Vec::new();
    let mut seeded_videos = Vec::new();

    // 12 active videos across 2 active benchmark creators so the right-hand video grid scrolls vertically
    for idx in 0..12_u32 {
        let cid = if idx % 2 == 0 {
            "UC_ROSTER_ACTIVE_01"
        } else {
            "UC_ROSTER_ACTIVE_02"
        };
        let handle = if idx % 2 == 0 {
            "@rosteractive01"
        } else {
            "@rosteractive02"
        };
        seeded_videos.push(build_aged_outlier(
            &format!("vid_roster_act_{idx:02}"),
            &format!("High-Velocity Agent Architecture Case #{idx}"),
            cid,
            handle,
            if idx < 4 { 0.4 } else { 3.0 + f64::from(idx) },
            120_000 + u64::from(idx) * 10_000,
            5_400,
        ));
    }
    audit_channels.push(WatchedChannel {
        channel_id: "UC_ROSTER_ACTIVE_01".to_owned(),
        channel_title: "Alpha Agent Lab".to_owned(),
        channel_handle: "@rosteractive01".to_owned(),
        subs: 92_000,
        median_views: 48_000,
        group_name: "AI & Agents".to_owned(),
        added_at_unix: now_unix + 10,
    });
    audit_channels.push(WatchedChannel {
        channel_id: "UC_ROSTER_ACTIVE_02".to_owned(),
        channel_title: "Beta Systems Studio".to_owned(),
        channel_handle: "@rosteractive02".to_owned(),
        subs: 145_000,
        median_views: 74_000,
        group_name: "CS & Systems".to_owned(),
        added_at_unix: now_unix + 11,
    });

    // 4 moderate dormant channels (95d..155d) + 3 severe dormant channels (210d..330d) = 7 dormant (>90d)
    for (idx, days) in [96.0, 118.0, 134.0, 155.0, 212.0, 268.0, 325.0]
        .into_iter()
        .enumerate()
    {
        let cid = format!("UC_ROSTER_DORMANT_{idx:02}");
        let handle = format!("@rosterdormant{idx:02}");
        let grp = if idx >= 5 {
            "DormantArchive"
        } else if idx % 2 == 0 {
            "AI & Agents"
        } else {
            ""
        };
        audit_channels.push(WatchedChannel {
            channel_id: cid.clone(),
            channel_title: format!("Dormant Creator {idx:02}"),
            channel_handle: handle.clone(),
            subs: 24_000 + (idx as u64) * 3_000,
            median_views: 9_000 + (idx as u64) * 1_000,
            group_name: grp.to_owned(),
            added_at_unix: now_unix - 100 - i64::try_from(idx).unwrap_or(0),
        });
        seeded_videos.push(build_aged_outlier(
            &format!("vid_roster_dorm_{idx:02}"),
            &format!("Archived Deep Dive #{idx}"),
            &cid,
            &handle,
            days,
            64_000,
            2_800,
        ));
    }

    // 2 Low-SNR channels (1 ShortsHeavy >=60%, 1 LowOrganicEngagement <0.15% paid-ad spike)
    audit_channels.push(WatchedChannel {
        channel_id: "UC_ROSTER_SHORTS_SNR".to_owned(),
        channel_title: "ClipSpam Daily".to_owned(),
        channel_handle: "@clipspamdaily".to_owned(),
        subs: 68_000,
        median_views: 11_000,
        group_name: "Indie App & SaaS".to_owned(),
        added_at_unix: now_unix + 20,
    });
    let mut shorts_vid = (*build_aged_outlier(
        "vid_roster_shorts_host",
        "Quick SaaS Tip Compilation",
        "UC_ROSTER_SHORTS_SNR",
        "@clipspamdaily",
        2.0,
        50_000,
        2_100,
    ))
    .clone();
    shorts_vid.recent_uploads = (0..4)
        .map(|i| ChannelRecentUpload {
            video_id: format!("vid_roster_sh_{i}"),
            title: format!("60s Clip {i} #shorts"),
            views: 14_000,
            duration_sec: 45,
            published_at: chrono::Utc::now().to_rfc3339(),
        })
        .collect();
    seeded_videos.push(Arc::new(shorts_vid));

    audit_channels.push(WatchedChannel {
        channel_id: "UC_ROSTER_LOWORG_SNR".to_owned(),
        channel_title: "AdBoost Funnel".to_owned(),
        channel_handle: "@adboostfunnel".to_owned(),
        subs: 51_000,
        median_views: 31_000,
        group_name: PACK_INDIE_SAAS.to_owned(),
        added_at_unix: now_unix + 21,
    });
    seeded_videos.push(build_aged_outlier(
        "vid_roster_loworg",
        "Paid Funnel Webinar",
        "UC_ROSTER_LOWORG_SNR",
        "@adboostfunnel",
        4.0,
        95_000,
        35, // < 0.15% like/view ratio
    ));

    let res = cx.update_window(window.into(), |_, window, cx| {
        let all_seed_groups: Vec<String> = curated_seed_group_names()
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers(&seeded_videos, cx);
            let imported = store
                .import_curated_watchlist_seed_groups(&all_seed_groups, cx)
                .unwrap_or_else(|e| panic!("import 80 curated seeds: {e}"));
            assert_eq!(imported, 80);
            for ch in &audit_channels {
                store.toggle_watch_channel_entry(ch.clone(), cx);
            }
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        let total_initial = cx.global::<GlobalStore>().read(cx).watched_channels.len();
        assert_eq!(total_initial, 91);

        // 1. Exact 30px Rail 1 & 28px Rail 2 control sizing contract
        for top_id in [
            "wl-group-all",
            "wl-group-item-0",
            "wl-group-ungrouped",
            "btn-watchlist-manage-groups",
            "btn-watchlist-import-export",
            "btn-watchlist-rss-fast",
            "btn-refresh-watchlist",
            "wl-roster-search-box",
        ] {
            assert_eq!(
                window.find(top_id).bounds().size.height,
                TOPBAR_CONTROL_HEIGHT,
                "Rail 1 / roster top control `{top_id}` must match TOPBAR_CONTROL_HEIGHT (30px)"
            );
        }
        for filter_id in [
            "btn-toggle-watchlist-roster",
            "watchlist-window-track",
            "watchlist-duration-track",
            "watchlist-sort-track",
            "radar-view-switcher",
            "btn-export-outliers",
            "wl-health-filter-track",
        ] {
            assert_eq!(
                window.find(filter_id).bounds().size.height,
                FILTER_CONTROL_HEIGHT,
                "Rail 2 / health track `{filter_id}` must match FILTER_CONTROL_HEIGHT (28px)"
            );
        }

        // 2. 120Hz Virtualization & Independent Left Roster vs Right Video Feed Scrolling
        assert!(window.find("watchlist-split-workspace").visible());
        assert!(window.find("watchlist-roster-pane").visible());
        assert!(window.find("watch-card-UC_ROSTER_ACTIVE_01").visible());
        assert!(
            window.try_find("watch-card-@veritasium").is_none()
                || window.try_find("watch-card-@fern-tv").is_none(),
            "v_virtual_list must virtualize off-screen rows instead of mounting all 91 channels at once"
        );

        let grid_entity = ws.read(cx).radar_grid_view().clone();
        assert_eq!(
            grid_entity.read(cx).watchlist_roster_scroll_handle().offset().y,
            px(0.0)
        );
        assert_eq!(grid_entity.read(cx).scroll_handle().offset().y, px(0.0));

        // Scroll left roster downward: right video feed offset MUST stay at 0.0
        window.scroll(
            "watchlist-roster-scroll-box",
            ScrollDelta::Pixels(point(px(0.0), px(-780.0))),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);
        let left_y_after = grid_entity
            .read(cx)
            .watchlist_roster_scroll_handle()
            .offset()
            .y;
        assert!(
            left_y_after < px(-240.0),
            "expected left channel roster to scroll independently (got {left_y_after:?})"
        );
        assert_eq!(
            grid_entity.read(cx).scroll_handle().offset().y,
            px(0.0),
            "scrolling left roster must not move right video feed"
        );

        // Scroll right video feed downward: left roster offset MUST remain unchanged
        window.scroll(
            "outlier-card-vid_roster_act_00",
            ScrollDelta::Pixels(point(px(0.0), px(-360.0))),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);
        let right_y_after = grid_entity.read(cx).scroll_handle().offset().y;
        assert!(
            right_y_after < px(-120.0),
            "expected right video feed to scroll independently (got {right_y_after:?})"
        );
        assert_eq!(
            grid_entity
                .read(cx)
                .watchlist_roster_scroll_handle()
                .offset()
                .y,
            left_y_after,
            "scrolling right video feed must not disturb left roster scroll position"
        );

        // 3. Roster Search, 5 Sort Strategies & 4 Health Filter Tabs
        let search_state = grid_entity.read(cx).watchlist_roster_search_state().clone();
        search_state.update(cx, |inp, cx| {
            inp.set_value("@rosteractive02".to_owned(), window, cx);
        });
        window.render_frame(cx);
        assert!(window.find("watch-card-UC_ROSTER_ACTIVE_02").visible());
        assert!(window.try_find("watch-card-UC_ROSTER_ACTIVE_01").is_none());

        search_state.update(cx, |inp, cx| {
            inp.set_value(String::new(), window, cx);
        });
        window.render_frame(cx);

        let sort_sel = grid_entity
            .read(cx)
            .watchlist_roster_sort_select_state()
            .clone();
        let set_roster_sort =
            |target: WatchlistRosterSort, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                grid_entity.update(cx, |grid, cx| {
                    grid.watchlist_roster_scroll_handle()
                        .set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                });
                sort_sel.update(cx, |sel, cx| {
                    sel.set_selected_value(&target, window, cx);
                });
                window.render_frame(cx);
                assert_eq!(grid_entity.read(cx).watchlist_roster_sort(cx), target);
            };

        set_roster_sort(WatchlistRosterSort::LongestDormant, window, cx);
        assert!(
            window.find("watch-card-UC_ROSTER_DORMANT_06").bounds().top()
                < window.find("watch-card-UC_ROSTER_DORMANT_05").bounds().top(),
            "LongestDormant must rank 325d dormant creator above 268d dormant creator"
        );

        set_roster_sort(WatchlistRosterSort::MedianViewsDesc, window, cx);
        assert!(
            window.find("watch-card-UC_ROSTER_LOWORG_SNR").bounds().top()
                < window.find("watch-card-UC_ROSTER_SHORTS_SNR").bounds().top(),
            "MedianViewsDesc must rank 31K-median creator above 11K-median creator"
        );

        set_roster_sort(WatchlistRosterSort::SubscribersDesc, window, cx);
        assert!(
            window.find("watch-card-UC_ROSTER_SHORTS_SNR").bounds().top()
                < window.find("watch-card-UC_ROSTER_LOWORG_SNR").bounds().top(),
            "SubscribersDesc must flip 68K-sub creator above 51K-sub creator"
        );

        set_roster_sort(WatchlistRosterSort::TitleAsc, window, cx);
        assert!(
            window.find("watch-card-@3blue1brown").bounds().top()
                < window.find("watch-card-UC_ROSTER_LOWORG_SNR").bounds().top(),
            "TitleAsc must order 3Blue1Brown above AdBoost Funnel"
        );

        set_roster_sort(WatchlistRosterSort::RecentActive, window, cx);
        assert!(
            window.find("watch-card-UC_ROSTER_ACTIVE_01").bounds().top()
                < window
                    .find("watch-card-UC_ROSTER_LOWORG_SNR")
                    .bounds()
                    .top(),
            "RecentActive must order 0d active creator above 4d creator"
        );

        window.click("wl-health-tab-active", cx);
        window.render_frame(cx);
        assert_eq!(
            grid_entity.read(cx).watchlist_health_filter(),
            WatchlistHealthFilter::Active
        );
        assert!(window.find("watch-card-UC_ROSTER_ACTIVE_01").visible());
        assert!(window.try_find("watch-card-UC_ROSTER_DORMANT_00").is_none());

        window.click("wl-health-tab-dormant", cx);
        window.render_frame(cx);
        assert_eq!(
            grid_entity.read(cx).watchlist_health_filter(),
            WatchlistHealthFilter::Dormant
        );
        assert!(window.find("watch-card-UC_ROSTER_DORMANT_00").visible());
        assert!(window.try_find("watch-card-UC_ROSTER_ACTIVE_01").is_none());

        window.click("wl-health-tab-snr", cx);
        window.render_frame(cx);
        assert_eq!(
            grid_entity.read(cx).watchlist_health_filter(),
            WatchlistHealthFilter::LowSnr
        );
        assert!(window.find("watch-card-UC_ROSTER_SHORTS_SNR").visible());
        assert!(window.find("watch-card-UC_ROSTER_LOWORG_SNR").visible());

        window.click("wl-health-tab-all", cx);
        window.render_frame(cx);

        // 4. Single-Creator Focus & Focus Strip Lab Shortcut
        let all_visible_before_focus = cx.global::<GlobalStore>().read(cx).visible_outliers.len();
        assert_eq!(all_visible_before_focus, 21);
        window.click("watch-card-UC_ROSTER_ACTIVE_01", cx);
        window.render_frame(cx);
        assert!(window.find("watchlist-focus-strip").visible());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            6
        );
        // Focus strip `Creator Lab` shortcut jumps straight to Creator Lab and `Back` returns cleanly
        window.click("btn-wl-focus-lab", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_ROSTER_ACTIVE_01".into())
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
        });
        window.render_frame(cx);
        assert!(window.find("watchlist-focus-strip").visible());

        // Clicking the same row again toggles focus OFF
        window.click("watch-card-UC_ROSTER_ACTIVE_01", cx);
        window.render_frame(cx);
        assert!(window.try_find("watchlist-focus-strip").is_none());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            all_visible_before_focus
        );

        // 5. Dormant Callout & Batch Prune (>90d / >180d / +Low SNR) -> Atomic SAVEPOINT Delete
        // Note: 80 unsynced @handle seed channels have 0 cached uploads and MUST NOT be false-flagged as dormant!
        assert!(window.find("wl-prune-callout").visible());
        window.click("btn-wl-enter-prune", cx);
        window.render_frame(cx);
        assert!(grid_entity.read(cx).is_watchlist_prune_mode());
        assert_eq!(
            grid_entity.read(cx).watchlist_roster_sort(cx),
            WatchlistRosterSort::LongestDormant
        );
        assert_eq!(
            grid_entity.read(cx).watchlist_prune_selected_count(),
            7,
            "only the 7 verified >90d dormant channels must be pre-selected (zero false positives on 80 unsynced seeds)"
        );

        // Narrow to >180d severe dormant only (3 channels: 212d, 268d, 325d)
        window.click("btn-wl-prune-sel-180d", cx);
        window.render_frame(cx);
        assert_eq!(grid_entity.read(cx).watchlist_prune_selected_count(), 3);

        // Switch to >90d (7) and append +Low SNR (2) -> 9 channels total, then uncheck 2 DormantArchive channels so we test group-emptying next
        window.click("btn-wl-prune-sel-90d", cx);
        window.click("btn-wl-prune-add-snr", cx);
        window.render_frame(cx);
        assert_eq!(grid_entity.read(cx).watchlist_prune_selected_count(), 9);

        // Uncheck UC_ROSTER_DORMANT_05 & UC_ROSTER_DORMANT_06 (`DormantArchive` group) by clicking their rows in prune mode
        window.click("watch-card-UC_ROSTER_DORMANT_06", cx);
        window.click("watch-card-UC_ROSTER_DORMANT_05", cx);
        window.render_frame(cx);
        assert_eq!(grid_entity.read(cx).watchlist_prune_selected_count(), 7);

        window.click("btn-wl-confirm-prune", cx);
        window.render_frame(cx);
        assert!(!grid_entity.read(cx).is_watchlist_prune_mode());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).watched_channels.len(),
            84
        );

        // 6. Emptying the active group via batch prune automatically falls back to All Channels (`None`)
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_watchlist_group_filter(Some("DormantArchive".to_owned()), cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .watchlist_group_filter
                .as_deref(),
            Some("DormantArchive")
        );
        window.click("btn-wl-enter-prune", cx);
        window.render_frame(cx);
        assert_eq!(grid_entity.read(cx).watchlist_prune_selected_count(), 2);
        window.click("btn-wl-confirm-prune", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.watched_channels.len(), 82);
            assert!(
                store.watchlist_group_filter.is_none(),
                "emptying the active Watchlist group must automatically fall back to All Channels"
            );
        }

        // 7. Group Editor Modal with 80+ channels stays bounded inside 168px scroll box with 28px pills
        let _grp_dialog = open_watchlist_group_dialog(None, window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        let scroll_bounds = window.find("wl-grp-channel-scroll").bounds();
        assert!(
            scroll_bounds.size.height <= px(170.0),
            "80+ channel picker in Group Editor dialog must stay height-capped (got {:?})",
            scroll_bounds.size.height
        );
        assert_eq!(
            window.find("wl-grp-ch-0").bounds().size.height,
            FILTER_CONTROL_HEIGHT
        );
        window.click("wl-grp-cancel", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 8. Five-locale hot-switch verification on the split roster workbench
        for loc in [
            Locale::ZhCn,
            Locale::ZhTw,
            Locale::Ja,
            Locale::Ko,
            Locale::En,
        ] {
            GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(loc, cx));
            window.render_frame(cx);
            assert!(window.find("watchlist-header-banner").visible());
            assert!(window.find("watchlist-roster-pane").visible());
        }
    });
    assert!(res.is_ok());

    // 9. Verify SQLite on-disk consistency after background SAVEPOINT batch deletes settle
    cx.run_until_parked();
    let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open sqlite: {e}"));
    let persisted = list_watched_channels(&conn).unwrap_or_else(|e| panic!("list watched: {e}"));
    assert_eq!(persisted.len(), 82);
    for deleted_id in [
        "UC_ROSTER_DORMANT_00",
        "UC_ROSTER_DORMANT_01",
        "UC_ROSTER_DORMANT_02",
        "UC_ROSTER_DORMANT_03",
        "UC_ROSTER_DORMANT_04",
        "UC_ROSTER_DORMANT_05",
        "UC_ROSTER_DORMANT_06",
        "UC_ROSTER_SHORTS_SNR",
        "UC_ROSTER_LOWORG_SNR",
    ] {
        assert!(
            persisted.iter().all(|c| c.channel_id != deleted_id),
            "deleted channel `{deleted_id}` must not remain in SQLite"
        );
    }
    // Sanity-check direct batch persistence round-trip on the same DB connection
    assert_eq!(
        upsert_watched_channels_batch(&conn, &[]).unwrap_or_else(|e| panic!("empty upsert: {e}")),
        0
    );
}

#[gpui_kit::test]
fn watchlist_narrow_1120x640_collapse_persistence_and_right_viewport_width_sensor_work(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) =
        mount_isolated_workspace_with_size(cx, size(px(1120.0), px(640.0)));
    let now_unix = chrono::Utc::now().timestamp();

    let videos: Vec<Arc<VideoOutlier>> = (0..6_u32)
        .map(|i| {
            build_aged_outlier(
                &format!("vid_narrow_wl_{i}"),
                &format!("Narrow Split Viewport Video #{i}"),
                "UC_NARROW_WL_01",
                "@narrowwl01",
                2.0,
                90_000,
                4_200,
            )
        })
        .collect();

    let res = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers(&videos, cx);
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_NARROW_WL_01".to_owned(),
                    channel_title: "Narrow Viewport Lab".to_owned(),
                    channel_handle: "@narrowwl01".to_owned(),
                    subs: 38_000,
                    median_views: 15_000,
                    group_name: "CS & Systems".to_owned(),
                    added_at_unix: now_unix,
                },
                cx,
            );
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        let grid_entity = ws.read(cx).radar_grid_view().clone();

        // At 1120px min window width (center = 884px): left roster adapts to 248px, leaving 636px for right video feed -> 2 grid columns & narrow compact table
        assert_eq!(
            window.find("watchlist-roster-pane").bounds().size.width,
            px(248.0)
        );
        assert_eq!(grid_entity.read(cx).active_column_count(), 2);

        window.click("btn-view-table", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(grid_entity.read(cx).active_table_layout().compact_narrow);

        // Collapse left roster -> right width_sensor expands video viewport to full 884px -> non-narrow table & 3 grid columns!
        window.click("btn-toggle-watchlist-roster", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("watchlist-roster-pane").is_none());
        assert!(!grid_entity.read(cx).active_table_layout().compact_narrow);

        window.click("btn-view-grid", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(grid_entity.read(cx).active_column_count(), 3);
    });
    assert!(res.is_ok());

    // Confirm `watchlist_roster_collapsed = true` persisted to settings.json on disk
    cx.run_until_parked();
    let saved_settings = load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load settings.json: {e}"));
    assert!(saved_settings.window.watchlist_roster_collapsed);
}
