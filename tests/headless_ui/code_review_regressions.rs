use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, write_4x3_bmp_fixture,
};
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use outspike::core::{
    creator_lab::{ChannelDnaInput, analyze_channel_dna},
    models::{
        FilterSpec, PLATFORM_YOUTUBE, RadarViewMode, SortBy, SwipeAtom, SwipeAtomKind,
        TranscriptSegment, WatchedChannel,
    },
    niche_presets::PACK_INDIE_SAAS,
    retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, build_video_forensics_ext,
        detect_retention_peaks,
    },
};
use outspike::dialogs::open_settings_dialog;
use outspike::states::{GlobalStore, NavTarget};
use outspike::storage::secrets::{
    read_persisted_youtube_api_key_with_paths, write_youtube_api_key_with_paths,
};
use outspike::views::InspectorTab;
use std::sync::Arc;

#[gpui_kit::test]
fn fast_video_switch_never_corrupts_thumbnail_and_filter_updates_preserve_image_cache(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (temp, _paths, window, ws) = mount_isolated_workspace(cx);

    let thumb_first = temp.path().join("thumb_first.bmp");
    let thumb_second = temp.path().join("thumb_second.bmp");
    write_4x3_bmp_fixture(&thumb_first);
    write_4x3_bmp_fixture(&thumb_second);

    let mut first_raw = (*make_fixture_outlier(
        "vid_race_a",
        "Video A Thumbnail Race Fixture",
        "UC_RACE_A_000000000001",
        PACK_INDIE_SAAS,
        8_000,
        240_000,
        48.0,
    ))
    .clone();
    first_raw.local_thumb_path = None;
    let first_video = Arc::new(first_raw);

    let mut second_raw = (*make_fixture_outlier(
        "vid_race_b",
        "Video B Thumbnail Race Fixture",
        "UC_RACE_B_000000000002",
        PACK_INDIE_SAAS,
        6_000,
        180_000,
        36.0,
    ))
    .clone();
    second_raw.local_thumb_path = Some(thumb_second.clone());
    let second_video = Arc::new(second_raw);

    let _ = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[Arc::clone(&first_video), Arc::clone(&second_video)], cx);
            // User clicks Video A, then rapidly switches to Video B before Video A's thumb task completes
            store.select_video(Some(Arc::clone(&first_video)), cx);
            store.select_video(Some(Arc::clone(&second_video)), cx);
            // Late completion of Video A's hydrated thumbnail must attach strictly to Video A, never Video B
            store.attach_hydrated_thumbnail("vid_race_a", thumb_first.clone(), cx);
        });
        window.render_frame(cx);
    });
    cx.run_until_parked();

    let verify = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let store = cx.global::<GlobalStore>().read(cx);
        let sel = store
            .selected_video
            .as_ref()
            .unwrap_or_else(|| panic!("expected selected_video"));
        assert_eq!(sel.video_id, "vid_race_b");
        assert_eq!(
            sel.local_thumb_path.as_deref(),
            Some(thumb_second.as_path()),
            "Video B must keep its own thumbnail and never receive Video A's hydrated thumbnail"
        );
        let updated_first = store
            .visible_outliers
            .iter()
            .find(|v| v.video_id == "vid_race_a")
            .unwrap_or_else(|| panic!("expected vid_race_a in visible_outliers"));
        assert_eq!(
            updated_first.local_thumb_path.as_deref(),
            Some(thumb_first.as_path()),
            "Video A must receive its hydrated thumbnail even after selection moved to Video B"
        );

        let grid_cache = ws.read(cx).radar_grid_view().read(cx).thumb_cache().clone();
        let loaded_before = grid_cache.read(cx).loaded_image_count();
        assert!(
            loaded_before >= 1,
            "expected grid BoundedImageCache to hold decoded card thumbnails"
        );

        // Changing local filters or sort order must NOT emit CachesCleared or flush BoundedImageCache!
        let next_filters = FilterSpec {
            max_subs: 20_000,
            sort_by: SortBy::TotalViews,
            ..FilterSpec::default()
        };
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.update_filters(next_filters, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            grid_cache.read(cx).loaded_image_count(),
            loaded_before,
            "update_filters must not flush decoded thumbnails from BoundedImageCache"
        );
    });
    assert!(verify.is_ok());
}

#[gpui_kit::test]
fn watchlist_compact_table_sort_isolation_and_creator_lab_return_nav_work(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    let mut wl_high_views = (*make_fixture_outlier(
        "vid_wl_views",
        "High Total Views Older Upload",
        "UC_WL_SORT_000000000001",
        PACK_INDIE_SAAS,
        15_000,
        500_000,
        10.0,
    ))
    .clone();
    wl_high_views.age_days = 20.0;
    wl_high_views.age_hours = 480.0;
    wl_high_views.views_per_hour = 1_041;

    let mut wl_high_vph = (*make_fixture_outlier(
        "vid_wl_vph",
        "High VPH Fresh Upload",
        "UC_WL_SORT_000000000001",
        PACK_INDIE_SAAS,
        15_000,
        120_000,
        32.0,
    ))
    .clone();
    wl_high_vph.age_days = 0.5;
    wl_high_vph.age_hours = 12.0;
    wl_high_vph.views_per_hour = 10_000;

    let v1 = Arc::new(wl_high_views.clone());
    let v2 = Arc::new(wl_high_vph);

    let dna = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_WL_SORT_000000000001".to_owned(),
            channel_handle: "@wlsortcreator".to_owned(),
            channel_title: "WL Sort Creator".to_owned(),
            channel_url: "https://www.youtube.com/@wlsortcreator".to_owned(),
            channel_published_at: Some("2025-05-01".to_owned()),
            subs: 15_000,
            video_count: 12,
            is_self_channel: false,
            raw_uploads: vec![wl_high_views],
        },
        chrono::Utc::now(),
    );

    let check = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[Arc::clone(&v1), Arc::clone(&v2)], cx);
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_WL_SORT_000000000001".to_owned(),
                    channel_title: "WL Sort Creator".to_owned(),
                    channel_handle: "@wlsortcreator".to_owned(),
                    subs: 15_000,
                    median_views: 15_000,
                    group_name: "AI Lab".to_owned(),
                    added_at_unix: 1_766_500_000,
                },
                cx,
            );
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
            store.set_radar_view_mode(RadarViewMode::CompactTable, cx);
        });
        window.render_frame(cx);

        let initial_discovery_sort = cx.global::<GlobalStore>().read(cx).filters.sort_by;
        assert_eq!(initial_discovery_sort, SortBy::TeardownPriority);

        // Clicking VPH column header on Watchlist CompactTable updates watchlist_sort without mutating filters.sort_by
        window.click("radar-th-vph", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).watchlist_sort,
            SortBy::ViewsPerHour
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "vid_wl_vph"
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).filters.sort_by,
            initial_discovery_sort
        );

        // Clicking Views column header flips Watchlist order to TotalViews
        window.click("radar-th-views", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).watchlist_sort,
            SortBy::TotalViews
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "vid_wl_views"
        );

        // Navigate to SavedBookmarks, open CreatorLab, then click Back -> must return to SavedBookmarks!
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.toggle_bookmark(&v1, cx);
            store.select_discover_nav(NavTarget::SavedBookmarks, cx);
            store.seed_test_creator_profile(dna.clone(), true, cx);
        });
        window.render_frame(cx);
        assert!(matches!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab(_)
        ));

        window.click("btn-creator-lab-back", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::SavedBookmarks
        );
    });
    assert!(check.is_ok());
}

#[gpui_kit::test]
fn swipe_library_cjk_tags_all_pill_reset_and_orphan_tag_cleanup_work(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, ws) = mount_isolated_workspace(cx);

    let atoms = vec![
        SwipeAtom {
            id: "atom_cjk_1".to_owned(),
            platform: PLATFORM_YOUTUBE.to_owned(),
            atom_kind: SwipeAtomKind::Hook,
            source_video_id: None,
            source_channel: Some("@cjk1".to_owned()),
            niche_pack_id: None,
            start_sec: Some(0.0),
            end_sec: Some(15.0),
            title_or_template: "CJK Hook Atom 1".to_owned(),
            content_body: "First hook".to_owned(),
            takeaway_note: "Contrast lead".to_owned(),
            tags: vec!["开头".to_owned(), "Hook".to_owned()],
            outlier_multiplier: Some(18.0),
            created_at_unix: 1_766_500_100,
        },
        SwipeAtom {
            id: "atom_cjk_2".to_owned(),
            platform: PLATFORM_YOUTUBE.to_owned(),
            atom_kind: SwipeAtomKind::TitleFormula,
            source_video_id: None,
            source_channel: Some("@cjk2".to_owned()),
            niche_pack_id: None,
            start_sec: None,
            end_sec: None,
            title_or_template: "CJK Title Atom 2".to_owned(),
            content_body: "Second title".to_owned(),
            takeaway_note: String::new(),
            tags: vec!["标题".to_owned(), "hook".to_owned(), "rare_tag".to_owned()],
            outlier_multiplier: Some(12.0),
            created_at_unix: 1_766_500_200,
        },
    ];

    let check = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_swipe_atoms(atoms, cx);
            store.select_discover_nav(NavTarget::SwipeLibrary, cx);
        });
        window.render_frame(cx);

        // Both distinct 2-character CJK tags (`#开头` vs `#标题`) must render without ID collision,
        // and `#Hook` + `#hook` must merge case-insensitively with count 2.
        let cjk_hook_tag_id = "swipe-tag-u5f00_u5934_";
        let cjk_title_tag_id = "swipe-tag-u6807_u9898_";
        assert!(window.find(cjk_hook_tag_id).visible());
        assert!(window.find(cjk_title_tag_id).visible());
        assert!(window.find("swipe-tag-hook").visible());

        // Filter by `#开头` -> only atom_cjk_1 visible; clicking `swipe-filter-all` resets tag_filter!
        window.click(cjk_hook_tag_id, cx);
        window.render_frame(cx);
        assert_eq!(
            ws.read(cx).swipe_library_view().read(cx).tag_filter(),
            Some("开头")
        );
        assert!(window.find("swipe-atom-card-atom_cjk_1").visible());
        assert!(window.try_find("swipe-atom-card-atom_cjk_2").is_none());

        window.click("swipe-filter-all", cx);
        window.render_frame(cx);
        assert_eq!(ws.read(cx).swipe_library_view().read(cx).tag_filter(), None);
        assert!(window.find("swipe-atom-card-atom_cjk_2").visible());

        // Filter by `#rare_tag`, then delete `atom_cjk_2` -> orphaned tag_filter must auto-clear!
        window.click("swipe-tag-rare_tag", cx);
        window.render_frame(cx);
        assert_eq!(
            ws.read(cx).swipe_library_view().read(cx).tag_filter(),
            Some("rare_tag")
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            let _ = store.delete_swipe_atom_by_id("atom_cjk_2", cx);
        });
        window.render_frame(cx);
        assert_eq!(ws.read(cx).swipe_library_view().read(cx).tag_filter(), None);
        assert!(window.find("swipe-atom-card-atom_cjk_1").visible());
    });
    assert!(check.is_ok());
}

#[gpui_kit::test]
fn inspector_film_strip_hover_leave_study_note_target_binding_and_settings_vault_guard_work(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    // Pre-persist an encrypted API key on disk so we can verify SettingsDialog validation & preservation
    write_youtube_api_key_with_paths(&paths, "AIzaSyPersistedBeforeDialog999")
        .unwrap_or_else(|e| panic!("write persisted key: {e}"));

    let v1 = make_fixture_outlier(
        "vid_insp_a",
        "Inspector Film Strip & Study Note Video A",
        "UC_INSP_000000000000001",
        PACK_INDIE_SAAS,
        9_000,
        280_000,
        35.0,
    );
    let v2 = make_fixture_outlier(
        "vid_insp_b",
        "Inspector Study Note Video B",
        "UC_INSP_000000000000002",
        PACK_INDIE_SAAS,
        7_500,
        190_000,
        24.0,
    );

    let transcript = vec![
        TranscriptSegment::new(0.0, 12.0, "Opening hook spoken line."),
        TranscriptSegment::new(210.0, 14.0, "Mid-video retention spike reveal."),
    ];
    let buckets: Vec<HeatmapBucket> = (0..20)
        .map(|i| HeatmapBucket {
            start_sec: f64::from(i) * 42.0,
            duration_sec: 42.0,
            intensity: if i == 10 { 0.96 } else { 0.25 },
        })
        .collect();
    let mut ext = build_video_forensics_ext(&v1, &[], &transcript, None, Vec::new(), 1_766_500_000);
    ext.heatmap = Some(HeatmapCurve {
        source: HeatmapSource::MacroMarkersListEntity,
        peak_windows: detect_retention_peaks(&buckets),
        buckets,
    });

    let check = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[Arc::clone(&v1), Arc::clone(&v2)], cx);
            store.select_video(Some(Arc::clone(&v1)), cx);
            store.seed_test_materials("vid_insp_a", Some(Vec::new()), Some(transcript), cx);
            store.seed_test_forensics(ext, true, cx);
            store.open_video_detail(Arc::clone(&v1), cx);
        });
        window.render_frame(cx);

        let inspector = ws.read(cx).inspector_view().clone();
        inspector.update(cx, |insp, cx| {
            insp.switch_tab(InspectorTab::Script, window, cx);
            // Pin bin 4, hover bin 14, then clear hover on bin 14 -> must restore pinned bin 4!
            insp.preview_film_strip_bin(4, true, window, cx);
        });
        assert_eq!(inspector.read(cx).active_film_strip_bin(), Some(4));

        inspector.update(cx, |insp, cx| {
            insp.preview_film_strip_bin(14, false, window, cx);
        });
        assert_eq!(inspector.read(cx).active_film_strip_bin(), Some(14));

        inspector.update(cx, |insp, cx| {
            insp.clear_hovered_film_strip_bin(14, window, cx);
        });
        assert_eq!(inspector.read(cx).active_film_strip_bin(), Some(4));

        // Type an uncommitted study note draft into Video A's textarea, then switch selection to Video B:
        // Video A must receive the auto-saved draft and Video B's study note must stay clean!
        inspector.update(cx, |insp, cx| {
            insp.study_note_input_state().update(cx, |ta, cx| {
                ta.set_value("Draft note typed on Video A", window, cx);
            });
        });
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_video(Some(Arc::clone(&v2)), cx);
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(
                store
                    .study_note_for("vid_insp_a")
                    .map(|n| n.takeaway_note.as_str()),
                Some("Draft note typed on Video A")
            );
            assert!(store.study_note_for("vid_insp_b").is_none());
        }

        // Open SettingsDialog and immediately click Save BEFORE `run_until_parked()` hydrates the secret:
        // persisted API key on disk must NOT be deleted!
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        let (still_persisted, _) = read_persisted_youtube_api_key_with_paths(&paths)
            .unwrap_or_else(|e| panic!("persisted key must survive unhydrated save: {e}"));
        assert_eq!(still_persisted, "AIzaSyPersistedBeforeDialog999");

        // Re-open SettingsDialog, enter non-ASCII invalid key -> DialogErrorBanner must display and block close!
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        window.click("settings-api-key", cx);
        window.input("非法中文Key", cx);
        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "invalid API key must keep SettingsDialog open"
        );
        assert!(window.find("settings-save-error").visible());
        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(check.is_ok());
}
