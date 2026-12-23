use crate::{GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, scroll_into_view};
use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use outspike::core::models::{HotComment, TranscriptSegment};
use outspike::core::niche_presets::PACK_INDIE_SAAS;
use outspike::states::GlobalStore;
use outspike::storage::db::open_db;
use outspike::views::InspectorTab;
use std::sync::Arc;

#[gpui_kit::test]
fn step23_multi_video_compare_checkbox_action_bar_clipboard_and_zero_quota_export_work(
    cx: &mut TestAppContext,
) {
    use outspike::core::{
        briefing::{MAX_COMPARE_VIDEOS, TopicComparisonBrief},
        niche_presets::contains_forbidden_emoji,
        retention::{
            HeatmapBucket, HeatmapCurve, HeatmapSource, VideoForensicsExt,
            build_video_forensics_ext, detect_retention_peaks,
        },
    };
    use outspike::storage::db::{
        read_today_pt_quota, save_hot_comments, save_transcript, upsert_video_forensics_ext,
    };

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let mut videos = Vec::new();
    for idx in 1..=6_u32 {
        let vid = format!("vid_cmp_ui_{idx}");
        let rank_desc = 7 - idx;
        let mut base = (*make_fixture_outlier(
            &vid,
            &format!("How Boring SaaS Tool #{idx} Makes ${}K/Month", idx * 12),
            &format!("ch_cmp_{idx}"),
            PACK_INDIE_SAAS,
            4_000 + u64::from(idx) * 1_000,
            180_000 + u64::from(rank_desc) * 25_000,
            24.0 + f64::from(rank_desc) * 6.0,
        ))
        .clone();
        base.description =
            "00:00 Hook & Result\n01:20 Core Problem\n05:10 Revenue Breakdown\n11:00 Takeaway"
                .to_owned();
        videos.push(Arc::new(base));
    }

    // Persist cached transcript, hot comments, and Most Replayed peaks in SQLite for video #1 and #2
    {
        let conn = open_db(&paths.sqlite_db_path())
            .unwrap_or_else(|e| panic!("open isolated sqlite failed: {e}"));
        let comments = vec![HotComment {
            comment_id: "c_cmp_1".to_owned(),
            author: "maker_z".to_owned(),
            text: "Can you make a follow up video on Stripe pricing churn at 05:15?".to_owned(),
            like_count: 245,
            reply_count: 10,
            published_at: "2026-12-10".to_owned(),
        }];
        let transcript = vec![
            TranscriptSegment::new(
                0.0,
                14.0,
                "COMPARE_HOOK_LINE This boring invoice tool made $12K last month with zero ads.",
            ),
            TranscriptSegment::new(
                312.0,
                16.0,
                "COMPARE_PEAK_LINE Annual billing lifted net retention by 38 percent.",
            ),
        ];
        save_hot_comments(&conn, &videos[0].video_id, &comments)
            .unwrap_or_else(|e| panic!("save comments failed: {e}"));
        save_transcript(&conn, &videos[0].video_id, &transcript)
            .unwrap_or_else(|e| panic!("save transcript failed: {e}"));

        let step = f64::from(videos[0].duration_sec) / 20.0;
        let buckets: Vec<HeatmapBucket> = (0..20)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * step,
                duration_sec: step,
                intensity: if i == 7 { 0.96 } else { 0.25 },
            })
            .collect();
        let mut ext: VideoForensicsExt = build_video_forensics_ext(
            &videos[0],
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
        upsert_video_forensics_ext(&conn, &ext)
            .unwrap_or_else(|e| panic!("save forensics failed: {e}"));
    }

    // 1. Seed 6 videos, check 16:9 card bounds stay intact, and toggle 1st video without hijacking Inspector selection
    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&videos, cx);
        });
        window.render_frame(cx);

        assert!(window.try_find("compare-action-bar").is_none());
        let initial_selected = cx
            .global::<GlobalStore>()
            .read(cx)
            .selected_video
            .as_ref()
            .map(|v| v.video_id.clone());

        // Verify 16:9 cover stage bounds remain proportional before & after adding compare checkbox
        let stage_bounds = window.find("outlier-thumb-stage-vid_cmp_ui_1").bounds();
        let ratio = stage_bounds.size.width.as_f32() / stage_bounds.size.height.as_f32().max(1.0);
        assert!(
            (ratio - (16.0 / 9.0)).abs() < 0.05,
            "card cover must remain 16:9 (got ratio {ratio})"
        );

        // Toggle compare on 2nd video via card overlay checkbox; inspector selection must stay on 1st video
        window.click("outlier-cmp-vid_cmp_ui_2", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.clone()),
            initial_selected,
            "clicking compare checkbox must not hijack inspector selection"
        );
        assert!(window.find("compare-action-bar").visible());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).compare_selected_count(),
            1
        );

        // Add videos #1, #3, #4, #5 -> reaches max cap 5, then #6 must be rejected cleanly
        window.click("outlier-cmp-vid_cmp_ui_1", cx);
        GlobalStore::get(cx).update(cx, |store, cx| {
            assert!(store.toggle_compare_video("vid_cmp_ui_3", cx));
            assert!(store.toggle_compare_video("vid_cmp_ui_4", cx));
            assert!(store.toggle_compare_video("vid_cmp_ui_5", cx));
            assert!(!store.toggle_compare_video("vid_cmp_ui_6", cx));
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).compare_selected_count(),
            MAX_COMPARE_VIDEOS
        );

        // Verify clicking chip removes video #5 -> 4 selected
        window.click("compare-chip-vid_cmp_ui_5", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).compare_selected_count(),
            4
        );

        // Trigger Copy Markdown Brief
        window.click("btn-compare-copy-md", cx);
    });
    assert!(step1.is_ok());

    cx.run_until_parked();
    let step2 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let copied_md = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected Markdown brief on clipboard"));
        assert!(copied_md.contains("vid_cmp_ui_1"));
        assert!(copied_md.contains("COMPARE_HOOK_LINE"));
        assert!(copied_md.contains("COMPARE_PEAK_LINE"));
        assert!(copied_md.contains("Stripe pricing churn"));
        assert!(!contains_forbidden_emoji(&copied_md));

        // Trigger Copy AI Differentiation Prompt
        window.click("btn-compare-copy-ai", cx);
    });
    assert!(step2.is_ok());

    cx.run_until_parked();
    let step3 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let copied_ai = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected AI prompt on clipboard"));
        assert!(copied_ai.contains("Required Differentiation Deliverables"));
        assert!(copied_ai.contains("COMPARE_HOOK_LINE"));
        assert!(!contains_forbidden_emoji(&copied_ai));

        // Trigger Export .md and Export .json into isolated downloads_dir
        window.click("btn-compare-export-md", cx);
    });
    assert!(step3.is_ok());

    cx.run_until_parked();
    let md_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_compare_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected .md compare export path"));
    assert!(md_path.is_file());
    assert_eq!(md_path.extension().and_then(|s| s.to_str()), Some("md"));
    let md_disk = std::fs::read_to_string(&md_path)
        .unwrap_or_else(|e| panic!("failed reading exported .md: {e}"));
    assert!(md_disk.contains("vid_cmp_ui_2"));
    assert!(!contains_forbidden_emoji(&md_disk));

    let step4 = cx.update_window(window.into(), |_, window, cx| {
        window.click("btn-compare-export-json", cx);
    });
    assert!(step4.is_ok());

    cx.run_until_parked();
    let json_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_compare_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected .json compare export path"));
    assert!(json_path.is_file());
    assert_eq!(json_path.extension().and_then(|s| s.to_str()), Some("json"));
    let json_disk = std::fs::read_to_string(&json_path)
        .unwrap_or_else(|e| panic!("failed reading exported .json: {e}"));
    let parsed_brief: TopicComparisonBrief = serde_json::from_str(&json_disk)
        .unwrap_or_else(|e| panic!("exported compare JSON invalid: {e}"));
    assert_eq!(parsed_brief.platform, "youtube");
    assert_eq!(parsed_brief.video_count, 4);
    assert_eq!(parsed_brief.summary.videos_with_transcript, 1);
    assert_eq!(parsed_brief.summary.videos_with_comments, 1);
    assert_eq!(parsed_brief.summary.videos_with_heatmap, 1);

    // Zero API quota spent across all compare brief operations
    let conn = open_db(&paths.sqlite_db_path())
        .unwrap_or_else(|e| panic!("open sqlite quota check failed: {e}"));
    let quota = read_today_pt_quota(&conn).unwrap_or_else(|e| panic!("quota query failed: {e}"));
    assert_eq!(quota.used_units, 0);

    // Clear selection dismisses compare action bar cleanly
    let step5 = cx.update_window(window.into(), |_, window, cx| {
        let _ = ws.read(cx).is_inspector_open();
        window.click("btn-compare-clear", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).compare_selected_count(),
            0
        );
        assert!(window.try_find("compare-action-bar").is_none());
    });
    assert!(step5.is_ok());
}

#[gpui_kit::test]
fn step43_source_dossier_copy_and_export_in_inspector_and_compare_bar_work(
    cx: &mut TestAppContext,
) {
    use outspike::core::dossier::{DossierScope, SOURCE_DOSSIER_SCHEMA_VERSION, SourceDossier};
    use outspike::core::niche_presets::contains_forbidden_emoji;
    use outspike::core::retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, VideoForensicsExt, build_video_forensics_ext,
        detect_retention_peaks,
    };
    use outspike::storage::db::{
        read_today_pt_quota, save_hot_comments, save_transcript, upsert_video_forensics_ext,
    };

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (temp_dir, paths, window, ws) = mount_isolated_workspace(cx);
    let _keep = temp_dir;

    let mut v1 = (*make_fixture_outlier(
        "vid_dos_ui_1",
        "Local AI Coding Agent Benchmark (Zero Cloud)",
        "UC_dos_1",
        "tech_ai",
        8_400,
        240_000,
        24.0,
    ))
    .clone();
    v1.age_hours = 18.0;
    v1.age_days = 0.75;
    v1.views_per_hour = 13_333;
    v1.views_per_day = 320_000;
    v1.description = "\
00:00 Hook & Totals
03:00 Architecture Breakdown
08:00 Final Cost Math

Tools mentioned:
- Cursor IDE: https://www.cursor.com/?utm_source=youtube&ref=desc
- Source Repo: https://github.com/outspike/agent-bench?ref=main&utm_medium=video
"
    .to_owned();

    let mut v2 = (*make_fixture_outlier(
        "vid_dos_ui_2",
        "Real Monthly Cost of Cursor AI Agents",
        "UC_dos_2",
        "tech_ai",
        5_200,
        180_000,
        18.0,
    ))
    .clone();
    v2.age_hours = 30.0;
    v2.age_days = 1.25;
    v2.views_per_hour = 6_000;
    v2.views_per_day = 144_000;
    v2.description = "\
00:00 Intro
04:00 Pricing Audit

Links:
- Cursor: https://cursor.com/
- Billing: https://stripe.com/pricing
"
    .to_owned();

    let videos = vec![Arc::new(v1.clone()), Arc::new(v2.clone())];

    {
        let conn = open_db(&paths.sqlite_db_path())
            .unwrap_or_else(|e| panic!("open isolated sqlite failed: {e}"));
        let c1 = vec![HotComment {
            comment_id: "c_dos_1".to_owned(),
            author: "rust_dev".to_owned(),
            text: "How do you manage token pricing and context limits at 03:05?".to_owned(),
            like_count: 220,
            reply_count: 9,
            published_at: "2026-12-22".to_owned(),
        }];
        let c2 = vec![HotComment {
            comment_id: "c_dos_2".to_owned(),
            author: "ops_dev".to_owned(),
            text: "You forgot to measure real token pricing on monorepos.".to_owned(),
            like_count: 160,
            reply_count: 6,
            published_at: "2026-12-22".to_owned(),
        }];
        let t1 = vec![
            TranscriptSegment::new(
                0.0,
                12.0,
                "DOSSIER_HOOK_LINE Exact 30-day benchmark numbers.",
            ),
            TranscriptSegment::new(
                185.0,
                14.0,
                "DOSSIER_PEAK_LINE Local SQLite WAL cut latency by 70 percent.",
            ),
            TranscriptSegment::new(
                490.0,
                12.0,
                "DOSSIER_END_LINE Monthly bill dropped from $1,200 to $19.",
            ),
        ];
        save_hot_comments(&conn, &v1.video_id, &c1)
            .unwrap_or_else(|e| panic!("save c1 failed: {e}"));
        save_hot_comments(&conn, &v2.video_id, &c2)
            .unwrap_or_else(|e| panic!("save c2 failed: {e}"));
        save_transcript(&conn, &v1.video_id, &t1).unwrap_or_else(|e| panic!("save t1 failed: {e}"));

        let buckets: Vec<HeatmapBucket> = (0..12)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * 60.0,
                duration_sec: 60.0,
                intensity: if i == 3 { 0.96 } else { 0.20 },
            })
            .collect();
        let mut ext: VideoForensicsExt =
            build_video_forensics_ext(&v1, &c1, &t1, None, Vec::new(), 1_766_400_000);
        ext.heatmap = Some(HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            peak_windows: detect_retention_peaks(&buckets),
            buckets,
        });
        upsert_video_forensics_ext(&conn, &ext)
            .unwrap_or_else(|e| panic!("save forensics failed: {e}"));
    }

    // 1. Seed outliers and hydrate cached materials/forensics from isolated SQLite
    let seed_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&videos, cx);
        });
        window.render_frame(cx);
    });
    assert!(seed_step.is_ok());
    cx.run_until_parked();

    // 1b. Open VideoDetail and verify Detail Topbar Dossier menu + Prompt tab Dossier strip
    let step1 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("outlier-card-vid_dos_ui_1", cx);
        window.render_frame(cx);
        assert!(window.find("btn-insp-dossier-menu").visible());
        assert!(window.find("insp-open-yt").visible());
        assert!(window.find("btn-insp-clip-atom").visible());

        // Switch to Prompt tab and scroll all 4 Dossier buttons cleanly into view
        let inspector = ws.read(cx).inspector_view().clone();
        inspector.update(cx, |view, cx| {
            view.switch_tab(InspectorTab::Prompt, window, cx);
        });
        window.render_frame(cx);
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "btn-insp-dossier-copy-md",
            cx,
        );
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "btn-insp-dossier-export-json",
            cx,
        );
        assert!(window.find("inspector-source-dossier-strip").visible());
        assert!(window.find("btn-copy-forensic-prompt").visible());

        window.click("btn-insp-dossier-copy-md", cx);
    });
    assert!(step1.is_ok());

    cx.run_until_parked();
    let step2 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let copied_md = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected single Source Dossier Markdown on clipboard"));
        assert!(copied_md.contains(SOURCE_DOSSIER_SCHEMA_VERSION));
        assert!(copied_md.contains("https://github.com/outspike/agent-bench?ref=main"));
        assert!(copied_md.contains("https://www.cursor.com"));
        assert!(copied_md.contains("DOSSIER_PEAK_LINE"));
        assert!(copied_md.contains("DOSSIER_END_LINE"));
        assert!(!contains_forbidden_emoji(&copied_md));

        window.click("btn-insp-dossier-copy-json", cx);
    });
    assert!(step2.is_ok());

    cx.run_until_parked();
    let step3 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let copied_json = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected single Source Dossier JSON on clipboard"));
        let parsed: SourceDossier = serde_json::from_str(&copied_json)
            .unwrap_or_else(|e| panic!("inspector Source Dossier JSON invalid: {e}"));
        assert_eq!(parsed.scope, DossierScope::Single);
        assert_eq!(parsed.video_count, 1);
        assert_eq!(parsed.sources[0].metrics.views_per_hour, 13_333);
        assert_eq!(parsed.sources[0].description_references.len(), 2);

        window.click("btn-insp-dossier-export-md", cx);
    });
    assert!(step3.is_ok());

    cx.run_until_parked();
    let single_md_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_dossier_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected single dossier .md export path"));
    assert!(single_md_path.is_file());
    assert_eq!(
        single_md_path.extension().and_then(|s| s.to_str()),
        Some("md")
    );

    let step4 = cx.update_window(window.into(), |_, window, cx| {
        window.click("btn-insp-dossier-export-json", cx);
    });
    assert!(step4.is_ok());

    cx.run_until_parked();
    let single_json_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_dossier_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected single dossier .json export path"));
    assert!(single_json_path.is_file());
    assert_eq!(
        single_json_path.extension().and_then(|s| s.to_str()),
        Some("json")
    );
    let single_json_disk = std::fs::read_to_string(&single_json_path)
        .unwrap_or_else(|e| panic!("failed reading single dossier json: {e}"));
    let parsed_single_disk: SourceDossier = serde_json::from_str(&single_json_disk)
        .unwrap_or_else(|e| panic!("exported single dossier json invalid: {e}"));
    assert_eq!(parsed_single_disk.scope, DossierScope::Single);

    // 2. Return to list and check 2 videos on the center grid -> verify Compare Action Bar keeps existing buttons + Cross-Source Dossier row
    let step5 = cx.update_window(window.into(), |_, window, cx| {
        window.click("btn-detail-back", cx);
        window.render_frame(cx);
        window.click("outlier-cmp-vid_dos_ui_1", cx);
        window.click("outlier-cmp-vid_dos_ui_2", cx);
        window.render_frame(cx);

        assert!(window.find("compare-action-bar").visible());
        assert!(window.find("compare-dossier-row").visible());
        assert!(window.find("btn-compare-copy-ai").visible());
        assert!(window.find("btn-compare-copy-md").visible());
        assert!(window.find("btn-compare-export-md").visible());
        assert!(window.find("btn-compare-export-json").visible());

        window.click("btn-compare-dossier-copy-md", cx);
    });
    assert!(step5.is_ok());

    cx.run_until_parked();
    let step6 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let multi_md = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected multi Source Dossier Markdown on clipboard"));
        assert!(multi_md.contains("Cross-Source Dossier (2 Videos)"));
        assert!(multi_md.contains("cursor.com"));
        assert!(multi_md.contains("vid_dos_ui_1"));
        assert!(multi_md.contains("vid_dos_ui_2"));
        assert!(!contains_forbidden_emoji(&multi_md));

        window.click("btn-compare-dossier-copy-json", cx);
    });
    assert!(step6.is_ok());

    cx.run_until_parked();
    let step7 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let multi_json = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_else(|| panic!("expected multi Source Dossier JSON on clipboard"));
        let parsed: SourceDossier = serde_json::from_str(&multi_json)
            .unwrap_or_else(|e| panic!("multi Source Dossier JSON invalid: {e}"));
        assert_eq!(parsed.scope, DossierScope::MultiSource);
        assert_eq!(parsed.video_count, 2);
        let syn = parsed
            .cross_source_synthesis
            .as_ref()
            .unwrap_or_else(|| panic!("expected cross_source_synthesis"));
        assert_eq!(syn.shared_references.len(), 1);
        assert_eq!(syn.shared_references[0].domain, "cursor.com");

        window.click("btn-compare-dossier-export-md", cx);
    });
    assert!(step7.is_ok());

    cx.run_until_parked();
    let multi_md_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_dossier_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected multi dossier .md export path"));
    assert!(multi_md_path.is_file());
    assert_eq!(
        multi_md_path.extension().and_then(|s| s.to_str()),
        Some("md")
    );

    let step8 = cx.update_window(window.into(), |_, window, cx| {
        window.click("btn-compare-dossier-export-json", cx);
    });
    assert!(step8.is_ok());

    cx.run_until_parked();
    let multi_json_path = cx
        .update(|cx| {
            cx.global::<GlobalStore>()
                .read(cx)
                .last_dossier_export_path
                .clone()
        })
        .unwrap_or_else(|| panic!("expected multi dossier .json export path"));
    assert!(multi_json_path.is_file());
    assert_eq!(
        multi_json_path.extension().and_then(|s| s.to_str()),
        Some("json")
    );
    let multi_json_disk = std::fs::read_to_string(&multi_json_path)
        .unwrap_or_else(|e| panic!("failed reading multi dossier json: {e}"));
    let parsed_multi_disk: SourceDossier = serde_json::from_str(&multi_json_disk)
        .unwrap_or_else(|e| panic!("exported multi dossier json invalid: {e}"));
    assert_eq!(parsed_multi_disk.scope, DossierScope::MultiSource);
    assert_eq!(parsed_multi_disk.video_count, 2);

    // Zero API quota spent across all single & multi Source Dossier operations
    let conn = open_db(&paths.sqlite_db_path())
        .unwrap_or_else(|e| panic!("open sqlite quota check failed: {e}"));
    let quota = read_today_pt_quota(&conn).unwrap_or_else(|e| panic!("quota query failed: {e}"));
    assert_eq!(quota.used_units, 0);
}
