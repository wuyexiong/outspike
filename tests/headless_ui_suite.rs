extern crate gpui_kit as gpui;

use gpui_kit::base::Root;
use gpui_kit::component::{Theme, ThemeMode, WindowExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, Focusable as _, TestAppContext, WindowHandle, px, size};
use outscout::{
    actions, bind_workspace_global_actions,
    core::{
        export::{ExportFormat, OutlierExportRow},
        i18n::Locale,
        models::{ContentStyle, FilterSpec, NichePack, SortBy, SourceMode, VideoOutlier},
        niche_presets::{PACK_BIZ_FINANCE, PACK_INDIE_SAAS, PACK_PETS_ANIMALS},
    },
    dialogs::open_pack_editor_dialog_with_handle,
    states::{AppStore, GlobalStore, NavTarget},
    storage::{
        db::{get_niche_pack, list_niche_packs, open_db},
        paths::AppPaths,
        settings::AppSettings,
    },
    theme::{self, DESKTOP_BASE_FONT_SIZE},
    views::WorkspaceView,
};
use std::sync::Arc;
use tempfile::TempDir;

fn mount_isolated_workspace(
    cx: &mut TestAppContext,
) -> (TempDir, AppPaths, WindowHandle<Root>, Entity<WorkspaceView>) {
    let temp_dir = TempDir::new().unwrap_or_else(|e| panic!("tempdir creation failed: {e}"));
    let paths = AppPaths::from_isolated_root(temp_dir.path());
    let paths_for_store = paths.clone();

    cx.update(|cx| {
        gpui_kit::init(cx);
        actions::register_keybindings(cx);
        let _menus = actions::build_app_menus();
        gpui_kit::component::set_locale("en");
        theme::apply_outscout_theme(ThemeMode::Dark, cx);
        let store = cx.new(|cx| {
            let mut s = AppStore::new_with_paths(AppSettings::default(), paths_for_store, cx);
            s.set_auto_network_fetch(false);
            s
        });
        cx.set_global(GlobalStore::new(store));
    });

    let mut ws_slot: Option<Entity<WorkspaceView>> = None;
    let window = cx.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        let ws = cx.new(|cx| WorkspaceView::new(window, cx));
        bind_workspace_global_actions(window.window_handle(), ws.downgrade(), cx);
        ws_slot = Some(ws.clone());
        Root::new(ws, window, cx)
    });

    cx.run_until_parked();
    let Some(ws_entity) = ws_slot else {
        panic!("WorkspaceView must mount");
    };
    (temp_dir, paths, window, ws_entity)
}

fn make_fixture_outlier(
    video_id: &str,
    title: &str,
    channel_id: &str,
    pack_id: &str,
    subs: u64,
    views: u64,
    mult: f64,
) -> Arc<VideoOutlier> {
    Arc::new(VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: title.to_owned(),
        description: "Headless integration fixture".to_owned(),
        channel_id: channel_id.to_owned(),
        channel_title: format!("Creator {channel_id}"),
        channel_handle: format!("@{channel_id}"),
        channel_url: format!("https://www.youtube.com/@{channel_id}"),
        published_at: "2026-12-08".to_owned(),
        age_days: 10.0,
        duration_sec: 840,
        duration_fmt: "14:00".to_owned(),
        views,
        likes: views / 25,
        comments: 320,
        views_per_day: views / 10,
        thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: pack_id.to_owned(),
        lane_label: "Fixture Lane".to_owned(),
        matched_query: "boring app makes month".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs,
        channel_video_count: 20,
        median_views: 5_000,
        recent_longform_count: 10,
        outlier_multiplier: mult,
        views_to_subs: (views as f64 / subs.max(1) as f64),
        is_consistent_winner: false,
        effective_outlier_score: mult,
        teardown_priority_score: mult * 1.15,
        recent_uploads: Vec::new(),
        is_bookmarked: false,
    })
}

#[gpui_kit::test]
fn three_pane_workspace_mounts_and_hot_switches_bilingual_copy(cx: &mut TestAppContext) {
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let initial_check = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);

        // 1. Verify 3-pane workbench & isolated SQLite cold-start initialization
        assert!(ws.read(cx).is_inspector_open());
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
        assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 9);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::En);
        assert_eq!(
            window.find("topbar-quick-search").placeholder(),
            Some("Quick scout any keyword... (Cmd+K)")
        );
        assert_eq!(
            window.find("btn-scout-active-pack").label(),
            Some("Scout Active Pack")
        );
        assert_eq!(window.find("btn-export-outliers").label(), Some("Export"));

        // 2. Click topbar EN / 中文 toggle button (flushes StoreEvent::LocaleChanged on update boundary)
        window.click("btn-toggle-locale", cx);
    });
    assert!(initial_check.is_ok());

    let zh_check = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
        assert_eq!(&*gpui_kit::component::locale(), "zh-CN");
        assert_eq!(
            window.find("topbar-quick-search").placeholder(),
            Some("输入任意关键词突击扫描... (Cmd+K)")
        );
        assert_eq!(
            window.find("btn-scout-active-pack").label(),
            Some("一键扫描当前赛道")
        );
        assert_eq!(window.find("btn-export-outliers").label(), Some("导出"));

        // 3. Switch back to English
        window.click("btn-toggle-locale", cx);
    });
    assert!(zh_check.is_ok());

    let en_check = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::En);
        assert_eq!(&*gpui_kit::component::locale(), "en");
        assert_eq!(
            window.find("topbar-quick-search").placeholder(),
            Some("Quick scout any keyword... (Cmd+K)")
        );
        assert_eq!(
            window.find("btn-scout-active-pack").label(),
            Some("Scout Active Pack")
        );
    });
    assert!(en_check.is_ok());

    cx.run_until_parked();
    assert!(paths.sqlite_db_path().is_file());
    assert!(paths.settings_file_path().is_file());
}

#[gpui_kit::test]
fn filter_bar_recomputes_snapshots_and_exports_json_and_csv_to_downloads(cx: &mut TestAppContext) {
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
    assert!(csv_raw.contains("1,vid_alpha_1,"));
    assert!(csv_raw.contains("Adobe Charged Him to Cancel"));
}

#[gpui_kit::test]
fn custom_niche_pack_editor_crud_syncs_left_sidebar_and_isolated_sqlite(cx: &mut TestAppContext) {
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

        // Type English & Chinese names + multi-line seed queries and verify multiple redraws preserve input (BC-07)
        window.click("pack-editor-name-en", cx);
        window.input("Cinematography & Audio", cx);
        window.click("pack-editor-name-zh", cx);
        window.input("电影摄影与收音器材", cx);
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
        assert_eq!(draft_preview.name_zh, "电影摄影与收音器材");
        assert_eq!(draft_preview.icon, "GraduationCap");
        assert_eq!(draft_preview.queries.len(), 2);

        // Click Save -> closes dialog and updates store (9 -> 10 packs; SidebarView flushes on update boundary)
        window.click("save-pack-editor", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(store.packs.len(), 10);
        assert_eq!(
            store.active_nav,
            NavTarget::NichePack("user_cinematography_audio".into())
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
            is_builtin: false,
            sort_order: 120,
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
        // 3 DISCOVER rows + 9 built-in packs + 1 new custom pack = 13 painted sidebar items
        assert_eq!(sidebar_items.len(), 13);
        assert!(
            sidebar_items
                .iter()
                .any(|item| item.label() == Some("Cinematography & Audio"))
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
        assert_eq!(persisted.name_zh, "电影摄影与收音器材");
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
        assert_eq!(sidebar_items.len(), 12);
        assert!(
            !sidebar_items
                .iter()
                .any(|item| item.label() == Some("Cinematography & Audio"))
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
fn cold_start_empty_settings_button_and_global_shortcuts_open_dialogs(cx: &mut TestAppContext) {
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);
    let cmd_comma = if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    };
    let cmd_n = if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-n"
    };
    let cmd_k = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };

    // 1. Cold start with no API key: clicking the empty-state "Open Settings (Cmd+,)" button opens SettingsDialog
    let click_btn = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert!(window.find("empty-open-settings").visible());

        window.click("empty-open-settings", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("settings-api-key").visible());
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 2. Pressing Cmd+, (even with no input focused!) dispatches OpenSettings -> opens SettingsDialog
        window.press(cmd_comma, cx);
    });
    assert!(click_btn.is_ok());

    let after_cmd_comma = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("settings-api-key").visible());

        // Type an API key into SettingsDialog and click Save
        window.click("settings-api-key", cx);
        window.input("AIzaSyHeadlessRegressionKey123", cx);
        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 3. Clicking sidebar "+ New" button opens PackEditorDialog immediately
        window.click("btn-sidebar-new-pack", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("pack-editor-name-en").visible());
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 4. Pressing Cmd+N opens PackEditorDialog via deferred global action
        window.press(cmd_n, cx);
    });
    assert!(after_cmd_comma.is_ok());

    let after_cmd_n = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("pack-editor-name-en").visible());
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // 5. Pressing Cmd+K focuses topbar quick-search
        window.press(cmd_k, cx);
    });
    assert!(after_cmd_n.is_ok());

    let after_cmd_k = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.input("boring saas", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value(),
            Some("boring saas")
        );
    });
    assert!(after_cmd_k.is_ok());

    cx.run_until_parked();
    let saved_key = outscout::storage::secrets::read_youtube_api_key_with_paths(&paths)
        .unwrap_or_else(|e| panic!("saved key must persist: {e}"));
    assert_eq!(saved_key, "AIzaSyHeadlessRegressionKey123");
}
