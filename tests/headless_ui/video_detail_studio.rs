use crate::{GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, scroll_into_view};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ScrollDelta, SharedString, TestAppContext, point, px};
use outspike::core::{
    briefing::STORY_BLUEPRINT_SCHEMA_VERSION,
    i18n::Locale,
    models::{ChannelRecentUpload, HotComment, TranscriptSegment},
    niche_presets::{PACK_INDIE_SAAS, contains_forbidden_emoji},
    retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, VideoForensicsExt, build_video_forensics_ext,
        detect_retention_peaks,
    },
};
use outspike::states::{GlobalStore, NavTarget};
use outspike::storage::db::{
    get_video_study_note, open_db, save_hot_comments, save_transcript, upsert_video_forensics_ext,
};
use outspike::views::{InspectorTab, youtube_url_at_seconds};
use std::sync::Arc;

#[gpui_kit::test]
fn video_detail_studio_preserves_list_scroll_and_delivers_all_six_capabilities(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    // Build 24 outliers so RadarGridView has multiple scrollable virtual rows.
    // Video #0 includes 15 historical uploads, chapters, cleaned external links + shortener noise.
    let mut videos = Vec::with_capacity(24);
    for ix in 0..24_u32 {
        let vid = format!("vid_det_{ix:02}");
        let mut rec = (*make_fixture_outlier(
            &vid,
            &format!("Outlier Studio Case #{ix:02}: How $19/mo Local Tools Beat SaaS"),
            &format!("UC_DET_{ix:02}"),
            PACK_INDIE_SAAS,
            7_500,
            480_000 - (u64::from(ix) * 8_000),
            92.0 - f64::from(ix),
        ))
        .clone();
        if ix == 0 {
            rec.duration_sec = 480;
            rec.duration_fmt = "08:00".to_owned();
            rec.description = concat!(
                "00:00 Opening Hook\n",
                "02:10 Core Benchmark Twist\n",
                "05:40 Migration Blueprint\n\n",
                "Benchmark repo: https://github.com/outspike/studio?utm_source=youtube&utm_medium=desc\n",
                "Duplicate repo UTM: https://github.com/outspike/studio?utm_campaign=footer\n",
                "Editor used: https://www.cursor.com/?ref=yt\n",
                "Self link noise: https://www.youtube.com/watch?v=vid_det_00\n"
            )
            .to_owned();
            rec.recent_uploads = (0..15_u32)
                .rev()
                .map(|slot| {
                    if slot == 14 {
                        ChannelRecentUpload {
                            video_id: vid.clone(),
                            title: rec.title.clone(),
                            views: rec.views,
                            duration_sec: rec.duration_sec,
                            published_at: "2026-12-15".to_owned(),
                        }
                    } else {
                        ChannelRecentUpload {
                            video_id: format!("vid_hist_slot_{slot:02}"),
                            title: format!("Historical Baseline Upload #{slot:02}"),
                            views: 5_100 + u64::from(slot) * 180,
                            duration_sec: 610,
                            published_at: format!("2026-11-{:02}", slot + 1),
                        }
                    }
                })
                .collect();
        } else {
            // Regression fixture: CJK & multi-byte UTF-8 description lines crossing byte offsets 4/7/8
            rec.description = concat!(
                "本期视频完整拆解独立开发变现闭环（纯本地架构，零月费订阅）\n",
                "• 开源代码库：https://github.com/outspike/cjk-fixture?utm_source=youtube\n",
                "— 参考文档 — www.rust-lang.org/\n",
                "日本語の長い説明文テスト（リンクなし）\n"
            )
            .to_owned();
        }
        videos.push(Arc::new(rec));
    }

    // Seed offline SQLite transcript, comments, and Most Replayed curve for vid_det_00 (0 network)
    {
        let conn =
            open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open sqlite failed: {e}"));
        let comments = vec![HotComment {
            comment_id: "c_det_1".to_owned(),
            author: "@rust_founder".to_owned(),
            text: "Replayed 02:14 three times -- can you share the SQLite schema next?".to_owned(),
            like_count: 1_240,
            reply_count: 18,
            published_at: "2026-12-16".to_owned(),
        }];
        let transcript = vec![
            TranscriptSegment::new(
                0.0,
                14.0,
                "DETAIL_HOOK_LINE Every cloud dashboard charged us per seat.",
            ),
            TranscriptSegment::new(
                132.0,
                16.0,
                "DETAIL_TWIST_LINE Switching to local SQLite cut latency from 420ms to 2ms.",
            ),
            TranscriptSegment::new(
                345.0,
                15.0,
                "DETAIL_OUTRO_LINE Clone the benchmark repository linked below.",
            ),
        ];
        save_hot_comments(&conn, "vid_det_00", &comments)
            .unwrap_or_else(|e| panic!("save comments: {e}"));
        save_transcript(&conn, "vid_det_00", &transcript)
            .unwrap_or_else(|e| panic!("save transcript: {e}"));

        let buckets: Vec<HeatmapBucket> = (0..24)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * 20.0,
                duration_sec: 20.0,
                intensity: match i {
                    6 => 0.98,
                    17 => 0.84,
                    1 => 0.76,
                    _ => 0.24,
                },
            })
            .collect();
        let mut ext: VideoForensicsExt = build_video_forensics_ext(
            &videos[0],
            &comments,
            &transcript,
            None,
            Vec::new(),
            1_766_100_000,
        );
        ext.heatmap = Some(HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            peak_windows: detect_retention_peaks(&buckets),
            buckets,
        });
        upsert_video_forensics_ext(&conn, &ext).unwrap_or_else(|e| panic!("save forensics: {e}"));
    }

    assert_eq!(
        youtube_url_at_seconds("vid_det_00", 132),
        "https://www.youtube.com/watch?v=vid_det_00&t=132s"
    );

    // 1. Seed 24 cards, verify card sub-buttons (Compare & Bookmark) stop_propagation in list mode,
    // scroll RadarGridView down, enter VideoDetail, and verify Esc preserves 100% of scroll offset!
    let mut saved_scroll_y = px(0.0);
    let step_scroll_and_return = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&videos, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());

        // Card sub-buttons must NOT enter VideoDetail
        window.click("outlier-cmp-vid_det_01", cx);
        window.click("outlier-bm-vid_det_02", cx);
        window.render_frame(cx);
        assert!(
            !ws.read(cx).is_inspector_open(),
            "clicking Compare/Bookmark sub-buttons on a card must stay in list mode"
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).compare_selected_ids,
            vec!["vid_det_01".to_owned()]
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).saved_bookmarks_count(),
            1
        );

        // Scroll RadarGridView downward so offset.y is non-zero
        window.scroll(
            "outlier-card-vid_det_01",
            ScrollDelta::Pixels(point(px(0.0), px(-320.0))),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);
        saved_scroll_y = ws.read(cx).radar_grid_view().read(cx).scroll_handle().offset().y;
        assert!(
            saved_scroll_y < px(-120.0),
            "expected non-zero downward scroll offset on RadarGridView (got {saved_scroll_y:?})"
        );

        // Click a visible card after scrolling to enter full-width Focused Video Detail Studio
        let visible_target: SharedString = (4..16)
            .map(|i| SharedString::from(format!("outlier-card-vid_det_{i:02}")))
            .find(|sel| window.try_find(sel.clone()).is_some())
            .unwrap_or_else(|| SharedString::from("outlier-card-vid_det_04"));
        window.click(visible_target.clone(), cx);
        window.render_frame(cx);

        assert!(ws.read(cx).is_inspector_open());
        assert!(window.find("video-detail-page").visible());
        assert!(window.try_find("btn-scout-active-pack").is_none());
        assert!(window.try_find("center-radar-pane").is_none());

        // Toggle + Compare directly from Detail Topbar
        window.click("btn-detail-toggle-compare", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .compare_selected_ids
                .len(),
            2
        );

        // Press Esc to return to list mode -> scroll offset & compare state MUST be 100% preserved!
        window.press("escape", cx);
        window.render_frame(cx);
        window.render_frame(cx);

        assert!(!ws.read(cx).is_inspector_open());
        assert!(window.find("btn-scout-active-pack").visible());
        assert!(window.find("center-radar-pane").visible());
        assert!(window.find("compare-action-bar").visible());
        let restored_y = ws.read(cx).radar_grid_view().read(cx).scroll_handle().offset().y;
        assert!(
            (restored_y - saved_scroll_y).abs() <= px(0.5),
            "returning from VideoDetail must preserve exact list scroll offset (before={saved_scroll_y:?}, after={restored_y:?})"
        );

        // Regression: repeatedly enter detail -> back -> re-enter same CJK multi-byte card -> back
        window.click(visible_target.clone(), cx);
        window.render_frame(cx);
        assert!(ws.read(cx).is_inspector_open());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "btn-copy-desc-ref-0",
            cx,
        );
        assert!(window.find("inspector-description-refs-card").visible());
        assert!(window.find("desc-ref-item-0").visible());

        window.click("btn-detail-back", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());

        window.click(visible_target, cx);
        window.render_frame(cx);
        assert!(ws.read(cx).is_inspector_open());

        window.click("btn-detail-back", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());
        let restored_again_y = ws.read(cx).radar_grid_view().read(cx).scroll_handle().offset().y;
        assert!((restored_again_y - saved_scroll_y).abs() <= px(0.5));
    });
    assert!(step_scroll_and_return.is_ok());

    // 2. Open vid_det_00 in VideoDetail and verify focus-safe shortcuts (1..4, J/K, input typing guard, Cmd+[ / Ctrl+[)
    let step_shortcuts = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.open_video_detail(Arc::clone(&videos[0]), cx);
        });
        window.render_frame(cx);
    });
    assert!(step_shortcuts.is_ok());
    cx.run_until_parked();

    let verify_shortcuts = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let insp = ws.read(cx).inspector_view().clone();
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).detail_batch_position(),
            (1, 24)
        );

        // Number keys 1..4 switch wide tabs cleanly
        window.press("2", cx);
        window.render_frame(cx);
        assert_eq!(insp.read(cx).active_tab(), InspectorTab::HotComments);
        window.press("3", cx);
        window.render_frame(cx);
        assert_eq!(insp.read(cx).active_tab(), InspectorTab::Script);
        window.press("4", cx);
        window.render_frame(cx);
        assert_eq!(insp.read(cx).active_tab(), InspectorTab::Prompt);
        window.press("1", cx);
        window.render_frame(cx);
        assert_eq!(insp.read(cx).active_tab(), InspectorTab::Math);

        // J / K keys & Prev / Next buttons step through current batch
        window.press("j", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).detail_batch_position(),
            (2, 24)
        );
        window.press("k", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).detail_batch_position(),
            (1, 24)
        );
        window.click("btn-detail-next", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).detail_batch_position(),
            (2, 24)
        );
        window.click("btn-detail-prev", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).detail_batch_position(),
            (1, 24)
        );

        // Focus-safe guard: typing "2j" inside tag input must NOT switch tabs or step videos!
        window.click("inspector-study-tag-input", cx);
        window.input("2j", cx);
        window.render_frame(cx);
        assert_eq!(insp.read(cx).active_tab(), InspectorTab::Math);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).detail_batch_position(),
            (1, 24)
        );
        let tag_state = insp.read(cx).tag_input_state().clone();
        tag_state.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        window.click("video-detail-topbar", cx);
        window.render_frame(cx);
    });
    assert!(verify_shortcuts.is_ok());

    // Verify Cmd+[ / Ctrl+[ (`CloseVideoDetail` global action) returns to list and preserves scroll offset
    let back_shortcut = if cfg!(target_os = "macos") {
        "cmd-["
    } else {
        "ctrl-["
    };
    let press_cmd_bracket = cx.update_window(window.into(), |_, window, cx| {
        window.press(back_shortcut, cx);
    });
    assert!(press_cmd_bracket.is_ok());
    cx.run_until_parked();

    let reopen_vid0 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());
        let restored_y = ws
            .read(cx)
            .radar_grid_view()
            .read(cx)
            .scroll_handle()
            .offset()
            .y;
        assert!((restored_y - saved_scroll_y).abs() <= px(0.5));

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.open_video_detail(Arc::clone(&videos[0]), cx);
        });
        window.render_frame(cx);
    });
    assert!(reopen_vid0.is_ok());
    cx.run_until_parked();

    // 3. Capability #4 (Multi-line notes + #tags CRUD + Prompt injection) & Capability #1 (Cleaned Description Refs + Raw Desc toggle)
    let step_notes_tags_and_refs = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let insp = ws.read(cx).inspector_view().clone();

        // Multi-line note + custom #tags
        let note_state = insp.read(cx).study_note_input_state().clone();
        note_state.update(cx, |s, cx| {
            s.set_value(
                "Line 1: Contrast per-seat cloud tax\nLine 2: Show 2ms SQLite benchmark",
                window,
                cx,
            );
        });
        window.click("btn-save-study-note", cx);
        window.render_frame(cx);

        let tag_state = insp.read(cx).tag_input_state().clone();
        for tag in ["saas-pricing", "temp-tag"] {
            tag_state.update(cx, |s, cx| {
                s.set_value(tag, window, cx);
            });
            window.click("btn-add-study-tag", cx);
            window.render_frame(cx);
        }
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .study_note_for("vid_det_00")
                .map(|n| n.tags.as_slice()),
            Some(&["saas-pricing".to_owned(), "temp-tag".to_owned()][..])
        );

        // Remove temp-tag via inline `x` button
        window.click("rm-study-note-tag-temp_tag_1", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .study_note_for("vid_det_00")
                .map(|n| n.tags.as_slice()),
            Some(&["saas-pricing".to_owned()][..])
        );

        let prompt = insp.read(cx).build_current_forensic_prompt(cx);
        assert!(prompt.contains("Line 2: Show 2ms SQLite benchmark"));
        assert!(prompt.contains("#saas-pricing"));

        // Capability #1: Cleaned description links (github.com + cursor.com kept, UTM stripped, self/social noise dropped)
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "btn-copy-desc-ref-0",
            cx,
        );
        assert!(window.find("inspector-description-refs-card").visible());
        assert!(window.find("desc-ref-item-0").visible());
        assert!(window.find("desc-ref-item-1").visible());
        assert!(window.try_find("desc-ref-item-2").is_none());

        window.click("btn-copy-desc-ref-0", cx);
        window.render_frame(cx);
        let copied_ref = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected copied description reference link"));
        assert_eq!(copied_ref, "https://github.com/outspike/studio");

        assert!(!insp.read(cx).is_raw_description_open());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "btn-toggle-raw-description",
            cx,
        );
        window.click("btn-toggle-raw-description", cx);
        window.render_frame(cx);
        assert!(insp.read(cx).is_raw_description_open());
        assert!(window.find("inspector-raw-description-box").visible());
        window.click("btn-toggle-raw-description", cx);
        window.render_frame(cx);
        assert!(!insp.read(cx).is_raw_description_open());
    });
    assert!(step_notes_tags_and_refs.is_ok());

    // 4. Capabilities #2a, #2b, #3a, #3b, #5 (StoryBlueprint sidebar, Copy .md, ?t= jumps, per-line + Clip -> Clipped (N) drawer)
    let step_blueprint_and_clips = cx.update_window(window.into(), |_, window, cx| {
        let insp = ws.read(cx).inspector_view().clone();
        insp.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);

        // ?t= jump controls on Film-Study Strip & Top 3 Peaks Trio
        assert!(window.find("btn-strip-open-yt-ts").visible());
        assert!(window.find("inspector-peaks-trio").visible());
        assert!(window.find("btn-peak-yt-0").visible());

        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-story-blueprint-box",
            cx,
        );
        assert!(window.find("inspector-story-blueprint-box").visible());
        assert!(window.find("blueprint-act-card-0").visible());
        assert!(window.find("blueprint-act-card-1").visible());
        assert!(window.find("btn-hook-open-yt").visible());

        // Clicking Act #2 ([02:10] Core Benchmark Twist) filters transcript to 02:10 window
        window.click("blueprint-act-card-1", cx);
        window.render_frame(cx);
        assert_eq!(
            insp.read(cx)
                .transcript_filter_state()
                .read(cx)
                .value()
                .as_ref(),
            "02:10"
        );
        window.click("btn-clear-transcript-filter", cx);
        window.render_frame(cx);
        assert_eq!(
            insp.read(cx)
                .transcript_filter_state()
                .read(cx)
                .value()
                .as_ref(),
            ""
        );

        // 1-click Copy StoryBlueprint (.md)
        window.click("btn-script-copy-blueprint", cx);
    });
    assert!(step_blueprint_and_clips.is_ok());
    cx.run_until_parked();

    let step_line_clip_and_drawer = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let bp_md = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected StoryBlueprint Markdown on clipboard"));
        assert!(bp_md.contains(STORY_BLUEPRINT_SCHEMA_VERSION));
        assert!(bp_md.contains("Core Benchmark Twist"));
        assert!(!contains_forbidden_emoji(&bp_md));

        // Capability #3b: Per-line ?t= and + Clip on transcript line
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "full-seg-vid_det_00-1-clip",
            cx,
        );
        assert!(window.find("full-seg-vid_det_00-1-yt").visible());
        window.click("full-seg-vid_det_00-1-clip", cx);
        window.render_frame(cx);
        assert!(window.find("swipe-dlg-save").visible());
        window.click("swipe-dlg-save", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).swipe_atoms_count(), 1);

        // Capability #3a: Hero `Clipped (1)` echo drawer opens & allows inline removal
        let insp = ws.read(cx).inspector_view().clone();
        insp.read(cx)
            .scroll_handle()
            .set_offset(point(px(0.0), px(0.0)));
        window.render_frame(cx);
        window.click("btn-toggle-clipped-drawer", cx);
        window.render_frame(cx);
        assert!(insp.read(cx).is_clipped_drawer_open());
        assert!(window.find("inspector-clipped-atoms-drawer").visible());

        let atom_id = cx
            .global::<GlobalStore>()
            .read(cx)
            .swipe_atoms
            .iter()
            .find(|a| a.source_video_id.as_deref() == Some("vid_det_00"))
            .unwrap_or_else(|| panic!("expected clipped atom for vid_det_00"))
            .id
            .clone();
        let rm_sel = SharedString::from(format!("btn-remove-clipped-{atom_id}"));
        window.click(rm_sel, cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).swipe_atoms_count(), 0);
    });
    assert!(step_line_clip_and_drawer.is_ok());

    // 5. Tab 4 Prompt Studio StoryBlueprint & Desc Refs pills + Capability #6d clickable historical upload bar + 5-locale hot-switch
    let step_prompt_upload_bar_and_locales = cx.update_window(window.into(), |_, window, cx| {
        let insp = ws.read(cx).inspector_view().clone();
        insp.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Prompt, window, cx);
        });
        window.render_frame(cx);
        assert!(window.find("inspector-prompt-split").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "btn-prompt-copy-blueprint",
            cx,
        );
        assert!(window.find("prompt-evidence-story-blueprint").visible());
        assert!(window.find("prompt-evidence-desc-refs").visible());
        assert!(window.find("btn-prompt-copy-blueprint").visible());

        // Capability #6d: Switch to Tab 1 and click historical upload bar #1 (`upload-bar-slot-0`)
        insp.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Math, window, cx);
        });
        window.render_frame(cx);
        scroll_into_view(window, "inspector-tab-scroll-body", "upload-bar-slot-0", cx);
        window.click("upload-bar-slot-0", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("vid_hist_slot_00")
        );

        // Hot-switch across all 5 locales inside VideoDetail without layout crash
        for loc in Locale::ALL {
            GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(loc, cx));
            window.render_frame(cx);
            assert!(window.find("video-detail-topbar").visible());
            assert!(window.find("inspector-tabs").visible());
        }
        GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(Locale::En, cx));

        // Navigate to SavedBookmarks and filter by `#saas-pricing` tag!
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::SavedBookmarks, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );
        window.click("topbar-quick-search", cx);
        window.input("#saas-pricing", cx);
    });
    assert!(step_prompt_upload_bar_and_locales.is_ok());

    let verify_tag_filter = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value(),
            Some("#saas-pricing")
        );
        let vis = &cx.global::<GlobalStore>().read(cx).visible_outliers;
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].video_id, "vid_det_00");
    });
    assert!(verify_tag_filter.is_ok());

    cx.run_until_parked();
    let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
    let persisted_note = get_video_study_note(&conn, "vid_det_00")
        .unwrap_or_else(|e| panic!("query study note: {e}"))
        .unwrap_or_else(|| panic!("expected persisted study note for vid_det_00"));
    assert_eq!(persisted_note.tags, vec!["saas-pricing".to_owned()]);
}
