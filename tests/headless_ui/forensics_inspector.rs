use crate::{GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, scroll_into_view};
use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use outspike::core::models::{HotComment, TranscriptSegment};
use outspike::core::niche_presets::PACK_INDIE_SAAS;
use outspike::states::{GlobalStore, NavTarget};
use outspike::storage::db::open_db;
use std::sync::Arc;

#[gpui_kit::test]
fn study_notes_workflow_status_persists_filters_saved_view_and_injects_into_prompt(
    cx: &mut TestAppContext,
) {
    use outspike_core::models::StudyWorkflowStatus;
    use outspike_storage::db::get_video_study_note;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let vid_a = make_fixture_outlier(
        "vid_note_a",
        "How One Indie Dev Hit 80K MRR",
        "UC_NOTE_A",
        "indie_saas",
        8_400,
        620_000,
        74.0,
    );
    let vid_b = make_fixture_outlier(
        "vid_note_b",
        "Why Everyone Switched to Local SQLite",
        "UC_NOTE_B",
        "tech_ai",
        11_200,
        410_000,
        52.0,
    );

    let step_result = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[Arc::clone(&vid_a), Arc::clone(&vid_b)], cx);
            // Bookmark vid_b as default ToStudy; leave vid_a unbookmarked initially
            store.toggle_bookmark(&vid_b, cx);
            store.open_video_detail(Arc::clone(&vid_a), cx);
        });
        window.render_frame(cx);

        let insp = ws.read(cx).inspector_view().clone();

        // 1. Focus study note input, type takeaway, and click Adaptable pill ->
        // auto-bookmarks vid_a, updates status, and injects note into forensic prompt!
        let note_input = insp.read(cx).study_note_input_state().clone();
        note_input.update(cx, |s, cx| {
            s.set_value("Steal the 02:15 unit economics twist", window, cx);
        });
        window.render_frame(cx);
        window.click("insp-status-adaptable", cx);
        window.render_frame(cx);

        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.saved_bookmarks_count(), 2);
            assert_eq!(store.saved_status_counts(), (2, 1, 1, 0));
            assert_eq!(
                store.workflow_status_for("vid_note_a"),
                StudyWorkflowStatus::Adaptable
            );
            assert_eq!(
                store
                    .study_note_for("vid_note_a")
                    .map(|n| n.takeaway_note.as_str()),
                Some("Steal the 02:15 unit economics twist")
            );
        }

        let prompt = insp.read(cx).build_current_forensic_prompt(cx);
        assert!(prompt.contains("Creator Study Note"));
        assert!(prompt.contains("[Adaptable] Steal the 02:15 unit economics twist"));

        // 2. Switch to Saved Bookmarks and verify status filter pills narrow the grid accurately
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::SavedBookmarks, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_saved_status_filter(Some(StudyWorkflowStatus::Adaptable), cx);
        });
        window.render_frame(cx);
        {
            let vis = &cx.global::<GlobalStore>().read(cx).visible_outliers;
            assert_eq!(vis.len(), 1);
            assert_eq!(vis[0].video_id, "vid_note_a");
        }

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_saved_status_filter(Some(StudyWorkflowStatus::ToStudy), cx);
        });
        window.render_frame(cx);
        {
            let vis = &cx.global::<GlobalStore>().read(cx).visible_outliers;
            assert_eq!(vis.len(), 1);
            assert_eq!(vis[0].video_id, "vid_note_b");
        }

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_saved_status_filter(Some(StudyWorkflowStatus::Produced), cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            0
        );

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_saved_status_filter(None, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );
    });
    assert!(step_result.is_ok());

    cx.run_until_parked();

    // 3. Verify background SQLite persistence wrote cleanly to `video_study_notes`
    let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
    let persisted = get_video_study_note(&conn, "vid_note_a")
        .unwrap_or_else(|e| panic!("query study note: {e}"))
        .unwrap_or_else(|| panic!("expected persisted study note for vid_note_a"));
    assert_eq!(persisted.workflow_status, StudyWorkflowStatus::Adaptable);
    assert_eq!(
        persisted.takeaway_note,
        "Steal the 02:15 unit economics twist"
    );
}

#[gpui_kit::test]
fn step22_retention_peaks_pacing_sponsorblock_degradation_and_prompt_injection_work(
    cx: &mut TestAppContext,
) {
    use outspike::views::InspectorTab;
    use outspike_core::{
        forensics::{extract_comment_insights, parse_description_chapters},
        models::{HotComment, TranscriptSegment},
        retention::{
            HeatmapBucket, HeatmapCurve, HeatmapSource, ProductionHintKind, RetentionPeakWindow,
            SponsorSegment, StoryboardLevel, StoryboardSpec, VideoForensicsExt,
            compute_pacing_telemetry,
        },
    };
    use outspike_storage::db::{open_db, upsert_video_forensics_ext};

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_tmp, paths, window, workspace) = mount_isolated_workspace(cx);

    let mut vid_a = (*make_fixture_outlier(
        "vid_ret_ui_1",
        "Why One $294 Fee Triggered an FTC Case Breakdown",
        "UC_RET_UI",
        "biz_finance",
        8_400,
        420_000,
        52.0,
    ))
    .clone();
    vid_a.duration_sec = 900;
    vid_a.duration_fmt = "15:00".to_owned();
    vid_a.description = "0:00 Hook\n02:30 Fee Math\n06:00 Smoking Gun\n11:00 Playbook".to_owned();

    let mut vid_b = (*make_fixture_outlier(
        "vid_ret_ui_2",
        "Fresh Upload Without Heatmap Yet",
        "UC_RET_UI",
        "biz_finance",
        8_400,
        140_000,
        18.0,
    ))
    .clone();
    vid_b.duration_sec = 600;
    vid_b.duration_fmt = "10:00".to_owned();
    vid_b.description = "0:00 Intro\n03:00 Core Evidence\n07:30 Wrap Up".to_owned();

    let transcript_a = vec![
        TranscriptSegment::new(
            0.0,
            10.0,
            "He clicked cancel and saw a $294.80 penalty fee immediately.",
        ),
        TranscriptSegment::new(
            365.0,
            12.0,
            "UI_PEAK_VERBATIM: Internal renewal churn jumped 3.8x after the popup.",
        ),
    ];
    let comments_a = vec![HotComment {
        comment_id: "c_ui_1".to_owned(),
        author: "IndieSam".to_owned(),
        text: "Replayed 06:08 twice, that churn chart is unreal.".to_owned(),
        like_count: 820,
        reply_count: 11,
        published_at: "2026-12-12".to_owned(),
    }];
    let chapters_a = parse_description_chapters(&vid_a.description, Some(vid_a.duration_sec));
    let insights_a = extract_comment_insights(&comments_a, Some(vid_a.duration_sec));
    let pacing_a = compute_pacing_telemetry(&transcript_a);

    let full_forensics = VideoForensicsExt {
        video_id: vid_a.video_id.clone(),
        chapters: chapters_a,
        comment_insights: insights_a,
        heatmap: Some(HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            buckets: (0..20_u32)
                .map(|i| HeatmapBucket {
                    start_sec: f64::from(i * 45),
                    duration_sec: 45.0,
                    intensity: if i == 8 {
                        1.0
                    } else if i == 3 {
                        0.82
                    } else {
                        0.24
                    },
                })
                .collect(),
            peak_windows: vec![RetentionPeakWindow {
                rank: 1,
                start_sec: 360.0,
                end_sec: 405.0,
                peak_sec: 370.0,
                peak_intensity: 1.0,
                chapter_title: Some("Smoking Gun".to_owned()),
                transcript_excerpt: Some(
                    "UI_PEAK_VERBATIM: Internal renewal churn jumped 3.8x after the popup."
                        .to_owned(),
                ),
                comment_anchor_sec: Some(368),
                comment_anchor_mentions: 1,
                comment_anchor_likes: 820,
            }],
        }),
        storyboard: Some(StoryboardSpec {
            base_url: "https://i.ytimg.com/sb/vid_ret_ui_1/L$L/$N.jpg".to_owned(),
            levels: vec![StoryboardLevel {
                level_index: 2,
                frame_width: 160,
                frame_height: 90,
                frame_count: 100,
                cols: 5,
                rows: 5,
                interval_ms: 9_000,
                name_template: "M$M".to_owned(),
                sigh: "rs$UI".to_owned(),
            }],
        }),
        sponsor_segments: vec![SponsorSegment {
            uuid: "sb_ui_1".to_owned(),
            category: "sponsor".to_owned(),
            start_sec: 180.0,
            end_sec: 225.0,
            votes: 6,
            video_duration_sec: Some(900.0),
        }],
        pacing: pacing_a.clone(),
        production_hints: vec![
            ProductionHintKind::CaseStudyOrDataDeck,
            ProductionHintKind::ChapterStructured,
        ],
        fetched_at_unix: 1_765_000_000,
    };

    // Pre-seed vid_b into isolated SQLite `video_forensics_ext` to prove 0-network SQLite hydration
    {
        let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
        let cached_b = VideoForensicsExt {
            video_id: vid_b.video_id.clone(),
            chapters: parse_description_chapters(&vid_b.description, Some(vid_b.duration_sec)),
            heatmap: None,
            storyboard: None,
            sponsor_segments: Vec::new(),
            pacing: None,
            production_hints: vec![ProductionHintKind::TalkingHeadOrEssay],
            fetched_at_unix: 1_765_000_123,
            ..VideoForensicsExt::default()
        };
        upsert_video_forensics_ext(&conn, &cached_b)
            .unwrap_or_else(|e| panic!("seed video_forensics_ext: {e}"));
    }

    let arc_a = Arc::new(vid_a);
    let arc_b = Arc::new(vid_b);

    let step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[Arc::clone(&arc_a), Arc::clone(&arc_b)], cx);
            store.open_video_detail(Arc::clone(&arc_a), cx);
            store.seed_test_materials(
                &arc_a.video_id,
                Some(comments_a.clone()),
                Some(transcript_a.clone()),
                cx,
            );
            store.seed_test_forensics(full_forensics.clone(), true, cx);
        });

        let inspector = workspace.read(cx).inspector_view().clone();
        inspector.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);

        // 1. Script tab renders Retention Peaks card, sparkline, peak row, pacing card, SponsorBlock, and hints
        assert!(window.find("inspector-retention-peaks-card").visible());
        assert!(window.find("inspector-heatmap-sparkline").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "retention-peak-row-vid_ret_ui_1-0",
            cx,
        );
        assert!(window.find("retention-peak-row-vid_ret_ui_1-0").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-pacing-reference-card",
            cx,
        );
        assert!(window.find("inspector-pacing-reference-card").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-sponsorblock-strip",
            cx,
        );
        assert!(window.find("inspector-sponsorblock-strip").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-production-hints-row",
            cx,
        );
        assert!(window.find("inspector-production-hints-row").visible());

        // 2. Prompt tab shows Retention Peaks evidence pill and injects peak quote + pacing + SponsorBlock
        inspector.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Prompt, window, cx);
        });
        window.render_frame(cx);
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "prompt-evidence-retention-peaks",
            cx,
        );
        assert!(window.find("prompt-evidence-retention-peaks").visible());
        let prompt = inspector.read(cx).build_current_forensic_prompt(cx);
        assert!(prompt.contains("UI_PEAK_VERBATIM"));
        assert!(prompt.contains("Smoking Gun"));
        assert!(prompt.contains("WPM"));
        assert!(prompt.contains("95.0%"));
        assert!(prompt.contains("$294.80 penalty fee"));

        // 3. Graceful degradation (watch page unavailable / no heatmap, no SponsorBlock) preserves offline pacing
        let degraded_ext = VideoForensicsExt {
            video_id: arc_a.video_id.clone(),
            pacing: pacing_a,
            production_hints: vec![ProductionHintKind::CaseStudyOrDataDeck],
            fetched_at_unix: 1_765_000_500,
            ..VideoForensicsExt::default()
        };
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_forensics_degraded(Some(degraded_ext), "HTTP 429 rate limited", cx);
        });
        inspector.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);

        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-retention-fallback-notice",
            cx,
        );
        assert!(window.find("inspector-retention-fallback-notice").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-pacing-reference-card",
            cx,
        );
        assert!(window.find("inspector-pacing-reference-card").visible());
        assert!(window.try_find("inspector-sponsorblock-strip").is_none());
        let degraded_prompt = inspector.read(cx).build_current_forensic_prompt(cx);
        assert!(!degraded_prompt.contains("Most Replayed Retention Peaks"));
        assert!(!degraded_prompt.contains("SponsorBlock"));
        assert!(degraded_prompt.contains("UI_PEAK_VERBATIM"));
        assert!(degraded_prompt.contains("WPM"));

        // 4. Opening vid_b hydrates cached video_forensics_ext from isolated SQLite with 0 network
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.open_video_detail(Arc::clone(&arc_b), cx);
        });
    });
    assert!(step.is_ok());

    cx.run_until_parked();
    let verify_b = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(
            store.forensics_state,
            outspike::states::ForensicsLoadState::Loaded {
                from_cache: true,
                has_heatmap: false,
            }
        );
        assert_eq!(
            store.active_forensics.as_ref().map(|f| f.video_id.as_str()),
            Some("vid_ret_ui_2")
        );
        assert!(window.find("inspector-retention-fallback-notice").visible());
    });
    assert!(verify_b.is_ok());
}

#[gpui_kit::test]
fn step32_progressive_film_study_strip_crops_storyboard_frame_and_jumps_transcript(
    cx: &mut TestAppContext,
) {
    use gpui_kit::Resource;
    use outspike::core::retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, StoryboardLevel, StoryboardSpec,
        VideoForensicsExt, build_video_forensics_ext, detect_retention_peaks,
    };
    use outspike::storage::{
        db::{save_hot_comments, save_transcript, upsert_video_forensics_ext},
        paths::storyboard_sheet_path_in,
    };
    use outspike::views::InspectorTab;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let vid = "vid_sb_strip_1";
    let mut outlier = (*make_fixture_outlier(
        vid,
        "How We Cut Cloud Costs by 80% With One Architecture Shift",
        "ch_strip_1",
        PACK_INDIE_SAAS,
        8_400,
        340_000,
        38.5,
    ))
    .clone();
    outlier.duration_sec = 400;
    outlier.duration_fmt = "06:40".to_owned();
    outlier.description = "00:00 Hook\n02:00 Cost Breakdown\n04:30 Migration Result".to_owned();
    let outlier = Arc::new(outlier);

    // Seed local 2x2 Storyboard sprite sheet (320x180 -> four 160x90 tiles) so zero network I/O runs
    std::fs::create_dir_all(paths.storyboard_cache_dir())
        .unwrap_or_else(|e| panic!("mkdir storyboard dir failed: {e}"));
    let sheet_path = storyboard_sheet_path_in(&paths.storyboard_cache_dir(), vid, 0)
        .unwrap_or_else(|| panic!("expected valid sheet path"));
    let mut sheet_img = image::RgbImage::new(320, 180);
    for y in 0..180 {
        for x in 0..320 {
            let rgb = match (x >= 160, y >= 90) {
                (false, false) => image::Rgb([30, 90, 220]),
                (true, false) => image::Rgb([240, 120, 30]),
                (false, true) => image::Rgb([14, 165, 233]),
                (true, true) => image::Rgb([140, 60, 210]),
            };
            sheet_img.put_pixel(x, y, rgb);
        }
    }
    sheet_img
        .save_with_format(&sheet_path, image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("save storyboard sheet fixture failed: {e}"));

    {
        let conn = open_db(&paths.sqlite_db_path())
            .unwrap_or_else(|e| panic!("open isolated sqlite failed: {e}"));
        let comments = vec![HotComment {
            comment_id: "c_strip_1".to_owned(),
            author: "devops_lin".to_owned(),
            text: "The diagram at 02:15 made our whole team rethink caching!".to_owned(),
            like_count: 192,
            reply_count: 9,
            published_at: "2026-12-10".to_owned(),
        }];
        let transcript = vec![
            TranscriptSegment::new(0.0, 15.0, "STRIP_HOOK Our AWS bill hit $42,000 a month."),
            TranscriptSegment::new(
                135.0,
                18.0,
                "STRIP_PEAK Moving hot reads to local SQLite dropped latency 12x.",
            ),
            TranscriptSegment::new(
                280.0,
                16.0,
                "STRIP_OUTRO Here is the full migration checklist.",
            ),
        ];
        save_hot_comments(&conn, vid, &comments)
            .unwrap_or_else(|e| panic!("save comments failed: {e}"));
        save_transcript(&conn, vid, &transcript)
            .unwrap_or_else(|e| panic!("save transcript failed: {e}"));

        let buckets: Vec<HeatmapBucket> = (0..20)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * 20.0,
                duration_sec: 20.0,
                intensity: if i == 6 || i == 7 { 0.95 } else { 0.28 },
            })
            .collect();
        let mut ext: VideoForensicsExt = build_video_forensics_ext(
            &outlier,
            &comments,
            &transcript,
            None,
            Vec::new(),
            1_766_000_000,
        );
        ext.heatmap = Some(HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            peak_windows: detect_retention_peaks(&buckets),
            buckets,
        });
        ext.storyboard = Some(StoryboardSpec {
            base_url: "https://example.invalid/sb/$L/$N.jpg".to_owned(),
            levels: vec![StoryboardLevel {
                level_index: 2,
                frame_width: 160,
                frame_height: 90,
                frame_count: 4,
                cols: 2,
                rows: 2,
                interval_ms: 100_000,
                name_template: "M$M".to_owned(),
                sigh: "sig_test".to_owned(),
            }],
        });
        upsert_video_forensics_ext(&conn, &ext)
            .unwrap_or_else(|e| panic!("upsert forensics failed: {e}"));
    }

    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(std::slice::from_ref(&outlier), cx);
            store.open_video_detail(Arc::clone(&outlier), cx);
        });
        window.render_frame(cx);
    });
    assert!(step1.is_ok());

    cx.run_until_parked();

    let step2 = cx.update_window(window.into(), |_, window, cx| {
        let insp = ws.read(cx).inspector_view().clone();
        insp.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);

        assert!(window.find("inspector-film-study-strip").visible());
        assert!(window.find("inspector-storyboard-preview").visible());

        // Click bin 13 (~135s -> 02:15, tile #1 at x=160,y=0): pins preview, crops storyboard tile & jumps script filter
        window.click("film-strip-bin-13", cx);
        window.render_frame(cx);
        assert_eq!(insp.read(cx).active_film_strip_bin(), Some(13));
        assert_eq!(
            insp.read(cx)
                .transcript_filter_state()
                .read(cx)
                .value()
                .as_ref(),
            "02:15"
        );
    });
    assert!(step2.is_ok());

    // Wait for background Storyboard tile crop + BoundedImageCache decode
    cx.run_until_parked();
    let step3 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let insp = ws.read(cx).inspector_view().clone();
        let cropped_path = insp
            .read(cx)
            .strip_preview_frame_path()
            .cloned()
            .unwrap_or_else(|| panic!("expected cropped storyboard tile path"));
        assert!(cropped_path.is_file());
        assert!(window.find("inspector-storyboard-frame-img").visible());
    });
    assert!(step3.is_ok());

    cx.run_until_parked();
    let step4 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let insp = ws.read(cx).inspector_view().clone();
        let cropped_path = insp
            .read(cx)
            .strip_preview_frame_path()
            .cloned()
            .unwrap_or_else(|| panic!("expected cropped path"));
        let sb_cache = insp.read(cx).storyboard_cache().clone();
        let res = Resource::Path(Arc::from(cropped_path));
        let loaded = sb_cache
            .read(cx)
            .get_loaded(&res)
            .unwrap_or_else(|| panic!("expected storyboard tile loaded via BoundedImageCache"));
        assert_eq!(loaded.size(0).width.0, 160);
        assert_eq!(loaded.size(0).height.0, 90);
        // Tile (col=1, row=0) RGB [240, 120, 30] -> BGRA [30, 120, 240, 255]
        let bytes = loaded
            .as_bytes(0)
            .unwrap_or_else(|| panic!("expected decoded BGRA bytes"));
        assert_eq!(&bytes[0..4], &[30, 120, 240, 255]);
    });
    assert!(step4.is_ok());
}

#[gpui_kit::test]
fn regression_script_tab_revisit_hits_session_and_sqlite_negative_cache_without_refetch(
    cx: &mut TestAppContext,
) {
    use outspike::core::retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, VideoForensicsExt, build_video_forensics_ext,
        detect_retention_peaks,
    };
    use outspike::states::{ForensicsLoadState, TranscriptLoadState};
    use outspike::storage::db::{save_transcript, upsert_video_forensics_ext};
    use outspike::views::InspectorTab;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let make_vid = |id: &str, title: &str, mult: f64| {
        let mut v = (*make_fixture_outlier(
            id,
            title,
            &format!("ch_{id}"),
            PACK_INDIE_SAAS,
            5_000,
            220_000,
            mult,
        ))
        .clone();
        v.description = "00:00 Hook\n02:00 Breakdown".to_owned();
        Arc::new(v)
    };

    let vid_a = make_vid(
        "vid_cache_a",
        "Video A: Full Cached Transcript & Heatmap",
        40.0,
    );
    let vid_b = make_vid(
        "vid_cache_b",
        "Video B: Negative-Cached Captionless Upload",
        32.0,
    );
    let vid_c = make_vid(
        "vid_cache_c",
        "Video C: Legacy Forensics-Only Cached Upload",
        24.0,
    );

    let make_curve = || {
        let buckets: Vec<HeatmapBucket> = (0..20)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * 20.0,
                duration_sec: 20.0,
                intensity: if i == 6 { 0.92 } else { 0.25 },
            })
            .collect();
        HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            peak_windows: detect_retention_peaks(&buckets),
            buckets,
        }
    };

    // Seed SQLite for all 3 scenarios:
    // - Video A: non-empty transcript + heatmap
    // - Video B: explicit empty negative-cache transcript (`[]`) + heatmap
    // - Video C: NULL transcript + already-cached `video_forensics_ext`
    {
        let conn =
            open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open sqlite failed: {e}"));

        let segs_a = vec![TranscriptSegment::new(
            0.0,
            12.0,
            "CACHE_A_HOOK Instant session revisit without re-fetch.",
        )];
        save_transcript(&conn, &vid_a.video_id, &segs_a)
            .unwrap_or_else(|e| panic!("save A transcript: {e}"));
        let mut ext_a: VideoForensicsExt =
            build_video_forensics_ext(&vid_a, &[], &segs_a, None, Vec::new(), 1_766_000_000);
        ext_a.heatmap = Some(make_curve());
        upsert_video_forensics_ext(&conn, &ext_a)
            .unwrap_or_else(|e| panic!("save A forensics: {e}"));

        save_transcript(&conn, &vid_b.video_id, &[])
            .unwrap_or_else(|e| panic!("save B negative transcript: {e}"));
        let mut ext_b: VideoForensicsExt =
            build_video_forensics_ext(&vid_b, &[], &[], None, Vec::new(), 1_766_000_000);
        ext_b.heatmap = Some(make_curve());
        upsert_video_forensics_ext(&conn, &ext_b)
            .unwrap_or_else(|e| panic!("save B forensics: {e}"));

        let mut ext_c: VideoForensicsExt =
            build_video_forensics_ext(&vid_c, &[], &[], None, Vec::new(), 1_766_000_000);
        ext_c.heatmap = Some(make_curve());
        upsert_video_forensics_ext(&conn, &ext_c)
            .unwrap_or_else(|e| panic!("save C forensics: {e}"));
    }

    // 1. Seed 3 videos, open A in VideoDetail, and hydrate A from SQLite
    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(
                &[Arc::clone(&vid_a), Arc::clone(&vid_b), Arc::clone(&vid_c)],
                cx,
            );
            store.open_video_detail(Arc::clone(&vid_a), cx);
        });
        let insp = ws.read(cx).inspector_view().clone();
        insp.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);
    });
    assert!(step1.is_ok());
    cx.run_until_parked();

    // Verify A hydrated cleanly from SQLite
    let step2 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(
            store.transcript_state,
            TranscriptLoadState::Loaded { from_cache: true }
        );
        assert_eq!(
            store.forensics_state,
            ForensicsLoadState::Loaded {
                from_cache: true,
                has_heatmap: true,
            }
        );

        // Enable auto_network_fetch to prove neither negative-cached B nor legacy-forensics C
        // triggers a network refetch loop on selection!
        GlobalStore::get(cx).update(cx, |s, cx| {
            s.set_auto_network_fetch(true);
            s.open_video_detail(Arc::clone(&vid_b), cx);
        });
    });
    assert!(step2.is_ok());
    cx.run_until_parked();

    // 2. Verify B hit SQLite negative cache cleanly (Unavailable, NOT Extracting) & kept retention strip visible
    let step3 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let store = cx.global::<GlobalStore>().read(cx);
        assert!(
            matches!(
                store.transcript_state,
                TranscriptLoadState::Unavailable { .. }
            ),
            "negative-cached captionless video B must not re-enter Extracting (got {:?})",
            store.transcript_state
        );
        assert_eq!(
            store.forensics_state,
            ForensicsLoadState::Loaded {
                from_cache: true,
                has_heatmap: true,
            }
        );
        assert!(window.find("inspector-film-study-strip").visible());

        // Open C (legacy forensics cached, NULL transcript) -> must also settle to Unavailable without refetching
        GlobalStore::get(cx).update(cx, |s, cx| {
            s.open_video_detail(Arc::clone(&vid_c), cx);
        });
    });
    assert!(step3.is_ok());
    cx.run_until_parked();

    // 3. Verify C settled cleanly, then switch BACK to A -> SYNCHRONOUS 0ms session cache hit (before run_until_parked!)
    let step4 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert!(matches!(
                store.transcript_state,
                TranscriptLoadState::Unavailable { .. }
            ));
            assert_eq!(
                store.forensics_state,
                ForensicsLoadState::Loaded {
                    from_cache: true,
                    has_heatmap: true,
                }
            );
        }

        // Switch back to A -> MUST be Loaded synchronously with zero NotLoaded/Extracting flash
        GlobalStore::get(cx).update(cx, |s, cx| {
            s.open_video_detail(Arc::clone(&vid_a), cx);
        });
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(
                store.transcript_state,
                TranscriptLoadState::Loaded { from_cache: true },
                "revisiting warm video A must hit session cache synchronously at 0ms"
            );
            assert_eq!(
                store.forensics_state,
                ForensicsLoadState::Loaded {
                    from_cache: true,
                    has_heatmap: true,
                }
            );
        }

        // 4. Verify non-blocking Extracting state still renders retention card + official chapters
        GlobalStore::get(cx).update(cx, |s, cx| {
            s.transcript_state = TranscriptLoadState::Extracting;
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.find("inspector-retention-peaks-card").visible());
        assert!(window.find("inspector-film-study-strip").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-transcript-extracting-card",
            cx,
        );
        assert!(
            window
                .find("inspector-transcript-extracting-card")
                .visible()
        );
    });
    assert!(step4.is_ok());
}
