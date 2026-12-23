use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace, write_4x3_bmp_fixture,
};
use gpui_kit::AppContext as _;
use gpui_kit::component::{Theme, WindowExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Focusable as _, Hsla, ScrollDelta, TestAppContext, point, px, rgb};
use outspike::components::resolve_youtube_channel_url;
use outspike::core::export::{CSV_UTF8_BOM, ExportFormat, OutlierExportRow};
use outspike::core::models::{FilterSpec, HotComment, NichePack, SortBy, TranscriptSegment};
use outspike::core::niche_presets::{PACK_BIZ_FINANCE, PACK_INDIE_SAAS, PACK_PETS_ANIMALS};
use outspike::dialogs::open_pack_editor_dialog_with_handle;
use outspike::states::{AppStore, GlobalStore, NavTarget, PackScope};
use outspike::storage::db::{get_niche_pack, list_niche_packs, open_db};
use outspike::theme::OutspikePalette;
use outspike::views::InspectorTab;
use std::sync::Arc;

#[gpui_kit::test]
fn filter_bar_recomputes_snapshots_and_exports_json_and_csv_to_downloads(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);

    let v1 = make_fixture_outlier(
        "vid_alpha_1",
        "Adobe Charged Him to Cancel. So He Rebuilt Adobe.",
        "ch_alpha",
        PACK_BIZ_FINANCE,
        12_000,
        1_890_000,
        246.7,
    );
    let v2 = make_fixture_outlier(
        "vid_alpha_2",
        "Why Creative Cloud Loses Indie Designers",
        "ch_alpha",
        PACK_BIZ_FINANCE,
        12_000,
        210_000,
        27.4,
    );
    let v3 = make_fixture_outlier(
        "vid_beta_1",
        "How I Built a $40K/Mo Micro-SaaS Solo",
        "ch_beta",
        PACK_INDIE_SAAS,
        3_800,
        190_000,
        38.0,
    );
    let v4 = make_fixture_outlier(
        "vid_pets_1",
        "Cat Behavior Explained by a Vet",
        "ch_vet",
        PACK_PETS_ANIMALS,
        42_000,
        320_000,
        9.2,
    );

    let step1 = cx.update_window(window.into(), |_, window, cx| {
        let seeded = [v1.clone(), v2.clone(), v3.clone(), v4.clone()];
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&seeded, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            4
        );
        assert_eq!(cx.global::<GlobalStore>().read(cx).visible_channel_count, 3);

        // 1. Cap 1 per channel + dual-track threshold >= 30x -> keeps vid_alpha_1 (246.7x) and vid_beta_1 (38.0x)
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.update_filters(
                FilterSpec {
                    max_per_channel: 1,
                    min_multiplier: 30.0,
                    min_views_to_subs: 30.0,
                    sort_by: SortBy::LowestSubs,
                    ..FilterSpec::default()
                },
                cx,
            );
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers.len(), 2);
            assert_eq!(store.visible_channel_count, 2);
            // Sorted by LowestSubs: ch_beta (3,800) before ch_alpha (12,000)
            assert_eq!(store.visible_outliers[0].video_id, "vid_beta_1");
            assert_eq!(store.visible_outliers[1].video_id, "vid_alpha_1");
        }

        // 2. Type into topbar quick-search (flushes InputEvent::Change on update boundary)
        window.click("topbar-quick-search", cx);
        window.input("Adobe", cx);
    });
    assert!(step1.is_ok());

    let step2 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers[0].video_id,
            "vid_alpha_1"
        );

        // 3. Trigger JSON & CSV export actions on current filtered snapshot
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.export_visible_outliers(ExportFormat::Json, cx);
            store.export_visible_outliers(ExportFormat::Csv, cx);
        });
    });
    assert!(step2.is_ok());

    cx.run_until_parked();

    let downloads = paths.downloads_dir();
    assert!(downloads.is_dir());
    let mut json_files = Vec::new();
    let mut csv_files = Vec::new();
    for entry in std::fs::read_dir(&downloads).unwrap_or_else(|e| panic!("read downloads: {e}")) {
        let p = entry.unwrap_or_else(|e| panic!("dir entry: {e}")).path();
        match p.extension().and_then(|s| s.to_str()) {
            Some("json") => json_files.push(p),
            Some("csv") => csv_files.push(p),
            _ => {}
        }
    }
    assert_eq!(json_files.len(), 1);
    assert_eq!(csv_files.len(), 1);

    let json_raw =
        std::fs::read_to_string(&json_files[0]).unwrap_or_else(|e| panic!("read json: {e}"));
    let exported_rows: Vec<OutlierExportRow> =
        serde_json::from_str(&json_raw).unwrap_or_else(|e| panic!("parse json: {e}"));
    assert_eq!(exported_rows.len(), 1);
    assert_eq!(exported_rows[0].video_id, "vid_alpha_1");

    let csv_raw =
        std::fs::read_to_string(&csv_files[0]).unwrap_or_else(|e| panic!("read csv: {e}"));
    assert!(
        csv_raw.starts_with(CSV_UTF8_BOM),
        "exported CSV must start with UTF-8 BOM for Excel/Numbers compatibility"
    );
    assert!(csv_raw.contains("1,vid_alpha_1,"));
    assert!(csv_raw.contains("Adobe Charged Him to Cancel"));
}

#[gpui_kit::test]
fn custom_niche_pack_editor_crud_syncs_left_sidebar_and_isolated_sqlite(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);

    // 1. Open PackEditorDialog via sidebar `+ New` button / API, pick Lucide icon, type inputs, verify BC-07 idempotency
    let create_step = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 9);

        let form = open_pack_editor_dialog_with_handle(None, window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));

        // Select pure Lucide `GraduationCap` vector icon tile
        window.click("pack-icon-GraduationCap", cx);
        window.render_frame(cx);
        assert_eq!(form.read(cx).selected_icon_key(), "GraduationCap");

        // Type single unified pack display name + multi-line seed queries and verify multiple redraws preserve input (BC-07)
        window.click("pack-editor-name", cx);
        window.input("Cinematography & Audio", cx);
        form.read(cx)
            .queries_state()
            .focus_handle(cx)
            .focus(window, cx);
        window.input(
            "camera gear i wish i bought sooner\nmicrophone comparison honest review",
            cx,
        );

        window.render_frame(cx);
        window.render_frame(cx);

        let draft_preview = form.read(cx).build_draft(None, cx);
        assert_eq!(draft_preview.name_en, "Cinematography & Audio");
        assert_eq!(draft_preview.name_zh, "Cinematography & Audio");
        assert_eq!(draft_preview.icon, "GraduationCap");
        assert_eq!(draft_preview.queries.len(), 2);

        // Click Save -> closes dialog and updates store (9 -> 10 packs; SidebarView flushes on update boundary)
        window.click("save-pack-editor", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(store.packs.len(), 10);
        assert_eq!(store.active_nav, NavTarget::OutlierScout);
        assert_eq!(
            store.outlier_scope,
            PackScope::Pack("user_cinematography_audio".into())
        );

        // Verify Zero-Emoji policy rejects forbidden Emoji in custom pack drafts
        let emoji_cp = char::from_u32(0x1F680).unwrap_or('X');
        let illegal_emoji_draft = NichePack {
            id: String::new(),
            name_en: format!("Bad Emoji Pack {emoji_cp}"),
            name_zh: "违规测试".to_owned(),
            icon: "Camera".to_owned(),
            queries: vec!["test seed".to_owned()],
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            sort_order: 120,
            ..NichePack::default()
        };
        let emoji_res = GlobalStore::get(cx).update(cx, |store, cx| {
            store.save_custom_niche_pack(illegal_emoji_draft, None, cx)
        });
        assert!(emoji_res.is_err());
    });
    assert!(create_step.is_ok());

    let verify_sidebar_step = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let sidebar_items = window.find_all("sidebar-item");
        // V1 left sidebar stays strictly 7 fixed primary items; new custom pack pins into top Scope Bar!
        assert_eq!(sidebar_items.len(), 7);
        assert!(
            window
                .find("scope-pill-user_cinematography_audio")
                .visible()
        );
        assert!(
            window
                .find("btn-edit-pack-user_cinematography_audio")
                .visible()
        );
    });
    assert!(verify_sidebar_step.is_ok());

    // Settle background SQLite write and verify `niche_packs` row on disk
    cx.run_until_parked();
    {
        let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
        let persisted = get_niche_pack(&conn, "user_cinematography_audio")
            .unwrap_or_else(|e| panic!("query pack: {e}"))
            .unwrap_or_else(|| panic!("custom pack must exist in SQLite"));
        assert!(!persisted.is_builtin);
        assert_eq!(persisted.icon, "GraduationCap");
        assert_eq!(persisted.name_en, "Cinematography & Audio");
        assert_eq!(persisted.name_zh, "Cinematography & Audio");
        assert_eq!(persisted.queries.len(), 2);
        assert_eq!(
            list_niche_packs(&conn)
                .unwrap_or_else(|e| panic!("list packs: {e}"))
                .len(),
            10
        );
    }

    // 2. Click inline Edit button on the new custom pack row in left sidebar, switch icon to `Mic`, and save
    let edit_step = cx.update_window(window.into(), |_, window, cx| {
        window.click("btn-edit-pack-user_cinematography_audio", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));

        window.click("pack-icon-Mic", cx);
        window.render_frame(cx);
        window.click("save-pack-editor", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        let updated = cx
            .global::<GlobalStore>()
            .read(cx)
            .packs
            .iter()
            .find(|p| p.id == "user_cinematography_audio")
            .cloned()
            .unwrap_or_else(|| panic!("edited pack in store"));
        assert_eq!(updated.icon, "Mic");
    });
    assert!(edit_step.is_ok());

    cx.run_until_parked();
    {
        let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
        let updated_db = get_niche_pack(&conn, "user_cinematography_audio")
            .unwrap_or_else(|e| panic!("query pack: {e}"))
            .unwrap_or_else(|| panic!("edited pack in SQLite"));
        assert_eq!(updated_db.icon, "Mic");
    }

    // 3. Reset built-in packs (preserves custom pack -> still 10), then delete custom pack via editor footer -> back to 9
    let delete_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, AppStore::reset_builtin_packs);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 10);

        window.click("btn-edit-pack-user_cinematography_audio", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));

        window.click("btn-delete-custom-pack", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 9);
    });
    assert!(delete_step.is_ok());

    let verify_deleted_sidebar = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let sidebar_items = window.find_all("sidebar-item");
        assert_eq!(sidebar_items.len(), 7);
        assert!(
            window
                .try_find("scope-pill-user_cinematography_audio")
                .is_none()
        );
        assert!(
            window
                .try_find("btn-edit-pack-user_cinematography_audio")
                .is_none()
        );
    });
    assert!(verify_deleted_sidebar.is_ok());

    cx.run_until_parked();
    {
        let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
        assert!(
            get_niche_pack(&conn, "user_cinematography_audio")
                .unwrap_or_else(|e| panic!("query deleted pack: {e}"))
                .is_none()
        );
        assert_eq!(
            list_niche_packs(&conn)
                .unwrap_or_else(|e| panic!("list packs: {e}"))
                .len(),
            9
        );
    }
}

#[gpui_kit::test]
fn regression_cmd_e_csv_cobalt_palette_channel_links_unified_inspector_scroll_and_input_blur(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (temp, paths, window, ws) = mount_isolated_workspace(cx);
    let thumb_file = temp.path().join("inspector_4x3.bmp");
    write_4x3_bmp_fixture(&thumb_file);

    let mut v1_raw = (*make_fixture_outlier(
        "vid_alpha_1",
        "拆解千万播放海外工具赛道案例",
        "UC_alpha_creator",
        PACK_BIZ_FINANCE,
        12_500,
        1_450_000,
        180.4,
    ))
    .clone();
    v1_raw.local_thumb_path = Some(thumb_file);
    let v1 = Arc::new(v1_raw);

    let mut v2_raw = (*make_fixture_outlier(
        "vid_beta_2",
        "Micro-SaaS Pricing Experiments That Tripled LTV",
        "UC_beta_creator",
        PACK_INDIE_SAAS,
        4_200,
        310_000,
        52.0,
    ))
    .clone();
    v2_raw.channel_url.clear();
    v2_raw.channel_handle = "@betacreator".to_owned();
    let v2 = Arc::new(v2_raw);

    // 1. Seed data + verify Electric Cobalt Blue / Sky Cyan Design System (Zero Green) in Dark & Light modes
    let setup_and_theme = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[v1.clone(), v2.clone()], cx);
        });
        window.render_frame(cx);

        let dark_pal = OutspikePalette::current(cx);
        let dark_cobalt: Hsla = rgb(0x003b_82f6).into();
        let dark_sky_ok: Hsla = rgb(0x0038_bdf8).into();
        assert_eq!(dark_pal.accent, dark_cobalt);
        assert_eq!(dark_pal.status_ok, dark_sky_ok);
        assert_eq!(Theme::global(cx).colors.primary, dark_cobalt);
        assert_eq!(Theme::global(cx).colors.success, dark_sky_ok);
        assert_eq!(Theme::global(cx).colors.green, dark_sky_ok);

        // Toggle to Light mode and verify Cobalt Blue (#2563EB) & Sky Cyan (#0284C7)
        window.click("btn-toggle-theme", cx);
    });
    assert!(setup_and_theme.is_ok());

    let verify_light_and_restore_dark = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let light_pal = OutspikePalette::current(cx);
        let light_cobalt: Hsla = rgb(0x0025_63eb).into();
        let light_sky_ok: Hsla = rgb(0x0002_84c7).into();
        assert_eq!(light_pal.accent, light_cobalt);
        assert_eq!(light_pal.status_ok, light_sky_ok);
        assert_eq!(Theme::global(cx).colors.primary, light_cobalt);
        assert_eq!(Theme::global(cx).colors.success, light_sky_ok);

        window.click("btn-toggle-theme", cx);
    });
    assert!(verify_light_and_restore_dark.is_ok());

    cx.run_until_parked();

    // 2. Verify YouTube Channel URL resolution & card channel link click isolation (stop_propagation)
    assert_eq!(
        resolve_youtube_channel_url(&v1),
        "https://www.youtube.com/@UC_alpha_creator"
    );
    assert_eq!(
        resolve_youtube_channel_url(&v2),
        "https://www.youtube.com/@betacreator"
    );
    let mut v3_id_only = (*v2).clone();
    v3_id_only.channel_handle.clear();
    assert_eq!(
        resolve_youtube_channel_url(&v3_id_only),
        "https://www.youtube.com/channel/UC_beta_creator"
    );

    let channel_click_step = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);

        // v1 is auto-selected on seed while remaining in list mode
        assert!(!ws.read(cx).is_inspector_open());
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("vid_alpha_1")
        );

        // Clicking v2's channel+subs link opens channel URL and must NOT hijack card selection or enter VideoDetail
        assert!(window.find("outlier-channel-vid_beta_2").visible());
        window.click("outlier-channel-vid_beta_2", cx);
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("vid_alpha_1"),
            "clicking card channel link must stop_propagation so active selection does not jump"
        );
    });
    assert!(channel_click_step.is_ok());

    // 3. Verify Search Box Outside-Click Focus Dismissal
    let focus_search_step = cx.update_window(window.into(), |_, window, cx| {
        window.click("topbar-quick-search", cx);
        window.render_frame(cx);
        assert!(
            ws.read(cx)
                .quick_search_state()
                .focus_handle(cx)
                .is_focused(window),
            "topbar-quick-search must gain focus when clicked"
        );

        // Click outside the search box (on the center radar pane) -> focus must dismiss!
        window.click("center-radar-pane", cx);
        window.render_frame(cx);
        assert!(
            !ws.read(cx)
                .quick_search_state()
                .focus_handle(cx)
                .is_focused(window),
            "clicking outside topbar-quick-search must blur its focus"
        );
    });
    assert!(focus_search_step.is_ok());

    // 4. Verify Cmd+E / Ctrl+E 1-Click CSV Export (both unfocused AND while search input is focused!)
    let cmd_e = if cfg!(target_os = "macos") {
        "cmd-e"
    } else {
        "ctrl-e"
    };
    let press_unfocused_export = cx.update_window(window.into(), |_, window, cx| {
        window.press(cmd_e, cx);
    });
    assert!(press_unfocused_export.is_ok());
    cx.run_until_parked();

    let press_focused_export = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("topbar-quick-search", cx);
        window.render_frame(cx);
        assert!(
            ws.read(cx)
                .quick_search_state()
                .focus_handle(cx)
                .is_focused(window)
        );
        // Pressing Cmd+E while typing/focused inside search box must STILL export CSV cleanly!
        window.press(cmd_e, cx);
    });
    assert!(press_focused_export.is_ok());
    cx.run_until_parked();

    #[cfg(target_os = "macos")]
    {
        // On macOS, pressing Ctrl+E when NOT inside a text input also triggers ExportCsv
        let blur_and_ctrl_e = cx.update_window(window.into(), |_, window, cx| {
            window.click("center-radar-pane", cx);
            window.render_frame(cx);
            assert!(
                !ws.read(cx)
                    .quick_search_state()
                    .focus_handle(cx)
                    .is_focused(window)
            );
            window.press("ctrl-e", cx);
        });
        assert!(blur_and_ctrl_e.is_ok());
        cx.run_until_parked();
    }

    // Also verify Cmd+Shift+E / Ctrl+Shift+E exports JSON shortcut cleanly
    let cmd_shift_e = if cfg!(target_os = "macos") {
        "cmd-shift-e"
    } else {
        "ctrl-shift-e"
    };
    let press_json_export = cx.update_window(window.into(), |_, window, cx| {
        window.press(cmd_shift_e, cx);
    });
    assert!(press_json_export.is_ok());
    cx.run_until_parked();

    let expected_csv_count = if cfg!(target_os = "macos") { 3 } else { 2 };
    let mut exported_csvs = Vec::new();
    let mut exported_jsons = Vec::new();
    for entry in
        std::fs::read_dir(paths.downloads_dir()).unwrap_or_else(|e| panic!("read downloads: {e}"))
    {
        let p = entry.unwrap_or_else(|e| panic!("dir entry: {e}")).path();
        match p.extension().and_then(|s| s.to_str()) {
            Some("csv") => exported_csvs.push(p),
            Some("json") => exported_jsons.push(p),
            _ => {}
        }
    }
    assert_eq!(
        exported_csvs.len(),
        expected_csv_count,
        "Cmd+E / Ctrl+E must write collision-safe CSV files to Downloads"
    );
    assert_eq!(
        exported_jsons.len(),
        1,
        "Cmd+Shift+E / Ctrl+Shift+E must write JSON export to Downloads"
    );
    for csv_path in &exported_csvs {
        let body = std::fs::read_to_string(csv_path).unwrap_or_else(|e| panic!("read csv: {e}"));
        assert!(body.starts_with(CSV_UTF8_BOM));
        assert!(body.contains("拆解千万播放海外工具赛道案例"));
        assert!(body.contains("vid_alpha_1"));
        assert!(body.contains("vid_beta_2"));
    }

    // 5. Enter VideoDetail Studio & verify 16:9 / 180px Feed Cover + Native Wheel Unified Scroll + Sticky 4-Tab Clicks + All Input Blur
    let inspector_scroll_and_tabs = cx.update_window(window.into(), |_, window, cx| {
        window.click("outlier-card-vid_alpha_1", cx);
        window.render_frame(cx);
        assert!(ws.read(cx).is_inspector_open());
        assert!(window.find("inspector-channel-link").visible());

        let mut script_lines = vec![
            TranscriptSegment::new(0.0, 8.0, "Here is why 90 percent of SaaS trials churn."),
            TranscriptSegment::new(18.0, 9.0, "Watch what happens when we flip the paywall."),
        ];
        for i in 0..32_u32 {
            script_lines.push(TranscriptSegment::new(
                60.0 + (f64::from(i) * 12.0),
                10.0,
                format!("Retention cohort forensic line #{i}: compare enterprise churn curve."),
            ));
        }
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_materials(
                "vid_alpha_1",
                Some(vec![HotComment {
                    comment_id: "c_acc_1".to_owned(),
                    author: "@viewer_pro".to_owned(),
                    text: "The 00:18 pricing breakdown convinced our whole team.".to_owned(),
                    like_count: 5_400,
                    reply_count: 14,
                    published_at: "2026-12-12".to_owned(),
                }]),
                Some(script_lines),
                cx,
            );
        });
        window.render_frame(cx);
        window.render_frame(cx);

        // 5a. Full HD stage fills 100% width proportionally at 16:9; clicking 180px Feed locks exact 180x101.25px (zero right gap)
        let insp_frame = window.find("inspector-thumb-frame").bounds();
        let insp_img = window.find("inspector-thumb-img").bounds();
        assert!(
            (insp_img.size.width - insp_frame.size.width).abs() <= px(0.5),
            "inspector 4:3 cover image ({insp_img:?}) must fill 100% of inspector stage width ({insp_frame:?})"
        );
        assert!(
            (insp_img.size.height - insp_frame.size.height).abs() <= px(0.5),
            "inspector 4:3 cover image ({insp_img:?}) must match proportional 16:9 stage height ({insp_frame:?})"
        );

        window.click("btn-thumb-180px-feed", cx);
        window.render_frame(cx);
        let feed_frame = window.find("inspector-thumb-frame").bounds();
        let feed_img = window.find("inspector-thumb-img").bounds();
        assert_eq!(feed_frame.size.width, px(180.0));
        assert!((feed_img.size.width - px(180.0)).abs() <= px(0.5));
        assert!((feed_img.size.height - feed_frame.size.height).abs() <= px(0.5));

        window.click("btn-thumb-full-hd", cx);
        window.render_frame(cx);
        window.render_frame(cx);

        let insp_entity = ws.read(cx).inspector_view().clone();
        assert!(!insp_entity.read(cx).is_tab_bar_pinned());
        assert!(window.try_find("inspector-sticky-tabs-overlay").is_none());

        let stage_h = insp_entity
            .read(cx)
            .scroll_handle()
            .bounds_for_item(0)
            .unwrap_or_else(|| panic!("inspector scroll child 0 (thumbnail stage) must be laid out"))
            .size
            .height;
        assert!(stage_h > px(200.0));

        // 5b. Dispatch REAL native pointer wheel scroll event over `inspector-tab-scroll-body` to scroll whole card upward
        window.scroll(
            "inspector-tab-scroll-body",
            ScrollDelta::Pixels(point(px(0.0), -(stage_h + px(90.0)))),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);

        assert!(
            insp_entity.read(cx).is_tab_bar_pinned(),
            "native wheel scrolling past thumbnail stage must pin the 4-tab bar"
        );
        assert!(window.find("inspector-sticky-tabs-overlay").visible());

        // 5c. Click REAL sticky tab buttons (Hot -> Script) inside `inspector-tabs-sticky`!
        for (tab_ix, expected_tab) in [
            (1_usize, InspectorTab::HotComments),
            (2_usize, InspectorTab::Script),
        ] {
            window.within("inspector-tabs-sticky").click(tab_ix, cx);
            window.render_frame(cx);
            window.render_frame(cx);

            assert_eq!(insp_entity.read(cx).active_tab(), expected_tab);
            assert!(
                insp_entity.read(cx).is_tab_bar_pinned(),
                "clicking sticky tab {expected_tab:?} while scrolled up must keep 4-tab bar pinned at top"
            );
            assert!(window.find("inspector-sticky-tabs-overlay").visible());
        }

        // 5d. Dispatch wheel scroll directly over `inspector-sticky-tabs-overlay` (both upward and downward) ->
        // `.block_mouse_except_scroll()` must pass vertical scroll smoothly through to unified scroll container!
        let offset_before_overlay_scroll = insp_entity.read(cx).scroll_handle().offset().y;
        window.scroll(
            "inspector-sticky-tabs-overlay",
            ScrollDelta::Pixels(point(px(0.0), px(-72.0))),
            cx,
        );
        window.render_frame(cx);
        let offset_after_upward = insp_entity.read(cx).scroll_handle().offset().y;
        assert!(
            offset_after_upward < offset_before_overlay_scroll,
            "upward wheel scroll over sticky tab bar must pass through to unified scroll container"
        );
        window.scroll(
            "inspector-sticky-tabs-overlay",
            ScrollDelta::Pixels(point(px(0.0), px(72.0))),
            cx,
        );
        window.render_frame(cx);
        assert!(
            insp_entity.read(cx).scroll_handle().offset().y > offset_after_upward,
            "downward wheel scroll over sticky tab bar must also pass through cleanly"
        );

        // Verify Script tab `inspector-transcript-filter` input blurs when clicking outside
        window.click("inspector-transcript-filter", cx);
        window.render_frame(cx);
        assert!(
            insp_entity
                .read(cx)
                .transcript_filter_state()
                .focus_handle(cx)
                .is_focused(window)
        );
        window.click("video-detail-topbar", cx);
        window.render_frame(cx);
        assert!(
            !insp_entity
                .read(cx)
                .transcript_filter_state()
                .focus_handle(cx)
                .is_focused(window),
            "clicking outside inspector-transcript-filter must dismiss its focus"
        );

        // Click sticky Tab 3 (Prompt) and verify `inspector-target-niche` input also blurs on outside click
        window.within("inspector-tabs-sticky").click(3_usize, cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(insp_entity.read(cx).active_tab(), InspectorTab::Prompt);
        assert!(insp_entity.read(cx).is_tab_bar_pinned());

        window.click("inspector-target-niche", cx);
        window.render_frame(cx);
        assert!(
            insp_entity
                .read(cx)
                .target_niche_state()
                .focus_handle(cx)
                .is_focused(window)
        );
        window.click("video-detail-topbar", cx);
        window.render_frame(cx);
        assert!(
            !insp_entity
                .read(cx)
                .target_niche_state()
                .focus_handle(cx)
                .is_focused(window),
            "clicking outside inspector-target-niche must dismiss its focus"
        );

        // 5e. Native wheel scroll downward back to top unpins sticky overlay and reveals cover stage again
        window.scroll(
            "inspector-tab-scroll-body",
            ScrollDelta::Pixels(point(px(0.0), stage_h + px(600.0))),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(!insp_entity.read(cx).is_tab_bar_pinned());
        assert!(window.try_find("inspector-sticky-tabs-overlay").is_none());
    });
    assert!(inspector_scroll_and_tabs.is_ok());
}
