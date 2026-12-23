use crate::{GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace};
use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use outspike::core::niche_presets::{PACK_INDIE_SAAS, PACK_TECH_AI};
use outspike::states::{AppStore, GlobalStore, NavTarget};
use std::sync::Arc;

#[gpui_kit::test]
fn watchlist_groups_windows_sorts_duration_and_bc07_dialogs_work(
    cx: &mut gpui_kit::TestAppContext,
) {
    use outspike::dialogs::{open_watchlist_group_dialog, open_watchlist_import_dialog};
    use outspike_core::models::{WatchedChannel, WatchlistDurationMode};

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    let now_unix = chrono::Utc::now().timestamp();

    // Seed 3 tracked channels across 2 named groups + 1 Ungrouped, and 5 videos covering:
    // - 6h longform (highest VPH), 8h 90s clip (IncludeShortClips), 10h 35s #shorts (All),
    // - 3d longform (highest multiplier), 20d longform (highest total views)
    let mut v_today_lf = (*make_fixture_outlier(
        "wl_v_today_lf",
        "Today AI Agent Launch Breakdown",
        "UC_WL_AI_000000000000001",
        PACK_TECH_AI,
        30_000,
        60_000,
        6.0,
    ))
    .clone();
    v_today_lf.age_hours = 6.0;
    v_today_lf.age_days = 0.25;
    v_today_lf.duration_sec = 720;
    v_today_lf.duration_fmt = "12:00".to_owned();
    v_today_lf.views_per_hour = 10_000;
    v_today_lf.views_per_day = 240_000;

    let mut v_today_clip = (*make_fixture_outlier(
        "wl_v_today_clip",
        "90-Second Local Model Demo",
        "UC_WL_AI_000000000000001",
        PACK_TECH_AI,
        30_000,
        24_000,
        2.4,
    ))
    .clone();
    v_today_clip.age_hours = 8.0;
    v_today_clip.age_days = 0.33;
    v_today_clip.duration_sec = 90;
    v_today_clip.duration_fmt = "01:30".to_owned();
    v_today_clip.views_per_hour = 3_000;
    v_today_clip.views_per_day = 72_000;

    let mut v_today_short = (*make_fixture_outlier(
        "wl_v_today_short",
        "Fast Coding Tip #shorts",
        "UC_WL_AI_000000000000001",
        PACK_TECH_AI,
        30_000,
        15_000,
        1.5,
    ))
    .clone();
    v_today_short.age_hours = 10.0;
    v_today_short.age_days = 0.42;
    v_today_short.duration_sec = 35;
    v_today_short.duration_fmt = "00:35".to_owned();
    v_today_short.views_per_hour = 1_500;
    v_today_short.views_per_day = 36_000;

    let mut v_3d_indie = (*make_fixture_outlier(
        "wl_v_3d_indie",
        "Solo App Hit $40K MRR in 5 Days",
        "UC_WL_INDIE_000000000002",
        PACK_INDIE_SAAS,
        18_000,
        144_000,
        28.8,
    ))
    .clone();
    v_3d_indie.age_hours = 72.0;
    v_3d_indie.age_days = 3.0;
    v_3d_indie.duration_sec = 840;
    v_3d_indie.duration_fmt = "14:00".to_owned();
    v_3d_indie.views_per_hour = 2_000;
    v_3d_indie.views_per_day = 48_000;

    let mut v_20d_ungrp = (*make_fixture_outlier(
        "wl_v_20d_ungrp",
        "Deep Business Teardown Documentary",
        "UC_WL_UNGRP_000000000003",
        PACK_TECH_AI,
        80_000,
        500_000,
        12.5,
    ))
    .clone();
    v_20d_ungrp.age_hours = 480.0;
    v_20d_ungrp.age_days = 20.0;
    v_20d_ungrp.duration_sec = 1_200;
    v_20d_ungrp.duration_fmt = "20:00".to_owned();
    v_20d_ungrp.views_per_hour = 1_042;
    v_20d_ungrp.views_per_day = 25_000;

    let res = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers(
                &[
                    Arc::new(v_today_lf),
                    Arc::new(v_today_clip),
                    Arc::new(v_today_short),
                    Arc::new(v_3d_indie),
                    Arc::new(v_20d_ungrp),
                ],
                cx,
            );
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_WL_AI_000000000000001".to_owned(),
                    channel_title: "AI Scout".to_owned(),
                    channel_handle: "@aiscout".to_owned(),
                    subs: 30_000,
                    median_views: 10_000,
                    group_name: "AI & Dev".to_owned(),
                    added_at_unix: now_unix,
                },
                cx,
            );
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_WL_INDIE_000000000002".to_owned(),
                    channel_title: "Indie Revenue".to_owned(),
                    channel_handle: "@indierev".to_owned(),
                    subs: 18_000,
                    median_views: 5_000,
                    group_name: "Indie Apps".to_owned(),
                    added_at_unix: now_unix + 1,
                },
                cx,
            );
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_WL_UNGRP_000000000003".to_owned(),
                    channel_title: "Biz Case".to_owned(),
                    channel_handle: "@bizcase".to_owned(),
                    subs: 80_000,
                    median_views: 40_000,
                    group_name: String::new(),
                    added_at_unix: now_unix + 2,
                },
                cx,
            );
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
        });
        window.render_frame(cx);

        // 1. Verify header controls: dual refresh buttons, group pills, 5 windows, 4 sorts, 3 duration modes
        assert!(window.find("watchlist-header-banner").visible());
        assert!(window.find("btn-watchlist-rss-fast").visible());
        assert!(window.find("btn-refresh-watchlist").visible());
        assert!(window.find("btn-watchlist-manage-groups").visible());
        assert!(window.find("btn-watchlist-import-export").visible());
        assert!(window.find("wl-group-all").visible());
        assert!(window.find("wl-group-item-0").visible());
        assert!(window.find("wl-group-item-1").visible());
        assert!(window.find("wl-group-ungrouped").visible());
        assert!(window.find("wl-win-1d").visible());
        assert!(window.find("wl-win-5d").visible());
        assert!(window.find("wl-win-7d").visible());
        assert!(window.find("wl-win-30d").visible());
        assert!(window.find("wl-win-all").visible());
        assert!(window.find("wl-sort-vph").visible());
        assert!(window.find("wl-sort-velocity").visible());
        assert!(window.find("wl-sort-mult").visible());
        assert!(window.find("wl-sort-views").visible());
        assert!(window.find("wl-dur-longform").visible());
        assert!(window.find("wl-dur-clips").visible());
        assert!(window.find("wl-dur-all").visible());

        // Default LongformOnly excludes 90s clip & 35s Short -> 3 longform videos visible
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            3
        );

        // 2. Duration mode toggle: Clips >=1m brings in 90s demo; All brings in 35s #shorts
        window.click("wl-dur-clips", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(
                store.watchlist_duration_mode,
                WatchlistDurationMode::IncludeShortClips
            );
            assert_eq!(store.visible_outliers.len(), 4);
        }
        window.click("wl-dur-all", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            5
        );
        window.click("wl-dur-longform", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            3
        );

        // 3. Time window pills: Today (24h) -> 1, 5d -> 2, 30d -> 3
        window.click("wl-win-1d", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "wl_v_today_lf"
        );
        window.click("wl-win-5d", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );
        window.click("wl-win-all", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            3
        );

        // 4. Sort pills: VPH -> wl_v_today_lf, Multiplier -> wl_v_3d_indie, TotalViews -> wl_v_20d_ungrp
        window.click("wl-sort-vph", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "wl_v_today_lf"
        );
        window.click("wl-sort-mult", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "wl_v_3d_indie"
        );
        window.click("wl-sort-views", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "wl_v_20d_ungrp"
        );

        // 5. Group filter pills scope both tracked cards and visible videos
        window.click("wl-group-item-0", cx); // "AI & Dev"
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .watchlist_group_filter
                .as_deref(),
            Some("AI & Dev")
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );
        assert!(window.find("watch-card-UC_WL_AI_000000000000001").visible());
        assert_eq!(
            window.find_all("watch-card-UC_WL_INDIE_000000000002").len(),
            0
        );

        window.click("wl-group-ungrouped", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "wl_v_20d_ungrp"
        );
        window.click("wl-group-all", cx);
        window.render_frame(cx);

        // 6. BC-07 Group Editor dialog: InputState persists across redraws and saves group assignment + rename
        let grp_form = open_watchlist_group_dialog(Some("UC_WL_UNGRP_000000000003"), window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        let grp_input_entity = grp_form.read(cx).group_input_state().clone();
        let grp_input_ptr = grp_input_entity.entity_id();
        grp_input_entity.update(cx, |inp, cx| {
            inp.set_value("Business Deep Dives".to_owned(), window, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            grp_form.read(cx).group_input_state().entity_id(),
            grp_input_ptr,
            "BC-07: InputState must not be recreated across dialog redraws"
        );
        window.click("wl-grp-save", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .watched_channels
                .iter()
                .find(|c| c.channel_id == "UC_WL_UNGRP_000000000003")
                .map(|c| c.group_name.as_str()),
            Some("Business Deep Dives")
        );

        // 6b. Batch rename an existing group inside the BC-07 Group Editor dialog
        let rename_form = open_watchlist_group_dialog(None, window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        let rename_input_entity = rename_form.read(cx).rename_input_state().clone();
        rename_input_entity.update(cx, |inp, cx| {
            inp.set_value("AI Engineering".to_owned(), window, cx);
        });
        window.render_frame(cx);
        window.click("wl-grp-rename-apply", cx);
        window.render_frame(cx);
        window.click("wl-grp-cancel", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .watched_channels
                .iter()
                .find(|c| c.channel_id == "UC_WL_AI_000000000000001")
                .map(|c| c.group_name.as_str()),
            Some("AI Engineering")
        );

        // 7. BC-07 Batch Import/Export dialog: TextareaState persists across redraws and imports UC... offline at 0 quota
        let imp_form = open_watchlist_import_dialog("AI & Dev".to_owned(), window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        let payload_entity = imp_form.read(cx).payload_input_state().clone();
        let payload_ptr = payload_entity.entity_id();
        payload_entity.update(cx, |inp, cx| {
            inp.set_value(
                "[Systems Rust]\nhttps://www.youtube.com/channel/UC9999999999999999999999\n"
                    .to_owned(),
                window,
                cx,
            );
        });
        imp_form.update(
            cx,
            outspike::dialogs::WatchlistImportFormView::refresh_live_preview,
        );
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            imp_form.read(cx).payload_input_state().entity_id(),
            payload_ptr,
            "BC-07: TextareaState must not be recreated across dialog redraws"
        );
        assert_eq!(imp_form.read(cx).parsed_count(), 1);
        window.click("wl-imp-submit", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        {
            let store = cx.global::<GlobalStore>().read(cx);
            let imported = store
                .watched_channels
                .iter()
                .find(|c| c.channel_id == "UC9999999999999999999999");
            assert!(imported.is_some());
            assert_eq!(
                imported.map(|c| c.group_name.as_str()),
                Some("Systems Rust")
            );
        }

        // 8. Bilingual rendering check (En <-> ZhCn) on upgraded Watchlist banner
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        assert!(window.find("btn-watchlist-rss-fast").visible());
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
    });
    assert!(res.is_ok());
}

#[gpui_kit::test]
fn step52_curated_watchlist_seeds_batch_group_assign_and_channel_health_badges_work(
    cx: &mut TestAppContext,
) {
    use outspike::dialogs::{open_watchlist_batch_assign_dialog, open_watchlist_import_dialog};
    use outspike_core::models::{ChannelRecentUpload, WatchedChannel};

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    let now_unix = chrono::Utc::now().timestamp();

    // Seed videos covering:
    // - 2 outlier videos from the SAME creator (`UC_S52_DUP_CREATOR_00010`) + 1 from a 2nd creator (`UC_S52_PEER_CREATOR_0020`)
    // - Health badge fixtures for 4 Watchlist channels: Dormant (>90d), ShortsHeavy (>=60%), LowOrganic (<0.15%), and Clean
    let mut v_dup_1 = (*make_fixture_outlier(
        "vid_s52_dup_1",
        "Solo SaaS Hit $35K MRR With One Workflow",
        "UC_S52_DUP_CREATOR_00010",
        PACK_INDIE_SAAS,
        14_000,
        210_000,
        42.0,
    ))
    .clone();
    v_dup_1.channel_title = "Solo SaaS Lab".to_owned();
    v_dup_1.channel_handle = "@solosaaslab".to_owned();

    let mut v_dup_2 = (*make_fixture_outlier(
        "vid_s52_dup_2",
        "How I Priced My Micro-SaaS Onboarding",
        "UC_S52_DUP_CREATOR_00010",
        PACK_INDIE_SAAS,
        15_200,
        180_000,
        36.0,
    ))
    .clone();
    v_dup_2.channel_title = "Solo SaaS Lab".to_owned();
    v_dup_2.channel_handle = "@solosaaslab".to_owned();

    let mut v_peer_3 = (*make_fixture_outlier(
        "vid_s52_peer_3",
        "Building a Local Rust Agent Engine From Scratch",
        "UC_S52_PEER_CREATOR_0020",
        PACK_TECH_AI,
        22_000,
        310_000,
        31.0,
    ))
    .clone();
    v_peer_3.channel_title = "Rust Agent Craft".to_owned();
    v_peer_3.channel_handle = "@rustagentcraft".to_owned();

    let mut v_dormant = (*make_fixture_outlier(
        "vid_s52_dormant",
        "Archived Systems Deep Dive",
        "UC_S52_HEALTH_DORMANT_01",
        PACK_TECH_AI,
        40_000,
        90_000,
        4.5,
    ))
    .clone();
    v_dormant.channel_title = "Dormant Systems".to_owned();
    v_dormant.channel_handle = "@dormantsys".to_owned();
    v_dormant.published_at = "2025-01-10T10:00:00Z".to_owned();
    v_dormant.age_days = 150.0;
    v_dormant.age_hours = 3_600.0;
    v_dormant.likes = 3_600;

    let mut v_shorts_heavy = (*make_fixture_outlier(
        "vid_s52_shorts_host",
        "One Longform Among Many Shorts",
        "UC_S52_HEALTH_SHORTS__02",
        PACK_TECH_AI,
        35_000,
        60_000,
        3.8,
    ))
    .clone();
    v_shorts_heavy.channel_title = "Shorts Heavy Dev".to_owned();
    v_shorts_heavy.channel_handle = "@shortsheavydev".to_owned();
    v_shorts_heavy.published_at = chrono::Utc::now().to_rfc3339();
    v_shorts_heavy.age_days = 1.0;
    v_shorts_heavy.age_hours = 24.0;
    v_shorts_heavy.likes = 2_400;
    v_shorts_heavy.recent_uploads = vec![
        ChannelRecentUpload {
            video_id: "sh_1".to_owned(),
            title: "Tip 1 #shorts".to_owned(),
            views: 15_000,
            duration_sec: 42,
            published_at: chrono::Utc::now().to_rfc3339(),
        },
        ChannelRecentUpload {
            video_id: "sh_2".to_owned(),
            title: "Tip 2 #shorts".to_owned(),
            views: 12_000,
            duration_sec: 50,
            published_at: chrono::Utc::now().to_rfc3339(),
        },
        ChannelRecentUpload {
            video_id: "sh_3".to_owned(),
            title: "Tip 3 #shorts".to_owned(),
            views: 18_000,
            duration_sec: 55,
            published_at: chrono::Utc::now().to_rfc3339(),
        },
    ];

    let mut v_low_org = (*make_fixture_outlier(
        "vid_s52_low_org",
        "Ad-Boosted Funnel Promo",
        "UC_S52_HEALTH_LOWORG__03",
        PACK_INDIE_SAAS,
        28_000,
        80_000,
        4.0,
    ))
    .clone();
    v_low_org.channel_title = "Suspect Promo Channel".to_owned();
    v_low_org.channel_handle = "@suspectpromo".to_owned();
    v_low_org.published_at = chrono::Utc::now().to_rfc3339();
    v_low_org.age_days = 2.0;
    v_low_org.age_hours = 48.0;
    v_low_org.likes = 40; // 0.05% like-to-view (< 0.15% paid-ad spike threshold)

    let mut v_clean = (*make_fixture_outlier(
        "vid_s52_clean",
        "Healthy Organic Engineering Teardown",
        "UC_S52_HEALTH_CLEAN___04",
        PACK_TECH_AI,
        25_000,
        75_000,
        5.0,
    ))
    .clone();
    v_clean.channel_title = "Clean Signal Eng".to_owned();
    v_clean.channel_handle = "@cleansignaleng".to_owned();
    v_clean.published_at = chrono::Utc::now().to_rfc3339();
    v_clean.age_days = 2.0;
    v_clean.age_hours = 48.0;
    v_clean.likes = 3_200;

    let res = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers(
                &[
                    Arc::new(v_dup_1),
                    Arc::new(v_dup_2),
                    Arc::new(v_peer_3),
                    Arc::new(v_dormant),
                    Arc::new(v_shorts_heavy),
                    Arc::new(v_low_org),
                    Arc::new(v_clean),
                ],
                cx,
            );
            // Pre-track @Fireship under a user-renamed group with an existing statistical baseline
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_FIRESHIP_USER_RENAMED".to_owned(),
                    channel_title: "Fireship".to_owned(),
                    channel_handle: "@Fireship".to_owned(),
                    subs: 3_500_000,
                    median_views: 810_000,
                    group_name: "My Renamed AI".to_owned(),
                    added_at_unix: now_unix,
                },
                cx,
            );
        });
        window.render_frame(cx);

        // 1. Single-card Watchlist group action button (`outlier-wl-*`) opens BC-07 Batch Assign dialog
        assert!(window.find("outlier-wl-vid_s52_dup_1").visible());
        window.click("outlier-wl-vid_s52_dup_1", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("watchlist-batch-assign-form").visible());
        assert!(window.find("wl-assign-channels-preview").visible());
        window.click("wl-assign-cancel", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 2. Multi-select 3 cards (2 from same channel + 1 peer) -> compare-action-bar batch group assign
        window.click("outlier-cmp-vid_s52_dup_1", cx);
        window.click("outlier-cmp-vid_s52_dup_2", cx);
        window.click("outlier-cmp-vid_s52_peer_3", cx);
        window.render_frame(cx);
        assert!(window.find("compare-action-bar").visible());
        assert!(window.find("btn-compare-add-watchlist").visible());
        window.click("btn-compare-add-watchlist", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("watchlist-batch-assign-form").visible());
        window.click("wl-assign-cancel", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        let assign_targets = {
            let store = cx.global::<GlobalStore>().read(cx);
            outspike::dialogs::watched_channels_from_videos(&store.compare_selected_videos())
        };
        let assign_form = open_watchlist_batch_assign_dialog(&assign_targets, 3, window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert_eq!(
            assign_form.read(cx).deduplicated_channel_count(),
            2,
            "3 selected videos across 2 creators must auto-deduplicate to 2 channels"
        );
        let assign_inp = assign_form.read(cx).group_input_state().clone();
        let assign_inp_id = assign_inp.entity_id();

        // Zero-Emoji validation rejects emoji group names and keeps dialog open
        let bad_emoji = char::from_u32(0x1F680).unwrap_or('?');
        assign_inp.update(cx, |inp, cx| {
            inp.set_value(format!("Founders {bad_emoji}"), window, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            assign_form.read(cx).group_input_state().entity_id(),
            assign_inp_id,
            "BC-07: WatchlistBatchAssignFormView InputState must persist across redraws"
        );
        window.click("wl-assign-submit", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("wl-assign-error-banner").visible());

        // Valid group name saves deduplicated channels into Watchlist
        assign_inp.update(cx, |inp, cx| {
            inp.set_value("Breakout Builders".to_owned(), window, cx);
        });
        window.render_frame(cx);
        window.click("wl-assign-submit", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        {
            let store = cx.global::<GlobalStore>().read(cx);
            let assigned: Vec<_> = store
                .watched_channels
                .iter()
                .filter(|c| c.group_name == "Breakout Builders")
                .collect();
            assert_eq!(assigned.len(), 2);
            let dup_ch = assigned
                .iter()
                .find(|c| c.channel_id == "UC_S52_DUP_CREATOR_00010")
                .unwrap_or_else(|| panic!("expected deduplicated creator"));
            assert_eq!(dup_ch.subs, 15_200);
        }
        window.click("btn-compare-clear", cx);
        window.render_frame(cx);

        // 3. Built-in Curated Seed Pack Import Dialog (`BC-07` stability + group toggle + baseline preservation)
        let seed_form = open_watchlist_import_dialog(String::new(), window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("wl-seed-catalog-section").visible());
        assert!(window.find("wl-seed-preview-bar").visible());
        assert!(window.find("wl-seed-preview-summary").visible());
        for id in [
            "wl-seed-group-0",
            "wl-seed-group-1",
            "wl-seed-group-2",
            "wl-seed-group-3",
            "wl-seed-group-4",
        ] {
            assert!(window.find(id).visible());
        }
        let seed_grp_ptr = seed_form.read(cx).group_input_state().entity_id();
        let seed_txt_ptr = seed_form.read(cx).payload_input_state().entity_id();

        // Select Group 0 ("AI & Agents" = 18) + Group 2 ("Indie App & SaaS" = 16) -> 34 channels
        window.click("wl-seed-group-0", cx);
        window.click("wl-seed-group-2", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            seed_form.read(cx).group_input_state().entity_id(),
            seed_grp_ptr,
            "BC-07: group InputState must remain stable across seed selection redraws"
        );
        assert_eq!(
            seed_form.read(cx).payload_input_state().entity_id(),
            seed_txt_ptr,
            "BC-07: manifest TextareaState must remain stable across seed selection redraws"
        );
        assert_eq!(seed_form.read(cx).selected_seed_channel_count(), 34);

        window.click("wl-seed-import-btn", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        {
            let store = cx.global::<GlobalStore>().read(cx);
            // 1 pre-existing @Fireship ("My Renamed AI") + 2 "Breakout Builders" + (34 - 1) new seed channels = 36
            assert_eq!(store.watched_channels.len(), 36);
            let fireship = store
                .watched_channels
                .iter()
                .find(|c| c.channel_id == "UC_FIRESHIP_USER_RENAMED")
                .unwrap_or_else(|| panic!("expected pre-existing Fireship entry"));
            assert_eq!(
                fireship.group_name, "My Renamed AI",
                "seed pack import must preserve user-renamed group"
            );
            assert_eq!(fireship.subs, 3_500_000);
            assert_eq!(fireship.median_views, 810_000);
            let ai_cnt = store
                .watched_channels
                .iter()
                .filter(|c| c.group_name == "AI & Agents")
                .count();
            let indie_cnt = store
                .watched_channels
                .iter()
                .filter(|c| c.group_name == "Indie App & SaaS")
                .count();
            assert_eq!(ai_cnt, 17);
            assert_eq!(indie_cnt, 16);
        }

        // 4. Watchlist Channel Chip SNR Health Badges (Dormant, ShortsHeavy, LowOrganic, and Clean)
        GlobalStore::get(cx).update(cx, |store, cx| {
            for (offset, (cid, title, handle)) in [
                ("UC_S52_HEALTH_DORMANT_01", "Dormant Systems", "@dormantsys"),
                (
                    "UC_S52_HEALTH_SHORTS__02",
                    "Shorts Heavy Dev",
                    "@shortsheavydev",
                ),
                (
                    "UC_S52_HEALTH_LOWORG__03",
                    "Suspect Promo Channel",
                    "@suspectpromo",
                ),
                (
                    "UC_S52_HEALTH_CLEAN___04",
                    "Clean Signal Eng",
                    "@cleansignaleng",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                store.toggle_watch_channel_entry(
                    WatchedChannel {
                        channel_id: cid.to_owned(),
                        channel_title: title.to_owned(),
                        channel_handle: handle.to_owned(),
                        subs: 30_000,
                        median_views: 15_000,
                        group_name: "Health Audit".to_owned(),
                        added_at_unix: now_unix + 100 + i64::try_from(offset).unwrap_or(0),
                    },
                    cx,
                );
            }
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
            store.set_watchlist_group_filter(Some("Health Audit".to_owned()), cx);
        });
        window.render_frame(cx);

        assert!(window.find("watch-card-UC_S52_HEALTH_DORMANT_01").visible());
        assert!(
            window
                .find("watch-health-UC_S52_HEALTH_DORMANT_01-dormant")
                .visible()
        );
        assert!(
            window
                .find("watch-health-UC_S52_HEALTH_SHORTS__02-shorts_heavy")
                .visible()
        );
        assert!(
            window
                .find("watch-health-UC_S52_HEALTH_LOWORG__03-low_organic")
                .visible()
        );
        assert!(window.find("watch-card-UC_S52_HEALTH_CLEAN___04").visible());
        assert_eq!(
            window
                .find_all("watch-health-UC_S52_HEALTH_CLEAN___04")
                .len(),
            0,
            "clean organic long-form creator must not render false health warning badges"
        );

        // Hot-switch across all 5 locales and verify badges render cleanly in every locale
        for loc in [
            outspike::core::i18n::Locale::ZhCn,
            outspike::core::i18n::Locale::ZhTw,
            outspike::core::i18n::Locale::Ja,
            outspike::core::i18n::Locale::Ko,
        ] {
            GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(loc, cx));
            window.render_frame(cx);
            assert!(
                window
                    .find("watch-health-UC_S52_HEALTH_DORMANT_01-dormant")
                    .visible()
            );
            assert!(
                window
                    .find("watch-health-UC_S52_HEALTH_SHORTS__02-shorts_heavy")
                    .visible()
            );
            assert!(
                window
                    .find("watch-health-UC_S52_HEALTH_LOWORG__03-low_organic")
                    .visible()
            );
        }
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_locale(outspike::core::i18n::Locale::En, cx);
        });
        window.render_frame(cx);
    });
    assert!(res.is_ok());
}
