extern crate gpui_kit as gpui;

use gpui_kit::base::Root;
use gpui_kit::component::{Theme, ThemeMode, WindowExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, Focusable as _, TestAppContext, WindowHandle, px, size};
use outspike::{
    actions, bind_workspace_global_actions,
    components::CARD_THUMB_HEIGHT,
    core::{
        export::{ExportFormat, OutlierExportRow},
        i18n::Locale,
        models::{ContentStyle, FilterSpec, NichePack, SortBy, SourceMode, VideoOutlier},
        niche_presets::{PACK_BIZ_FINANCE, PACK_INDIE_SAAS, PACK_PETS_ANIMALS},
    },
    dialogs::{open_pack_editor_dialog_with_handle, open_settings_dialog},
    states::{AppStore, GlobalStore, NavTarget},
    storage::{
        db::{get_niche_pack, list_niche_packs, open_db},
        paths::AppPaths,
        settings::AppSettings,
    },
    theme::{
        self, DESKTOP_BASE_FONT_SIZE, FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT,
        SIDEBAR_ITEM_HEIGHT, TOPBAR_CONTROL_HEIGHT,
    },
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
        theme::apply_outspike_theme(ThemeMode::Dark, cx);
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
        for fid in [
            "filter-select-max-subs",
            "filter-select-min-mult",
            "filter-select-lang",
            "filter-select-window",
            "filter-select-per-channel",
            "filter-select-style",
            "filter-select-sort",
            "btn-export-outliers",
        ] {
            let fb_zh = window.find(fid).bounds();
            assert_eq!(fb_zh.size.height, FILTER_CONTROL_HEIGHT);
            assert!(
                fb_zh.bottom() <= px(132.0),
                "ZhCn filter control `{fid}` overflowed vertically out of top filter bar: {fb_zh:?}"
            );
        }
        let zh_subs_b = window.find("filter-select-max-subs").bounds();
        let zh_mult_b = window.find("filter-select-min-mult").bounds();
        assert_eq!(zh_subs_b.origin.y, zh_mult_b.origin.y);
        assert!(zh_mult_b.origin.x > zh_subs_b.right());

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
    let saved_key = outspike::storage::secrets::read_youtube_api_key_with_paths(&paths)
        .unwrap_or_else(|e| panic!("saved key must persist: {e}"));
    assert_eq!(saved_key, "AIzaSyHeadlessRegressionKey123");
}

#[gpui_kit::test]
fn design_system_heights_filter_bar_layout_empty_pack_guard_and_clear_cache_confirmation(
    cx: &mut TestAppContext,
) {
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    let v_biz = make_fixture_outlier(
        "vid_biz_cached",
        "Why Boring B2B Software Beats Consumer Apps",
        "ch_biz",
        PACK_BIZ_FINANCE,
        9_500,
        640_000,
        82.0,
    );
    let v_saved = make_fixture_outlier(
        "vid_indie_saved",
        "Solo Rust App Architecture Walkthrough",
        "ch_indie",
        PACK_INDIE_SAAS,
        4_100,
        280_000,
        46.0,
    );

    // 1. Seed 2 outliers (bookmarking 1) and verify topbar, sidebar, and filter-bar Design System geometry
    let geom_and_empty_pack = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[v_biz.clone(), v_saved.clone()], cx);
            store.toggle_bookmark(&v_saved, cx);
            store.apply_saved_settings(&"http://127.0.0.1:7897".into(), true, cx);
            // Re-enable auto_network_fetch to prove clicking an empty Niche Pack NEVER triggers a scan
            store.set_auto_network_fetch(true);
        });
        window.render_frame(cx);

        // Topbar controls all share TOPBAR_CONTROL_HEIGHT (30px)
        for id in [
            "btn-toggle-sidebar",
            "topbar-quick-search",
            "btn-toggle-locale",
            "btn-toggle-theme",
            "btn-open-settings",
            "btn-toggle-inspector",
        ] {
            let b = window.find(id).bounds();
            assert_eq!(
                b.size.height, TOPBAR_CONTROL_HEIGHT,
                "topbar control `{id}` height mismatch: {b:?}"
            );
        }
        for icon_id in [
            "btn-toggle-sidebar",
            "btn-toggle-theme",
            "btn-open-settings",
            "btn-toggle-inspector",
        ] {
            let b = window.find(icon_id).bounds();
            assert_eq!(
                b.size.width, TOPBAR_CONTROL_HEIGHT,
                "topbar icon button `{icon_id}` width mismatch: {b:?}"
            );
        }

        // Left sidebar items all respect SIDEBAR_ITEM_HEIGHT (34px)
        let sidebar_items = window.find_all("sidebar-item");
        assert_eq!(sidebar_items.len(), 12);
        for item in &sidebar_items {
            assert_eq!(
                item.bounds().size.height,
                SIDEBAR_ITEM_HEIGHT,
                "sidebar item `{:?}` height too short: {:?}",
                item.label(),
                item.bounds()
            );
        }

        // Center filter-bar Select triggers all have exact FILTER_CONTROL_HEIGHT (28px)
        // and sit strictly in the compact top header (never overflowing downward behind the card list!)
        let filter_ids = [
            "filter-select-max-subs",
            "filter-select-min-mult",
            "filter-select-lang",
            "filter-select-window",
            "filter-select-per-channel",
            "filter-select-style",
            "filter-select-sort",
            "btn-export-outliers",
        ];
        for fid in filter_ids {
            let fb = window.find(fid).bounds();
            assert_eq!(
                fb.size.height, FILTER_CONTROL_HEIGHT,
                "filter control `{fid}` height mismatch: {fb:?}"
            );
            assert!(
                fb.bottom() <= px(132.0),
                "filter control `{fid}` overflowed vertically out of top filter bar: {fb:?}"
            );
        }
        // First two filter pills (`Subs` and `Mult`) sit horizontally side-by-side on the same top row
        let subs_b = window.find("filter-select-max-subs").bounds();
        let mult_b = window.find("filter-select-min-mult").bounds();
        assert_eq!(subs_b.origin.y, mult_b.origin.y);
        assert!(mult_b.origin.x > subs_b.right());

        // Clicking an empty Niche Pack (`pets_animals` has 0 cached hits) must NOT auto-start a scan
        let pets_pack_id: gpui_kit::SharedString = PACK_PETS_ANIMALS.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            assert_eq!(store.pack_hit_count(PACK_PETS_ANIMALS), 0);
            store.select_niche_pack(&pets_pack_id, cx);
        });
        window.render_frame(cx);

        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.active_nav, NavTarget::NichePack(pets_pack_id));
            assert!(
                !store.scanning,
                "clicking an empty Niche Pack must NOT immediately trigger scanning"
            );
            assert!(store.visible_outliers.is_empty());
        }
        // Empty pack shows Scout CTA, NOT the misleading "Reset Filters" CTA
        assert!(window.find("empty-scout-active").visible());
        assert!(window.try_find("empty-reset-filters").is_none());
    });
    assert!(geom_and_empty_pack.is_ok());

    // 2. Open Preferences: verify Test Ping height == Proxy Input height, and Clear Cache requires 2-step confirmation
    let open_prefs_and_cancel_clear = cx.update_window(window.into(), |_, window, cx| {
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));

        let proxy_b = window.find("settings-proxy-uri").bounds();
        let ping_b = window.find("btn-test-proxy-ping").bounds();
        assert_eq!(proxy_b.size.height, FORM_CONTROL_HEIGHT);
        assert_eq!(
            ping_b.size.height, proxy_b.size.height,
            "Test Ping button must have exact same height as proxy input"
        );

        // First click on Clear 24h Cache opens confirmation AlertDialog instead of deleting immediately
        assert_eq!(cx.global::<GlobalStore>().read(cx).total_cached_count(), 2);
        window.click("btn-clear-local-cache", cx);
        window.render_frame(cx);
        assert!(window.find("confirm-clear-cache").visible());
        assert!(window.find("cancel-clear-cache").visible());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).total_cached_count(),
            2,
            "cache must NOT be cleared before secondary confirmation"
        );

        // Cancel confirmation -> closes only the AlertDialog; SettingsDialog stays open & cache stays intact
        window.click("cancel-clear-cache", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find("settings-proxy-uri").visible());
        assert_eq!(cx.global::<GlobalStore>().read(cx).total_cached_count(), 2);

        // Click Clear 24h Cache again and confirm
        window.click("btn-clear-local-cache", cx);
        window.render_frame(cx);
        window.click("confirm-clear-cache", cx);
    });
    assert!(open_prefs_and_cancel_clear.is_ok());

    cx.run_until_parked();

    let after_confirm_clear = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        // SettingsDialog remains open; transient unbookmarked outlier was cleared while bookmarked outlier survived
        assert!(window.has_active_dialog(cx));
        assert_eq!(cx.global::<GlobalStore>().read(cx).total_cached_count(), 1);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).saved_bookmarks_count(),
            1
        );
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(after_confirm_clear.is_ok());
}

/// Writes an uncompressed 24-bit 480x360 (4:3 YouTube `hqdefault` aspect ratio) BMP image file
/// without requiring external image encoder dev-dependencies.
fn write_4x3_bmp_fixture(path: &std::path::Path) {
    let width: u32 = 480;
    let height: u32 = 360;
    let row_bytes = width * 3; // 1440 is already a multiple of 4
    let pixel_data_size = row_bytes * height;
    let file_size = 54 + pixel_data_size;

    let mut buf = Vec::with_capacity(file_size as usize);
    // BITMAPFILEHEADER (14 bytes)
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    buf.extend_from_slice(&54_u32.to_le_bytes());
    // BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&40_u32.to_le_bytes());
    buf.extend_from_slice(&width.to_le_bytes());
    buf.extend_from_slice(&height.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes());
    buf.extend_from_slice(&24_u16.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    buf.extend_from_slice(&pixel_data_size.to_le_bytes());
    buf.extend_from_slice(&2835_u32.to_le_bytes());
    buf.extend_from_slice(&2835_u32.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    // Solid slate BGR pixels
    buf.resize(file_size as usize, 0x28);

    std::fs::write(path, buf).unwrap_or_else(|e| panic!("write bmp fixture: {e}"));
}

#[gpui_kit::test]
fn reset_filters_clears_topbar_quick_search_and_card_title_sits_strictly_below_4x3_cover(
    cx: &mut TestAppContext,
) {
    let (temp, _paths, window, _ws) = mount_isolated_workspace(cx);
    let thumb_file = temp.path().join("hqdefault_4x3.bmp");
    write_4x3_bmp_fixture(&thumb_file);

    let mut v1_raw = (*make_fixture_outlier(
        "vid_cover_test",
        "Why Video Titles Must Never Overlap The 16:9 Thumbnail Stage",
        "ch_cover",
        PACK_INDIE_SAAS,
        8_200,
        510_000,
        64.5,
    ))
    .clone();
    v1_raw.local_thumb_path = Some(thumb_file);
    let v1 = Arc::new(v1_raw);

    let v2 = make_fixture_outlier(
        "vid_other_test",
        "Building Local-First Desktop Apps With GPUI",
        "ch_gpui",
        PACK_INDIE_SAAS,
        6_400,
        390_000,
        41.0,
    );

    // 1. Seed cards with a real 480x360 (4:3) cover image on disk
    let seed_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[v1.clone(), v2.clone()], cx);
        });
        window.render_frame(cx);
    });
    assert!(seed_step.is_ok());

    // Let GPUI's background image decoder load the 480x360 BMP so `Img` applies intrinsic aspect_ratio
    cx.run_until_parked();

    let verify_cover_and_filter_step = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);

        // Verify cover image bounds NEVER stretch past CARD_THUMB_HEIGHT (160px) and title starts strictly below cover!
        let stage_bounds = window.find("outlier-thumb-stage-vid_cover_test").bounds();
        let img_bounds = window.find("outlier-thumb-img-vid_cover_test").bounds();
        let title_bounds = window.find("outlier-title-vid_cover_test").bounds();

        assert_eq!(stage_bounds.size.height, CARD_THUMB_HEIGHT);
        assert_eq!(
            img_bounds.size.height, CARD_THUMB_HEIGHT,
            "4:3 thumbnail image must stay clamped to CARD_THUMB_HEIGHT instead of overflowing behind title: {img_bounds:?}"
        );
        assert!(
            title_bounds.origin.y >= stage_bounds.bottom(),
            "card title ({title_bounds:?}) must render strictly below video cover ({stage_bounds:?})"
        );
        assert!(
            title_bounds.origin.y >= img_bounds.bottom(),
            "card title ({title_bounds:?}) must never overlap painted image ({img_bounds:?})"
        );
    });
    assert!(verify_cover_and_filter_step.is_ok());

    // 2a. Type a partial keyword in topbar-quick-search -> top filter-bar Reset button clears topbar-quick-search
    let type_partial = cx.update_window(window.into(), |_, window, cx| {
        window.click("topbar-quick-search", cx);
        window.input("GPUI", cx);
    });
    assert!(type_partial.is_ok());

    let click_bar_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("topbar-quick-search").value(), Some("GPUI"));
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );
        assert!(window.find("filter-bar-reset").visible());

        window.click("filter-bar-reset", cx);
        window.render_frame(cx);
    });
    assert!(click_bar_reset.is_ok());

    let verify_bar_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value().unwrap_or(""),
            "",
            "clicking filter-bar Reset must clear topbar-quick-search input"
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );

        // 2b. Type an unmatched keyword -> empty-state "Reset Filters" button ALSO clears topbar-quick-search
        window.click("topbar-quick-search", cx);
        window.input("UnmatchedZeroHitQuery999", cx);
    });
    assert!(verify_bar_reset.is_ok());

    let click_empty_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            0
        );
        assert!(window.find("empty-reset-filters").visible());

        window.click("empty-reset-filters", cx);
        window.render_frame(cx);
    });
    assert!(click_empty_reset.is_ok());

    let verify_empty_reset = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value().unwrap_or(""),
            "",
            "clicking empty-state Reset Filters must also clear topbar-quick-search input"
        );
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );
    });
    assert!(verify_empty_reset.is_ok());
}
