use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, scroll_into_view,
    write_solid_png,
};
use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use outspike::core::models::TranscriptSegment;
use outspike::core::niche_presets::PACK_INDIE_SAAS;
use outspike::states::{GlobalStore, NavTarget};
use outspike::storage::db::open_db;
use std::sync::Arc;

#[gpui_kit::test]
fn step31_feed_shadowbox_draft_mix_shuffle_180px_blind_mask_and_bounded_cache_work(
    cx: &mut TestAppContext,
) {
    use gpui_kit::Resource;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let draft_png_a = write_solid_png(
        &paths.config_dir,
        "draft_cover_a.png",
        1280,
        720,
        [37, 99, 235],
    );
    let draft_png_b = write_solid_png(
        &paths.config_dir,
        "draft_cover_b.png",
        1280,
        720,
        [249, 115, 22],
    );

    let mut videos = Vec::new();
    for idx in 1..=6_u32 {
        let vid = format!("vid_sb_ui_{idx}");
        let rank_desc = 7 - idx;
        videos.push(make_fixture_outlier(
            &vid,
            &format!("Real Niche Outlier #{idx}: How Tiny Teams Ship 10x Faster"),
            &format!("ch_sb_{idx}"),
            PACK_INDIE_SAAS,
            4_500 + u64::from(idx) * 800,
            190_000 + u64::from(rank_desc) * 20_000,
            22.0 + f64::from(rank_desc) * 5.0,
        ));
    }

    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&videos, cx);
        });
        window.render_frame(cx);

        let grid = ws.read(cx).radar_grid_view().clone();
        assert!(!grid.read(cx).is_shadowbox_open());
        assert!(window.try_find("shadowbox-workbench-bar").is_none());

        // Toggle Shadow-Boxing open from the filter bar
        window.click("btn-shadowbox-toggle", cx);
        window.render_frame(cx);
        assert!(grid.read(cx).is_shadowbox_open());
        assert!(window.find("shadowbox-workbench-bar").visible());

        // Provide local cover draft + A/B candidate titles
        grid.update(cx, |view, cx| {
            view.set_shadowbox_draft_image(Some(draft_png_a.clone()), window, cx);
            view.shadowbox_title_a_state().update(cx, |inp, cx| {
                inp.set_value("I Replaced 5 SaaS Tools With One Rust App", window, cx);
            });
            view.shadowbox_title_b_state().update(cx, |inp, cx| {
                inp.set_value("Why Solo Devs Are Ditching Electron in 2026", window, cx);
            });
        });
        window.render_frame(cx);

        // Both Draft A and Draft B render cleanly inside the live grid
        assert!(window.find("shadowbox-draft-card-a").visible());
        assert!(window.find("shadowbox-draft-card-b").visible());

        // Shuffle changes draft insertion slots deterministically
        let before_slots = grid.read(cx).shadowbox_draft_positions(videos.len(), cx);
        assert_eq!(before_slots.len(), 2);
        window.click("btn-shadowbox-shuffle", cx);
        window.render_frame(cx);
        let after_slots = grid.read(cx).shadowbox_draft_positions(videos.len(), cx);
        assert_ne!(
            before_slots, after_slots,
            "clicking Shuffle must move blind-test draft positions"
        );

        // Toggle 180px Mobile Feed compact grid -> exact 180px card width & 16:9 stage
        window.click("btn-shadowbox-180px", cx);
        window.render_frame(cx);
        assert!(grid.read(cx).is_shadowbox_180px_mode());
        let compact_card = window.find("shadowbox-draft-card-a").bounds();
        assert!(
            (compact_card.size.width.as_f32() - 180.0).abs() <= 1.5,
            "180px Feed mode must lock card width at 180px (got {})",
            compact_card.size.width.as_f32()
        );
        let compact_stage = window.find("shadowbox-draft-stage-a").bounds();
        let compact_ratio =
            compact_stage.size.width.as_f32() / compact_stage.size.height.as_f32().max(1.0);
        assert!(
            (compact_ratio - (16.0 / 9.0)).abs() < 0.05,
            "180px Feed cover stage must remain 16:9 (got {compact_ratio})"
        );

        // Toggle Blind Mask + Dark/Light Theme switcher inside Shadow-Box bar
        let initial_dark = cx.global::<GlobalStore>().read(cx).theme_mode.is_dark();
        window.click("btn-shadowbox-blind-mask", cx);
        window.click("btn-shadowbox-theme", cx);
        window.render_frame(cx);
        assert!(grid.read(cx).is_shadowbox_blind_mode());
        assert_ne!(
            cx.global::<GlobalStore>().read(cx).theme_mode.is_dark(),
            initial_dark
        );
    });
    assert!(step1.is_ok());

    // Wait for background bounded image decode to finish and confirm downscale + LRU eviction on swap
    cx.run_until_parked();
    let step2 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let grid = ws.read(cx).radar_grid_view().clone();
        let cache = grid.read(cx).thumb_cache().clone();
        let res_a = Resource::Path(Arc::from(draft_png_a.clone()));
        let decoded_a = cache
            .read(cx)
            .get_loaded(&res_a)
            .unwrap_or_else(|| panic!("expected draft cover A to decode via BoundedImageCache"));
        assert_eq!(decoded_a.size(0).width.0, 640);
        assert_eq!(decoded_a.size(0).height.0, 360);

        // Swapping to draft_png_b must evict draft_png_a from BoundedImageCache (zero texture leak)
        grid.update(cx, |view, cx| {
            view.set_shadowbox_draft_image(Some(draft_png_b.clone()), window, cx);
        });
        window.render_frame(cx);
        assert!(
            !cache.read(cx).contains(&res_a),
            "previous draft cover must be evicted from BoundedImageCache on replacement"
        );

        // Closing Shadow-Boxing restores normal responsive grid and hides sandbox bar
        window.click("btn-shadowbox-close", cx);
        window.render_frame(cx);
        assert!(!grid.read(cx).is_shadowbox_open());
        assert!(!grid.read(cx).is_shadowbox_180px_mode());
        assert!(window.try_find("shadowbox-workbench-bar").is_none());
        assert!(window.try_find("shadowbox-draft-card-a").is_none());
    });
    assert!(step2.is_ok());
}

#[gpui_kit::test]
fn step33_atomic_swipe_library_clip_filter_tag_edit_delete_confirm_and_export_work(
    cx: &mut TestAppContext,
) {
    use gpui_kit::Resource;
    use outspike::core::{
        briefing::{AtomSearchReport, suggest_title_formula_template},
        models::{PLATFORM_YOUTUBE, SwipeAtom, SwipeAtomKind},
        niche_presets::contains_forbidden_emoji,
        retention::{
            HeatmapBucket, HeatmapCurve, HeatmapSource, VideoForensicsExt,
            build_video_forensics_ext, detect_retention_peaks,
        },
    };
    use outspike::storage::{
        db::{
            read_today_pt_quota, save_transcript, search_swipe_atoms, upsert_video_forensics_ext,
        },
        paths::thumb_file_path_in,
    };
    use outspike::views::InspectorTab;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let vid = "vid_swipe_ui_1";
    std::fs::create_dir_all(paths.thumb_cache_dir())
        .unwrap_or_else(|e| panic!("mkdir thumb cache dir failed: {e}"));
    let thumb_path = thumb_file_path_in(&paths.thumb_cache_dir(), vid)
        .unwrap_or_else(|| panic!("expected valid thumb path"));
    let img = image::RgbImage::from_pixel(640, 360, image::Rgb([37, 99, 235]));
    img.save_with_format(&thumb_path, image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("save fixture thumb failed: {e}"));

    let mut outlier = (*make_fixture_outlier(
        vid,
        "How 1 Boring Tool Cut SaaS Spend by 70% ($18,000/yr) in 2026",
        "ch_swipe_1",
        PACK_INDIE_SAAS,
        6_200,
        295_000,
        44.0,
    ))
    .clone();
    outlier.local_thumb_path = Some(thumb_path.clone());
    outlier.description = "00:00 Hook\n02:10 Core Twist".to_owned();
    let outlier = Arc::new(outlier);

    {
        let conn = open_db(&paths.sqlite_db_path())
            .unwrap_or_else(|e| panic!("open isolated sqlite failed: {e}"));
        let transcript = vec![
            TranscriptSegment::new(
                0.0,
                14.0,
                "SWIPE_HOOK_VERBATIM Most founders overpay $18,000 a year for unused seats.",
            ),
            TranscriptSegment::new(
                135.0,
                18.0,
                "SWIPE_PEAK_VERBATIM One local SQLite ledger replaced four enterprise subscriptions.",
            ),
        ];
        save_transcript(&conn, vid, &transcript)
            .unwrap_or_else(|e| panic!("save transcript failed: {e}"));

        let buckets: Vec<HeatmapBucket> = (0..20)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * 20.0,
                duration_sec: 20.0,
                intensity: if i == 6 || i == 7 { 0.94 } else { 0.22 },
            })
            .collect();
        let mut ext: VideoForensicsExt =
            build_video_forensics_ext(&outlier, &[], &transcript, None, Vec::new(), 1_766_000_000);
        ext.heatmap = Some(HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            peak_windows: detect_retention_peaks(&buckets),
            buckets,
        });
        upsert_video_forensics_ext(&conn, &ext)
            .unwrap_or_else(|e| panic!("upsert forensics failed: {e}"));
    }

    // 1. Seed video, open Script tab, clip Golden Hook & Retention Peak #1 via inspector clip modals
    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(std::slice::from_ref(&outlier), cx);
        });
        window.render_frame(cx);
    });
    assert!(step1.is_ok());
    cx.run_until_parked();

    let step2 = cx.update_window(window.into(), |_, window, cx| {
        window.click("outlier-card-vid_swipe_ui_1", cx);
        window.render_frame(cx);
        let insp = ws.read(cx).inspector_view().clone();
        insp.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);

        // Clip Peak #1 directly from Retention Peak row
        scroll_into_view(window, "inspector-tab-scroll-body", "btn-clip-peak-0", cx);
        window.click("btn-clip-peak-0", cx);
        window.render_frame(cx);
        assert!(window.find("swipe-dlg-save").visible());
        window.click("swipe-dlg-save", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).swipe_atoms_count(), 1);

        // Scroll to Golden Hook Zone and clip 00:00 - 00:45 opening hook
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "btn-clip-golden-hook",
            cx,
        );
        window.click("btn-clip-golden-hook", cx);
        window.render_frame(cx);
        assert!(window.find("swipe-dlg-save").visible());
        window.click("swipe-dlg-save", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).swipe_atoms_count(), 2);

        // Add TitleFormula & ThumbnailFrame atoms through AppStore to cover all 4 kinds
        let title_tpl = suggest_title_formula_template(&outlier.title);
        GlobalStore::get(cx).update(cx, |store, cx| {
            let _ = store.save_swipe_atom(
                SwipeAtom {
                    id: "atom_title_ui_1".to_owned(),
                    platform: PLATFORM_YOUTUBE.to_owned(),
                    atom_kind: SwipeAtomKind::TitleFormula,
                    source_video_id: Some(vid.to_owned()),
                    source_channel: Some(outlier.channel_handle.clone()),
                    niche_pack_id: Some(PACK_INDIE_SAAS.to_owned()),
                    start_sec: None,
                    end_sec: None,
                    title_or_template: title_tpl,
                    content_body: outlier.title.clone(),
                    takeaway_note: "Contrast concrete dollar savings with tiny team".to_owned(),
                    tags: vec!["pricing".to_owned(), "contrast".to_owned()],
                    outlier_multiplier: Some(outlier.outlier_multiplier),
                    created_at_unix: 1_766_000_100,
                },
                false,
                cx,
            );
            let _ = store.save_swipe_atom(
                SwipeAtom {
                    id: "atom_thumb_ui_1".to_owned(),
                    platform: PLATFORM_YOUTUBE.to_owned(),
                    atom_kind: SwipeAtomKind::ThumbnailFrame,
                    source_video_id: Some(vid.to_owned()),
                    source_channel: Some(outlier.channel_handle.clone()),
                    niche_pack_id: Some(PACK_INDIE_SAAS.to_owned()),
                    start_sec: None,
                    end_sec: None,
                    title_or_template: "Split Dark Ledger vs Big Cobalt Number".to_owned(),
                    content_body: "3-word max left focal point readable at 180px".to_owned(),
                    takeaway_note: "Zero small text in lower-right timestamp corner".to_owned(),
                    tags: vec!["thumbnail".to_owned(), "contrast".to_owned()],
                    outlier_multiplier: Some(outlier.outlier_multiplier),
                    created_at_unix: 1_766_000_200,
                },
                false,
                cx,
            );
        });
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).swipe_atoms_count(), 4);

        // Open Swipe Library via Sidebar navigation
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::SwipeLibrary, cx);
        });
        window.render_frame(cx);
        assert!(window.find("center-swipe-library-pane").visible());
        assert!(window.find("swipe-atom-card-atom_thumb_ui_1").visible());
        assert!(window.find("swipe-thumb-atom_thumb_ui_1").visible());

        // Filter by TitleFormula kind -> only title atom remains visible
        window.click("swipe-filter-title", cx);
        window.render_frame(cx);
        assert!(window.find("swipe-atom-card-atom_title_ui_1").visible());
        assert!(window.try_find("swipe-atom-card-atom_thumb_ui_1").is_none());

        // Copy atom snippet to clipboard
        window.click("btn-swipe-copy-atom_title_ui_1", cx);
        window.render_frame(cx);
        let copied = cx
            .read_from_clipboard()
            .and_then(|c| c.text())
            .unwrap_or_else(|| panic!("expected copied swipe atom on clipboard"));
        assert!(copied.contains("[$Amount]"));
        assert!(!contains_forbidden_emoji(&copied));

        // Reset to All & filter by shared tag `#contrast` -> matches title + thumbnail atoms
        window.click("swipe-filter-all", cx);
        window.render_frame(cx);
        window.click("swipe-tag-contrast", cx);
        window.render_frame(cx);
        assert!(window.find("swipe-atom-card-atom_title_ui_1").visible());
        assert!(window.find("swipe-atom-card-atom_thumb_ui_1").visible());

        // Clear tag filter & trigger Export .md
        window.click("swipe-tag-contrast", cx);
        window.render_frame(cx);
        window.click("btn-swipe-export-md", cx);
    });
    assert!(step2.is_ok());

    cx.run_until_parked();
    let md_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_swipe_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected .md swipe export path"));
    assert!(md_path.is_file());
    assert_eq!(md_path.extension().and_then(|s| s.to_str()), Some("md"));
    let md_text = std::fs::read_to_string(&md_path)
        .unwrap_or_else(|e| panic!("read exported swipe .md failed: {e}"));
    assert!(md_text.contains("SWIPE_HOOK_VERBATIM"));
    assert!(md_text.contains("atom_title_ui_1"));
    assert!(!contains_forbidden_emoji(&md_text));

    // Export .json & verify ThumbnailFrame cover decoded through SwipeLibraryView's BoundedImageCache
    let step3 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let swipe_view = ws.read(cx).swipe_library_view().clone();
        let swipe_cache = swipe_view.read(cx).thumb_cache().clone();
        let res = Resource::Path(Arc::from(thumb_path.clone()));
        assert!(
            swipe_cache.read(cx).get_loaded(&res).is_some(),
            "ThumbnailFrame cover must load through SwipeLibraryView's scoped BoundedImageCache"
        );

        window.click("btn-swipe-export-json", cx);
    });
    assert!(step3.is_ok());

    cx.run_until_parked();
    let json_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_swipe_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected .json swipe export path"));
    assert!(json_path.is_file());
    assert_eq!(json_path.extension().and_then(|s| s.to_str()), Some("json"));
    let json_text = std::fs::read_to_string(&json_path)
        .unwrap_or_else(|e| panic!("read exported swipe .json failed: {e}"));
    let parsed_report: AtomSearchReport = serde_json::from_str(&json_text)
        .unwrap_or_else(|e| panic!("exported swipe JSON invalid: {e}"));
    assert_eq!(parsed_report.platform, "youtube");
    assert_eq!(parsed_report.total_matches, 4);
    assert_eq!(parsed_report.atoms.len(), 4);

    // Secondary delete confirmation: Cancel keeps record; Confirm removes from UI & SQLite
    let step4 = cx.update_window(window.into(), |_, window, cx| {
        window.click("btn-swipe-delete-atom_title_ui_1", cx);
        window.render_frame(cx);
        assert!(window.find("cancel-delete-swipe-atom").visible());
        window.click("cancel-delete-swipe-atom", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).swipe_atoms_count(), 4);

        window.click("btn-swipe-delete-atom_title_ui_1", cx);
        window.render_frame(cx);
        window.click("confirm-delete-swipe-atom", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).swipe_atoms_count(), 3);
        assert!(window.try_find("swipe-atom-card-atom_title_ui_1").is_none());
    });
    assert!(step4.is_ok());

    cx.run_until_parked();
    let conn = open_db(&paths.sqlite_db_path())
        .unwrap_or_else(|e| panic!("open sqlite verify failed: {e}"));
    let remaining = search_swipe_atoms(&conn, None, None, None, 50)
        .unwrap_or_else(|e| panic!("search_swipe_atoms failed: {e}"));
    assert_eq!(remaining.len(), 3);
    let quota = read_today_pt_quota(&conn).unwrap_or_else(|e| panic!("quota check failed: {e}"));
    assert_eq!(quota.used_units, 0);
}
