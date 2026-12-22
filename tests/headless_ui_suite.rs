extern crate gpui_kit as gpui;

use gpui_kit::base::Root;
use gpui_kit::component::{Theme, WindowExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Entity, Focusable as _, Hsla, ImageSource, Resource, ScrollDelta,
    TestAppContext, WindowHandle, point, px, rgb, size,
};
use outspike::{
    actions, bind_workspace_global_actions,
    components::resolve_youtube_channel_url,
    core::{
        export::{CSV_UTF8_BOM, ExportFormat, OutlierExportRow},
        i18n::{Locale, PRIMARY_MOD},
        models::{
            ContentStyle, FilterSpec, HotComment, NichePack, RadarMode, SortBy, SourceMode,
            TranscriptSegment, UNLIMITED_MAX_SUBS, VideoOutlier,
        },
        niche_presets::{PACK_BIZ_FINANCE, PACK_INDIE_SAAS, PACK_PETS_ANIMALS, PACK_TECH_AI},
    },
    dialogs::{open_pack_editor_dialog_with_handle, open_settings_dialog},
    image_cache::{INSPECTOR_THUMB_MAX_BYTES, INSPECTOR_THUMB_MAX_ENTRIES},
    states::{AppStore, GlobalStore, NavTarget},
    storage::{
        db::{get_api_cache_at, get_niche_pack, list_niche_packs, open_db, put_api_cache_at},
        paths::AppPaths,
        settings::{
            AppIcon, AppSettings, DEFAULT_DARK_THEME_NAME, ThemePreference, UiScale,
            load_settings_from,
        },
    },
    theme::{
        self, CONTROL_RADIUS, DESKTOP_BASE_FONT_SIZE, FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT,
        OutspikePalette, SIDEBAR_ITEM_HEIGHT, TOPBAR_CONTROL_HEIGHT,
    },
    views::{InspectorTab, WorkspaceView},
};
use std::sync::{Arc, RwLock};
use tempfile::TempDir;

/// Serializes tests that mutate process-global `gpui_kit::component::set_locale(...)` (`rust_i18n`)
/// so parallel test threads never race on the active component locale string.
static GLOBAL_LOCALE_LOCK: RwLock<()> = RwLock::new(());

fn mount_isolated_workspace_with_size(
    cx: &mut TestAppContext,
    win_size: gpui_kit::Size<gpui_kit::Pixels>,
) -> (TempDir, AppPaths, WindowHandle<Root>, Entity<WorkspaceView>) {
    let temp_dir = TempDir::new().unwrap_or_else(|e| panic!("tempdir creation failed: {e}"));
    let paths = AppPaths::from_isolated_root(temp_dir.path());
    let paths_for_store = paths.clone();

    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::register_builtin_themes(&paths_for_store, cx);
        actions::register_keybindings(cx);
        let _menus = actions::build_app_menus();
        gpui_kit::component::set_locale("en");
        let store = cx.new(|cx| {
            let mut s = AppStore::new_with_paths(AppSettings::default(), paths_for_store, cx);
            s.set_auto_network_fetch(false);
            s
        });
        cx.set_global(GlobalStore::new(store));
    });

    let mut ws_slot: Option<Entity<WorkspaceView>> = None;
    let window = cx.open_window(win_size, |window, cx| {
        let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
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

fn mount_isolated_workspace(
    cx: &mut TestAppContext,
) -> (TempDir, AppPaths, WindowHandle<Root>, Entity<WorkspaceView>) {
    mount_isolated_workspace_with_size(cx, size(px(1440.0), px(900.0)))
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
        age_hours: 240.0,
        duration_sec: 840,
        duration_fmt: "14:00".to_owned(),
        views,
        likes: views / 25,
        comments: 320,
        views_per_day: views / 10,
        views_per_hour: views / 240,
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
        velocity_multiplier: mult,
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
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let initial_check = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);

        // 1. Verify 3-pane workbench & isolated SQLite cold-start initialization
        assert!(ws.read(cx).is_inspector_open());
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
        assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 9);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::En);
        let expected_mod = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        assert_eq!(PRIMARY_MOD, expected_mod);
        assert_eq!(
            window.find("topbar-quick-search").placeholder(),
            Some(Locale::En.strings().search_placeholder)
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
            Some(Locale::ZhCn.strings().search_placeholder)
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
            Some(Locale::En.strings().search_placeholder)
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
            disabled_queries: Vec::new(),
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
        // 6 DISCOVER rows + 9 built-in packs + 1 new custom pack = 16 painted sidebar items
        assert_eq!(sidebar_items.len(), 16);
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
        assert_eq!(sidebar_items.len(), 15);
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
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
    let saved_key =
        outspike::storage::secrets::read_youtube_api_key_with_paths_and_env(&paths, None)
            .unwrap_or_else(|e| panic!("saved key must persist: {e}"));
    assert_eq!(saved_key, "AIzaSyHeadlessRegressionKey123");
    let raw_on_disk = std::fs::read_to_string(paths.fallback_secret_file_path())
        .unwrap_or_else(|e| panic!("encrypted vault file must exist: {e}"));
    assert!(raw_on_disk.starts_with(outspike::storage::secrets::VAULT_ENVELOPE_PREFIX));
    assert!(!raw_on_disk.contains("AIzaSyHeadlessRegressionKey123"));
}

#[gpui_kit::test]
fn design_system_heights_filter_bar_layout_empty_pack_guard_and_clear_cache_confirmation(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        // 6 DISCOVER rows (All, Saved, Swipe Library, Watchlist, My Channel, Recent) + 9 built-in packs = 15
        let sidebar_items = window.find_all("sidebar-item");
        assert_eq!(sidebar_items.len(), 15);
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
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (temp, _paths, window, ws) = mount_isolated_workspace(cx);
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
    let v3 = make_fixture_outlier(
        "vid_col3_test",
        "Solo Founder Bootstraps Boring Utility",
        "ch_col3",
        PACK_INDIE_SAAS,
        5_200,
        290_000,
        35.0,
    );
    let v4 = make_fixture_outlier(
        "vid_col4_test",
        "Reverse Engineering High Retention Storytelling",
        "ch_col4",
        PACK_INDIE_SAAS,
        4_800,
        260_000,
        32.0,
    );
    let v5 = make_fixture_outlier(
        "vid_col5_test",
        "Zero-Ad Organic Packaging Teardown Case Study",
        "ch_col5",
        PACK_INDIE_SAAS,
        3_900,
        240_000,
        30.0,
    );

    // 1. Seed 5 cards with a real 480x360 (4:3) cover image on disk so 2, 3, 4, and 5-column layouts are all populated
    let seed_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(
                &[v1.clone(), v2.clone(), v3.clone(), v4.clone(), v5.clone()],
                cx,
            );
        });
        window.render_frame(cx);
    });
    assert!(seed_step.is_ok());

    // Let GPUI's background image decoder load the 480x360 BMP so `Img` knows intrinsic 4:3 dimensions
    cx.run_until_parked();

    let toggle_sb = if cfg!(target_os = "macos") {
        "cmd-b"
    } else {
        "ctrl-b"
    };
    let toggle_insp = if cfg!(target_os = "macos") {
        "cmd-i"
    } else {
        "ctrl-i"
    };

    // Assert full-width 16:9 proportional cover (zero right-side gap!) + non-overlapping title across 2, 3, 4, and 5 columns:
    // - Initial (sidebar ON, inspector ON at 1440px) -> 2 columns
    // - Toggle sidebar OFF (sidebar OFF, inspector ON) -> 3 columns
    // - Toggle sidebar ON + inspector OFF -> 4 columns
    // - Toggle sidebar OFF (sidebar OFF, inspector OFF) -> 5 columns
    let column_transitions: [(Option<&str>, Option<&str>, usize); 4] = [
        (None, None, 2),
        (Some(toggle_sb), None, 3),
        (Some(toggle_sb), Some(toggle_insp), 4),
        (Some(toggle_sb), None, 5),
    ];

    for (k1, k2, expected_cols) in column_transitions {
        if let Some(key) = k1 {
            let step = cx.update_window(window.into(), |_, window, cx| {
                window.press(key, cx);
            });
            assert!(step.is_ok());
        }
        if let Some(key) = k2 {
            let step = cx.update_window(window.into(), |_, window, cx| {
                window.press(key, cx);
            });
            assert!(step.is_ok());
        }
        cx.run_until_parked();

        let verify_cols = cx.update_window(window.into(), |_, window, cx| {
            // Render twice so the live canvas width sensor flushes next-frame column geometry
            window.render_frame(cx);
            window.render_frame(cx);

            let cols = ws.read(cx).radar_grid_view().read(cx).active_column_count();
            assert_eq!(
                cols, expected_cols,
                "expected {expected_cols} columns at current pane configuration"
            );

            let card_bounds = window.find("outlier-card-vid_cover_test").bounds();
            let stage_bounds = window.find("outlier-thumb-stage-vid_cover_test").bounds();
            let img_bounds = window.find("outlier-thumb-img-vid_cover_test").bounds();
            let title_bounds = window.find("outlier-title-vid_cover_test").bounds();

            let expected_stage_w = card_bounds.size.width - px(2.0);
            let expected_16x9_h = px((stage_bounds.size.width.as_f32() * 9.0 / 16.0).round());

            assert!(
                (stage_bounds.size.width - expected_stage_w).abs() <= px(0.5),
                "[{expected_cols} cols] cover stage width ({stage_bounds:?}) must fill 100% of inner card width ({card_bounds:?})"
            );
            assert!(
                (stage_bounds.size.height - expected_16x9_h).abs() <= px(1.0),
                "[{expected_cols} cols] cover stage height ({stage_bounds:?}) must scale proportionally at 16:9 ({expected_16x9_h:?})"
            );
            assert!(
                (img_bounds.size.width - stage_bounds.size.width).abs() <= px(0.5),
                "[{expected_cols} cols] 4:3 cover image width ({img_bounds:?}) must span 100% left-to-right of stage ({stage_bounds:?}) with zero right-side empty gap"
            );
            assert!(
                (img_bounds.size.height - stage_bounds.size.height).abs() <= px(0.5),
                "[{expected_cols} cols] 4:3 cover image height ({img_bounds:?}) must match 16:9 stage ({stage_bounds:?})"
            );
            assert!(
                title_bounds.origin.y >= stage_bounds.bottom(),
                "[{expected_cols} cols] card title ({title_bounds:?}) must render strictly below video cover ({stage_bounds:?})"
            );
            assert!(
                title_bounds.origin.y >= img_bounds.bottom(),
                "[{expected_cols} cols] card title ({title_bounds:?}) must never overlap painted image ({img_bounds:?})"
            );
            assert!(window.find("outlier-channel-vid_cover_test").visible());
        });
        assert!(verify_cols.is_ok());
    }

    // Restore sidebar & inspector
    let restore_panes = cx.update_window(window.into(), |_, window, cx| {
        window.press(toggle_sb, cx);
        window.press(toggle_insp, cx);
    });
    assert!(restore_panes.is_ok());
    cx.run_until_parked();

    // 2a. Type a partial keyword in topbar-quick-search -> top filter-bar Reset button clears topbar-quick-search
    let type_partial = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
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
        assert!(
            window.find("filter-select-sort").bounds().bottom() <= px(132.0),
            "filter-select-sort must stay inside 2-row filter bar even when Reset is visible"
        );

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
            5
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
            5
        );
    });
    assert!(verify_empty_reset.is_ok());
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

        // Select v1 first
        window.click("outlier-card-vid_alpha_1", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("vid_alpha_1")
        );

        // Clicking v2's channel+subs link opens channel URL and must NOT hijack card selection away from v1
        assert!(window.find("outlier-channel-vid_beta_2").visible());
        window.click("outlier-channel-vid_beta_2", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("vid_alpha_1"),
            "clicking card channel link must stop_propagation so active inspector video does not jump"
        );
        assert!(window.find("inspector-channel-link").visible());
    });
    assert!(channel_click_step.is_ok());

    // 3. Verify Search Box & Inspector Input Outside-Click Focus Dismissal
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

        // Click outside the search box (on the right inspector pane) -> focus must dismiss!
        window.click("right-inspector-pane", cx);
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
            window.click("right-inspector-pane", cx);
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

    // 5. Verify Right Inspector Full-Width 16:9 & 180px Feed Cover + Native Wheel Unified Scroll + Sticky 4-Tab Clicks + All Input Blur
    let inspector_scroll_and_tabs = cx.update_window(window.into(), |_, window, cx| {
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
        window.click("outlier-card-vid_alpha_1", cx);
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
        window.click("outlier-card-vid_alpha_1", cx);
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

#[gpui_kit::test]
fn titlebar_responsive_geometry_empty_proxy_persistence_and_logs_button_work_bilingually(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // 1. Verify 1440x900 (full 396px search bar), 1120x640 (minimum desktop size), and 1088x640
    // (simulates 1120px on Windows where 3x34px native Min/Max/Close controls consume 32px more
    // horizontal chrome than macOS traffic lights) in both English and Simplified Chinese.
    for (win_w, win_h, expect_full_search) in [
        (1440.0_f32, 900.0_f32, true),
        (1120.0, 640.0, false),
        (1088.0, 640.0, false),
    ] {
        let (_temp, _paths, window, _ws) =
            mount_isolated_workspace_with_size(cx, size(px(win_w), px(win_h)));

        for step_locale in [Locale::En, Locale::ZhCn] {
            let check = cx.update_window(window.into(), |_, window, cx| {
                if cx.global::<GlobalStore>().read(cx).locale != step_locale {
                    GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
                }
                window.render_frame(cx);
                window.render_frame(cx);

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
                        "[{win_w}x{win_h} {step_locale:?}] topbar control `{id}` height mismatch: {b:?}"
                    );
                }

                let sidebar_btn_b = window.find("btn-toggle-sidebar").bounds();
                let search_b = window.find("topbar-quick-search").bounds();
                let locale_btn_b = window.find("btn-toggle-locale").bounds();
                let inspector_btn_b = window.find("btn-toggle-inspector").bounds();

                if expect_full_search {
                    assert!(
                        (search_b.size.width - px(396.0)).abs() <= px(1.0),
                        "[{win_w}x{win_h} {step_locale:?}] expected full 396px search width, got {search_b:?}"
                    );
                } else {
                    assert!(
                        search_b.size.width >= px(180.0),
                        "[{win_w}x{win_h} {step_locale:?}] search width shrank below 180px: {search_b:?}"
                    );
                    assert!(
                        search_b.size.width <= px(396.0),
                        "[{win_w}x{win_h} {step_locale:?}] search width exceeded 396px: {search_b:?}"
                    );
                }

                assert!(
                    search_b.left() >= sidebar_btn_b.right(),
                    "[{win_w}x{win_h} {step_locale:?}] search box ({search_b:?}) overlapped sidebar toggle ({sidebar_btn_b:?})"
                );
                assert!(
                    locale_btn_b.left() > search_b.right(),
                    "[{win_w}x{win_h} {step_locale:?}] right controls ({locale_btn_b:?}) overlapped search box ({search_b:?})"
                );
                assert!(
                    inspector_btn_b.right() <= px(win_w),
                    "[{win_w}x{win_h} {step_locale:?}] btn-toggle-inspector ({inspector_btn_b:?}) overflowed window width {win_w}"
                );

                // On Windows/Linux, verify right-side controls never collide with TitleBar window-controls
                if let Some(wc) = window.try_find("window-controls") {
                    let wc_b = wc.bounds();
                    if wc_b.size.width > px(0.0) {
                        assert!(
                            inspector_btn_b.right() <= wc_b.left(),
                            "[{win_w}x{win_h} {step_locale:?}] btn-toggle-inspector ({inspector_btn_b:?}) collided with window-controls ({wc_b:?})"
                        );
                    }
                }
            });
            assert!(check.is_ok());
        }
    }

    // 2. Verify SettingsDialog persists empty proxy `""` (auto OS system proxy) instead of
    // snapping back to DEFAULT_LOCAL_PROXY, and `btn-open-logs-folder` creates logs dir safely.
    let (_temp, paths, window, _ws) = mount_isolated_workspace(cx);
    let settings_step = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        open_settings_dialog(window, cx);
        window.render_frame(cx);

        // Verify Logs button and Clear Cache button are both visible and non-overlapping
        let logs_b = window.find("btn-open-logs-folder").bounds();
        let clear_b = window.find("btn-clear-local-cache").bounds();
        assert!(logs_b.size.width > px(30.0));
        assert!(clear_b.left() >= logs_b.right());

        // Click Logs button (isolated mode creates logs_dir without launching OS Explorer/Finder)
        window.click("btn-open-logs-folder", cx);
        window.render_frame(cx);
        assert!(paths.logs_dir().is_dir());

        // Clear proxy input and save -> must persist `""` (Sys Proxy), NOT `:7897`
        window.click("settings-proxy-uri", cx);
        let select_all = if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        };
        window.press(select_all, cx);
        window.press("backspace", cx);
        window.render_frame(cx);
        assert_eq!(window.find("settings-proxy-uri").value().unwrap_or(""), "");

        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert_eq!(cx.global::<GlobalStore>().read(cx).proxy_uri.as_ref(), "");

        // Verify TitleBar occluded controls remain interactive (click toggle sidebar, focus & type search, blur)
        window.click("btn-toggle-sidebar", cx);
        window.render_frame(cx);
        window.click("btn-toggle-sidebar", cx);
        window.render_frame(cx);
        window.click("topbar-quick-search", cx);
        window.input("windows test", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("topbar-quick-search").value(),
            Some("windows test")
        );

        // Also test OpenLogsFolder global action executes cleanly in isolated mode
        window.dispatch_action(Box::new(actions::OpenLogsFolder), cx);
    });
    assert!(settings_step.is_ok());

    cx.run_until_parked();
    let persisted = outspike::storage::settings::load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load persisted settings: {e}"));
    assert_eq!(
        persisted.proxy_url, "",
        "clearing proxy in SettingsDialog must persist empty string for OS system proxy auto-detection"
    );

    // 3. Verify ZhCn SettingsDialog also keeps Logs and Clear Cache non-overlapping inside dialog width
    let zh_settings_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        open_settings_dialog(window, cx);
        window.render_frame(cx);

        let logs_b = window.find("btn-open-logs-folder").bounds();
        let clear_b = window.find("btn-clear-local-cache").bounds();
        assert!(logs_b.size.width > px(40.0));
        assert!(clear_b.left() >= logs_b.right());
        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(zh_settings_step.is_ok());
}

/// Scrolls `scroll_id` vertically until `target_id` lies cleanly inside the scroll viewport
/// (platform-independent across macOS where the Application Icon block is shown vs Windows/Linux).
fn scroll_into_view(
    window: &mut gpui_kit::Window,
    scroll_id: &'static str,
    target_id: &'static str,
    cx: &mut gpui_kit::App,
) {
    window.render_frame(cx);
    for _ in 0..16 {
        let viewport = window.find(scroll_id).bounds();
        let target = window.find(target_id).bounds();
        if window.find(target_id).visible()
            && target.top() >= viewport.top() + px(4.0)
            && target.bottom() <= viewport.bottom() - px(4.0)
        {
            return;
        }
        let delta_y = if target.top() < viewport.top() + px(12.0) {
            (viewport.top() + px(24.0) - target.top()).min(px(240.0))
        } else {
            (viewport.top() + px(24.0) - target.top()).max(px(-240.0))
        };
        window.scroll(scroll_id, ScrollDelta::Pixels(point(px(0.0), delta_y)), cx);
        window.render_frame(cx);
    }
    assert!(
        window.find(target_id).visible(),
        "element '{target_id}' did not become visible inside '{scroll_id}' after scrolling"
    );
}

#[gpui_kit::test]
fn settings_dual_page_appearance_125_scale_and_six_exit_rollback_work(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, _ws) =
        mount_isolated_workspace_with_size(cx, size(px(1120.0), px(640.0)));

    // Persist a known baseline settings.json on disk so we can assert zero premature disk writes
    let baseline = AppSettings::default();
    outspike::storage::settings::save_settings_to(&paths.settings_file_path(), &baseline)
        .unwrap_or_else(|e| panic!("seed baseline settings.json: {e}"));

    // Enable reduce motion so imperative window.close_dialog settles synchronously and fires observe_release
    cx.update(|cx| cx.set_reduce_motion(true));

    // 1. Open Settings at minimum 1120x640 viewport: check bounds, live bilingual refresh,
    //    Enter anti-accidental-close, global shortcut isolation, and Cancel rollback
    let cancel_flow = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));

        // 1a. Both Cancel & Save buttons stay fully inside 1120x640 viewport at 100%
        let cancel_b = window.find("cancel-settings").bounds();
        let save_b = window.find("save-settings").bounds();
        assert!(cancel_b.top() >= px(0.0) && cancel_b.bottom() <= px(640.0));
        assert!(save_b.top() >= px(0.0) && save_b.bottom() <= px(640.0));

        // 1b. Switch language inside Settings dialog -> updates placeholder & buttons same frame
        window.click("settings-locale-zh", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
        assert_eq!(window.find("save-settings").label(), Some("保存设置"));
        assert!(
            window
                .find("settings-api-key")
                .placeholder()
                .is_some_and(|p| p.contains("粘贴"))
        );

        // 1c. Switch to Appearance & Icon tab: Mode, Icon, Radius, and Scale are right at the top
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        assert!(window.find("mode-card-dark").visible());
        #[cfg(target_os = "macos")]
        window.click("icon-card-obsidian", cx);
        window.click("radius-opt-round", cx);
        window.click("scale-opt-125", cx);
        window.render_frame(cx);

        // 1d. Scroll down to Color Theme gallery, search "catppuccin", and press Enter -> dialog MUST remain open
        scroll_into_view(
            window,
            "settings-section-scroll",
            "settings-theme-search",
            cx,
        );
        assert!(window.find("settings-theme-search").visible());
        window.click("settings-theme-search", cx);
        window.input("catppuccin", cx);
        window.render_frame(cx);
        window.press("enter", cx);
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "pressing Enter inside SettingsDialog must NOT silently close the modal"
        );

        // 1e. Click Catppuccin Mocha card and assert live workbench preview
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-catppuccin-mocha",
            cx,
        );
        window.click("theme-card-catppuccin-mocha", cx);
        window.render_frame(cx);

        assert_eq!(Theme::global(cx).theme_name().as_ref(), "Catppuccin Mocha");
        assert_eq!(Theme::global(cx).radius, px(12.0));
        assert_eq!(Theme::global(cx).font_size, px(14.0 * 1.25));

        // Verify 125% scale + ZhCn still keeps Cancel/Save inside 1120x640 viewport with zero clip!
        let cancel_125 = window.find("cancel-settings").bounds();
        let save_125 = window.find("save-settings").bounds();
        assert!(
            cancel_125.bottom() <= px(640.0) && save_125.bottom() <= px(640.0),
            "Cancel/Save clipped at 1120x640 + 125% scale: cancel={cancel_125:?} save={save_125:?}"
        );

        // Verify global ToggleTheme / ToggleLocale shortcuts are blocked while modal is active
        window.dispatch_action(Box::new(actions::ToggleTheme), cx);
        window.dispatch_action(Box::new(actions::ToggleLocale), cx);
    });
    assert!(cancel_flow.is_ok());

    cx.run_until_parked();

    // Shortcuts dispatched while dialog was open must NOT have mutated theme/locale or written settings.json,
    // and now clicking Cancel rolls everything back to baseline
    let after_blocked_shortcuts_and_cancel = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
        assert_eq!(Theme::global(cx).theme_name().as_ref(), "Catppuccin Mocha");

        // Click Cancel -> full atomic rollback to initial_snapshot
        window.click("cancel-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(after_blocked_shortcuts_and_cancel.is_ok());

    cx.run_until_parked();

    // Assert complete state & disk rollback after Cancel (including 12px -> 6px radius reset!)
    let after_cancel = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(store.locale, Locale::En);
        assert_eq!(store.settings.theme_dark, DEFAULT_DARK_THEME_NAME);
        assert_eq!(store.settings.ui_radius, None);
        assert_eq!(store.settings.ui_scale, UiScale::Normal);
        assert_eq!(store.settings.app_icon, AppIcon::AmberIce);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            DEFAULT_DARK_THEME_NAME
        );
        assert_eq!(Theme::global(cx).radius, CONTROL_RADIUS);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
    });
    assert!(after_cancel.is_ok());

    let disk_after_cancel = load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load settings after cancel: {e}"));
    assert_eq!(disk_after_cancel, baseline);

    // 2. Test Escape key rollback path
    let esc_flow = cx.update_window(window.into(), |_, window, cx| {
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        window.click("radius-opt-round", cx);
        window.click("scale-opt-110", cx);
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-outspike-amber-ice-dark",
            cx,
        );
        window.click("theme-card-outspike-amber-ice-dark", cx);
        window.render_frame(cx);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            "Outspike Amber Ice Dark"
        );
        assert_eq!(Theme::global(cx).radius, px(12.0));
        assert_eq!(Theme::global(cx).font_size, px(14.0 * 1.10));

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            DEFAULT_DARK_THEME_NAME
        );
        assert_eq!(Theme::global(cx).radius, CONTROL_RADIUS);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
    });
    assert!(esc_flow.is_ok());

    // 3. Test imperative `window.close_dialog(cx)` rollback path (`observe_release` fallback)
    let imperative_close_flow = cx.update_window(window.into(), |_, window, cx| {
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        window.click("radius-opt-sharp", cx);
        window.click("scale-opt-110", cx);
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-outspike-indigo-dark",
            cx,
        );
        window.click("theme-card-outspike-indigo-dark", cx);
        window.render_frame(cx);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            "Outspike Indigo Dark"
        );
        assert_eq!(Theme::global(cx).radius, px(0.0));

        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(imperative_close_flow.is_ok());
    cx.run_until_parked();

    let after_imperative_close = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            DEFAULT_DARK_THEME_NAME
        );
        assert_eq!(Theme::global(cx).radius, CONTROL_RADIUS);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);
    });
    assert!(after_imperative_close.is_ok());

    // 4. Commit path: save Amber Ice Dark + Round (12px) + 125% scale + ZhCn + Obsidian icon
    //    and verify TitleBar/FilterBar stay non-overlapping at 1120x640 + 125% + ZhCn
    let commit_flow = cx.update_window(window.into(), |_, window, cx| {
        open_settings_dialog(window, cx);
        window.render_frame(cx);
        window.click("settings-locale-zh", cx);
        window.click("settings-nav-appearance", cx);
        window.render_frame(cx);
        #[cfg(target_os = "macos")]
        window.click("icon-card-obsidian", cx);
        window.click("radius-opt-round", cx);
        window.click("scale-opt-125", cx);
        scroll_into_view(
            window,
            "settings-section-scroll",
            "theme-card-outspike-amber-ice-dark",
            cx,
        );
        window.click("theme-card-outspike-amber-ice-dark", cx);
        window.render_frame(cx);
        window.click("save-settings", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));

        // Verify committed state survives dialog close
        assert_eq!(
            Theme::global(cx).theme_name().as_ref(),
            "Outspike Amber Ice Dark"
        );
        assert_eq!(Theme::global(cx).radius, px(12.0));
        assert_eq!(Theme::global(cx).font_size, px(14.0 * 1.25));

        // Verify 1120x640 + 125% + ZhCn TitleBar & FilterBar have zero overlap/clipping
        let tb = window.find("title-bar").bounds();
        let search_b = window.find("topbar-quick-search").bounds();
        let locale_b = window.find("btn-toggle-locale").bounds();
        let insp_b = window.find("btn-toggle-inspector").bounds();
        assert!(search_b.right() <= locale_b.left());
        assert!(insp_b.right() <= tb.right() + px(1.0));
        assert!(search_b.bottom() <= tb.bottom() + px(1.0));

        let f_subs = window.find("filter-select-max-subs").bounds();
        let f_mult = window.find("filter-select-min-mult").bounds();
        assert!(f_subs.size.height > FILTER_CONTROL_HEIGHT);
        assert!(f_mult.left() >= f_subs.right() || f_mult.top() >= f_subs.bottom());

        // 5. After dialog closes, global ToggleTheme (`Cmd/Ctrl+Shift+L`) flips Dark -> Light cleanly
        window.dispatch_action(Box::new(actions::ToggleTheme), cx);
    });
    assert!(commit_flow.is_ok());

    cx.run_until_parked();

    let after_toggle_theme = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!Theme::global(cx).mode.is_dark());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).settings.theme,
            ThemePreference::Light
        );
    });
    assert!(after_toggle_theme.is_ok());

    cx.run_until_parked();
    let persisted = load_settings_from(&paths.settings_file_path())
        .unwrap_or_else(|e| panic!("load committed settings.json: {e}"));
    assert_eq!(persisted.locale, Locale::ZhCn);
    assert_eq!(persisted.theme_dark, "Outspike Amber Ice Dark");
    assert_eq!(persisted.ui_radius, Some(12));
    assert_eq!(persisted.ui_scale, UiScale::ExtraLarge);
    #[cfg(target_os = "macos")]
    assert_eq!(persisted.app_icon, AppIcon::Obsidian);
}

#[gpui_kit::test]
fn workspace_thumbnail_caches_prevent_global_asset_leak_evict_lru_and_flush_on_clear(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    // Write 6 real 1280x720 PNG thumbnails to isolated cache dir
    let thumb_dir = paths.thumb_cache_dir();
    std::fs::create_dir_all(&thumb_dir).unwrap_or_else(|e| panic!("mkdir thumbs: {e}"));
    let mut outliers = Vec::with_capacity(6);
    let mut thumb_paths = Vec::with_capacity(6);
    for i in 0..6_u32 {
        let vid = format!("vid_mem_{i}");
        let p = thumb_dir.join(format!("{vid}.png"));
        let img =
            image::RgbImage::from_pixel(1280, 720, image::Rgb([30 + (i as u8) * 35, 90, 200]));
        img.save_with_format(&p, image::ImageFormat::Png)
            .unwrap_or_else(|e| panic!("write fixture thumb {vid}: {e}"));
        let mut rec = (*make_fixture_outlier(
            &vid,
            &format!("Memory Audit Video #{i}"),
            &format!("ch_mem_{i}"),
            PACK_INDIE_SAAS,
            4_000,
            240_000,
            30.0 - f64::from(i),
        ))
        .clone();
        rec.local_thumb_path = Some(p.clone());
        thumb_paths.push(p);
        outliers.push(Arc::new(rec));
    }

    // Seed all 6 cards into the Workspace and render through virtualized RadarGridView + InspectorView
    let seed_step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&outliers, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
    });
    assert!(seed_step.is_ok());
    cx.run_until_parked();

    let after_grid_decode = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let grid_cache = ws.read(cx).radar_grid_view().read(cx).thumb_cache().clone();
        let grid_state = grid_cache.read(cx);
        assert!(
            grid_state.loaded_image_count() >= 4,
            "visible grid cards must decode via RadarGridView's bounded cache"
        );
        // Every visible 1280x720 card must be downscaled to 640x360 (921,600 bytes vs 3,686,400 bytes)
        let first_res = Resource::from(thumb_paths[0].clone());
        let grid_img = grid_state
            .get_loaded(&first_res)
            .unwrap_or_else(|| panic!("first grid thumbnail must be cached"));
        assert_eq!(grid_img.size(0).width.0, 640);
        assert_eq!(grid_img.size(0).height.0, 360);

        // Inspector keeps full 1280x720 legibility for the active selected video
        let insp_cache = ws.read(cx).inspector_view().read(cx).thumb_cache().clone();
        let insp_img = insp_cache
            .read(cx)
            .get_loaded(&first_res)
            .unwrap_or_else(|| panic!("selected inspector thumbnail must be cached"));
        assert_eq!(insp_img.size(0).width.0, 1280);
        assert_eq!(insp_img.size(0).height.0, 720);
    });
    assert!(after_grid_decode.is_ok());

    // Select all 6 videos sequentially so Inspector cycles past its 4-entry LRU cap
    for outlier in &outliers {
        let pick = Arc::clone(outlier);
        let _ = cx.update_window(window.into(), |_, window, cx| {
            GlobalStore::get(cx).update(cx, |store, cx| store.select_video(Some(pick), cx));
            window.render_frame(cx);
        });
        cx.run_until_parked();
        let _ = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
        });
    }

    let verify_bounds_and_flush = cx.update_window(window.into(), |_, _window, cx| {
        let insp_cache = ws.read(cx).inspector_view().read(cx).thumb_cache().clone();
        let insp_state = insp_cache.read(cx);
        assert!(
            insp_state.len() <= INSPECTOR_THUMB_MAX_ENTRIES,
            "inspector cache len ({}) must never exceed cap ({})",
            insp_state.len(),
            INSPECTOR_THUMB_MAX_ENTRIES
        );
        assert!(
            insp_state.total_decoded_bytes() <= INSPECTOR_THUMB_MAX_BYTES,
            "inspector decoded bytes ({}) must stay <= budget ({})",
            insp_state.total_decoded_bytes(),
            INSPECTOR_THUMB_MAX_BYTES
        );
        // Oldest two videos must have been evicted from the 4-entry inspector LRU
        assert!(!insp_state.contains(&Resource::from(thumb_paths[0].clone())));
        assert!(!insp_state.contains(&Resource::from(thumb_paths[1].clone())));
        assert!(insp_state.contains(&Resource::from(thumb_paths[5].clone())));

        // Critical invariant: ZERO thumbnails may leak into GPUI's unbounded App::loading_assets
        for path in &thumb_paths {
            assert!(
                !ImageSource::from(path.clone()).is_asset_cached(cx),
                "thumbnail {} leaked into global App::loading_assets",
                path.display()
            );
        }

        // Clearing local caches emits StoreEvent::CachesCleared
        GlobalStore::get(cx).update(cx, AppStore::clear_local_caches_adopted);
    });
    assert!(verify_bounds_and_flush.is_ok());

    // After GPUI flushes StoreEvent subscribers, BOTH grid and inspector image caches must be empty
    cx.run_until_parked();
    let verify_flushed = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let grid_cache = ws.read(cx).radar_grid_view().read(cx).thumb_cache().clone();
        let insp_cache = ws.read(cx).inspector_view().read(cx).thumb_cache().clone();
        assert!(grid_cache.read(cx).is_empty());
        assert_eq!(grid_cache.read(cx).total_decoded_bytes(), 0);
        assert!(insp_cache.read(cx).is_empty());
        assert_eq!(insp_cache.read(cx).total_decoded_bytes(), 0);
    });
    assert!(verify_flushed.is_ok());
}

#[gpui_kit::test]
fn cold_start_hydration_prunes_expired_sqlite_api_cache(cx: &mut TestAppContext) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let temp_dir = TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let paths = AppPaths::from_isolated_root(temp_dir.path());
    let db_path = paths.sqlite_db_path();

    // Pre-seed one expired (>24h old) and one fresh api_cache row before AppStore boots
    let now_unix = chrono::Utc::now().timestamp();
    let conn = open_db(&db_path).unwrap_or_else(|e| panic!("open db: {e}"));
    put_api_cache_at(
        &conn,
        "stale_key",
        "videos",
        "{\"stale\":true}",
        now_unix - 100_000,
    )
    .unwrap_or_else(|e| panic!("insert stale cache: {e}"));
    put_api_cache_at(
        &conn,
        "fresh_key",
        "videos",
        "{\"fresh\":true}",
        now_unix - 60,
    )
    .unwrap_or_else(|e| panic!("insert fresh cache: {e}"));
    drop(conn);

    cx.update(|cx| {
        gpui_kit::init(cx);
        let paths_for_store = paths.clone();
        let store = cx.new(|cx| {
            let mut s = AppStore::new_with_paths(AppSettings::default(), paths_for_store, cx);
            s.set_auto_network_fetch(false);
            s
        });
        cx.set_global(GlobalStore::new(store));
    });
    cx.run_until_parked();

    let verify_conn = open_db(&db_path).unwrap_or_else(|e| panic!("reopen db: {e}"));
    // Query with an unlimited TTL (i64::MAX) to prove the expired row was physically deleted
    let stale_row = get_api_cache_at(&verify_conn, "stale_key", now_unix, i64::MAX)
        .unwrap_or_else(|e| panic!("query stale: {e}"));
    let fresh_row = get_api_cache_at(&verify_conn, "fresh_key", now_unix, i64::MAX)
        .unwrap_or_else(|e| panic!("query fresh: {e}"));
    assert!(
        stale_row.is_none(),
        "expired api_cache entries must be deleted during cold-start hydration"
    );
    assert_eq!(fresh_row.as_deref(), Some("{\"fresh\":true}"));
}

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
            store.select_video(Some(Arc::clone(&vid_a)), cx);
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
fn direct_url_inspect_bypasses_filters_reopens_inspector_and_channel_banner_watches(
    cx: &mut TestAppContext,
) {
    use outspike::states::DirectInspectBanner;
    use outspike_core::youtube_api::ChannelScoutResult;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, ws) = mount_isolated_workspace(cx);

    let big_video = make_fixture_outlier(
        "dQw4w9WgXcQ",
        "250K Creator Reference Breakdown",
        "UC_BIG_CREATOR",
        "direct_inspect",
        250_000,
        320_000,
        1.4,
    );
    let sibling_video = make_fixture_outlier(
        "sib_big_002",
        "250K Creator Normal Upload",
        "UC_BIG_CREATOR",
        "channel:UC_BIG_CREATOR",
        250_000,
        110_000,
        0.9,
    );

    let res = cx.update_window(window.into(), |_, window, cx| {
        // 1. Collapse right inspector first so we can verify direct inspect auto-reopens it
        ws.update(cx, WorkspaceView::toggle_inspector);
        window.render_frame(cx);
        assert!(!ws.read(cx).is_inspector_open());

        // 2. Pasting a YouTube URL into quick_search must NOT pollute local filters.keyword on Change
        let qs = ws.read(cx).quick_search_state().clone();
        qs.update(cx, |s, cx| {
            s.set_value("https://youtu.be/dQw4w9WgXcQ", window, cx);
        });
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).filters.keyword, "");

        // 3. Apply direct video result (250K subs, 1.4x multiplier — exceeds default 50K / 3.5x caps)
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.apply_direct_video_result(Arc::clone(&big_video), cx);
        });
    });
    assert!(res.is_ok());

    // Flush GPUI's StoreEvent subscriber queue so WorkspaceView receives OpenInspectorRequested
    cx.run_until_parked();

    let res_after_direct = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            ws.read(cx).is_inspector_open(),
            "direct video inspect must reopen collapsed right inspector automatically"
        );
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "dQw4w9WgXcQ");
            assert!(matches!(
                store.active_direct_banner,
                Some(DirectInspectBanner::Video { .. })
            ));
        }

        // 4. Apply direct @handle channel scout result -> both high-sub uploads stay visible & watchable
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.apply_direct_channel_result(
                ChannelScoutResult {
                    channel_id: "UC_BIG_CREATOR".to_owned(),
                    channel_title: "Big Creator".to_owned(),
                    channel_handle: "@bigcreator".to_owned(),
                    channel_url: "https://www.youtube.com/@bigcreator".to_owned(),
                    subs: 250_000,
                    median_views: 110_000,
                    outliers: vec![Arc::clone(&big_video), Arc::clone(&sibling_video)],
                },
                cx,
            );
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers.len(), 2);
            assert!(matches!(
                store.active_direct_banner,
                Some(DirectInspectBanner::Channel { .. })
            ));
        }

        // 5. Bookmark the 250K-sub 1.4x direct video, leave direct view, and confirm Saved Bookmarks
        // keeps it visible without being hidden by default 50K-sub / 3.5x discovery thresholds!
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.toggle_bookmark(&big_video, cx);
            store.select_discover_nav(NavTarget::AllOutliers, cx);
        });
        window.render_frame(cx);
        assert!(
            cx.global::<GlobalStore>()
                .read(cx)
                .active_direct_banner
                .is_none()
        );

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::SavedBookmarks, cx);
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "dQw4w9WgXcQ");
            assert_eq!(store.visible_outliers[0].subs, 250_000);
        }
    });
    assert!(res_after_direct.is_ok());
}

#[gpui_kit::test]
fn creator_lab_watchlist_click_recent_lookups_my_channel_and_blitz_promote_work(
    cx: &mut TestAppContext,
) {
    use chrono::TimeZone as _;
    use outspike::views::PackagingWallSort;
    use outspike_core::creator_lab::{ChannelDnaInput, analyze_channel_dna};
    use outspike_core::models::{RecentLookup, WatchedChannel};
    use outspike_storage::db::list_niche_packs;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, paths, window, ws) = mount_isolated_workspace(cx);

    let now = chrono::Utc
        .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
        .single()
        .unwrap_or_else(chrono::Utc::now);

    let build_uploads = |cid: &str, handle: &str, prefix: &str, base_views: u64| {
        let specs = [
            (
                "fresh",
                "How This Fresh App Works",
                base_views * 4,
                3.0_f64,
                "2026-12-17",
                860_u32,
            ),
            (
                "v10",
                "How This Simple App Makes $80K/Mo (Math)",
                base_views * 5,
                12.0,
                "2026-12-08",
                1_000,
            ),
            (
                "v09",
                "How This Simple App Makes $50K/Mo?",
                base_views * 4,
                22.0,
                "2026-11-28",
                960,
            ),
            (
                "v08",
                "Stop Making These 4 SaaS Mistakes (2026)",
                base_views * 18,
                32.0,
                "2026-11-18",
                1_080,
            ),
            (
                "v07",
                "How This Simple App Beats Giants",
                base_views * 5,
                42.0,
                "2026-11-08",
                940,
            ),
            (
                "v06",
                "Case Study: Pricing Breakdown",
                base_views * 4,
                52.0,
                "2026-10-29",
                920,
            ),
            (
                "v05",
                "Stop Ignoring Retention (Real Numbers)",
                base_views * 14,
                62.0,
                "2026-10-19",
                1_100,
            ),
            (
                "v04",
                "Case Study: Onboarding Audit",
                base_views,
                72.0,
                "2026-10-09",
                540,
            ),
            (
                "v03",
                "Early Channel Roadmap",
                base_views,
                82.0,
                "2026-09-29",
                500,
            ),
            (
                "v02",
                "Studio Gear Walkthrough",
                base_views / 2 + 500,
                92.0,
                "2026-09-19",
                450,
            ),
            (
                "v01",
                "First Intro Video",
                base_views / 2 + 200,
                102.0,
                "2026-09-09",
                420,
            ),
        ];
        specs
            .into_iter()
            .map(|(suffix, title, views, age, pub_at, dur)| {
                let mut o = (*make_fixture_outlier(
                    &format!("{prefix}_{suffix}"),
                    title,
                    cid,
                    &format!("channel:{cid}"),
                    16_000,
                    views,
                    5.0,
                ))
                .clone();
                o.channel_handle = handle.to_owned();
                o.views = views;
                o.likes = views / 20;
                o.age_days = age;
                o.published_at = pub_at.to_owned();
                o.duration_sec = dur;
                o.duration_fmt = outspike_core::scoring::format_duration(dur);
                o.views_per_day = (views as f64 / age.max(1.0)).round() as u64;
                o
            })
            .collect::<Vec<_>>()
    };

    let peer_profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_EMERGING_PEER".to_owned(),
            channel_handle: "@emergingpeer".to_owned(),
            channel_title: "Emerging Peer".to_owned(),
            channel_url: "https://www.youtube.com/@emergingpeer".to_owned(),
            channel_published_at: Some("2026-06-01".to_owned()),
            subs: 16_000,
            video_count: 14,
            is_self_channel: false,
            raw_uploads: build_uploads("UC_EMERGING_PEER", "@emergingpeer", "peer", 10_000),
        },
        now,
    );

    let self_profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_MY_CHANNEL".to_owned(),
            channel_handle: "@mychannel".to_owned(),
            channel_title: "My Indie Channel".to_owned(),
            channel_url: "https://www.youtube.com/@mychannel".to_owned(),
            channel_published_at: Some("2025-10-01".to_owned()),
            subs: 4_200,
            video_count: 16,
            is_self_channel: true,
            raw_uploads: build_uploads("UC_MY_CHANNEL", "@mychannel", "self", 3_000),
        },
        now,
    );

    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_creator_profile(self_profile.clone(), false, cx);
            store.seed_test_creator_profile(peer_profile.clone(), false, cx);
            store.toggle_watch_channel_entry(
                WatchedChannel {
                    channel_id: "UC_EMERGING_PEER".to_owned(),
                    channel_title: "Emerging Peer".to_owned(),
                    channel_handle: "@emergingpeer".to_owned(),
                    subs: 16_000,
                    median_views: peer_profile.median_views,
                    group_name: String::new(),
                    added_at_unix: now.timestamp(),
                },
                cx,
            );
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
        });
        window.render_frame(cx);

        // 1. Clickable Watchlist card opens Creator Lab directly (0 quota from cache)
        assert!(window.find("watch-card-UC_EMERGING_PEER").visible());
        window.click("watch-card-UC_EMERGING_PEER", cx);
        window.render_frame(cx);

        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_EMERGING_PEER".into())
        );
        assert!(window.find("center-creator-lab-pane").visible());
        assert_eq!(
            window.find("btn-creator-lab-back").bounds().size.height,
            FILTER_CONTROL_HEIGHT
        );
        assert_eq!(window.find("btn-creator-lab-back").label(), Some("Back"));
        assert!(window.find("creator-lab-self-comparison").visible());
        assert!(window.find("creator-lab-inflection-card").visible());
        assert!(window.find("creator-lab-contrast-card").visible());

        // 2. Scroll Creator Lab down to the 20-cover Packaging Wall, toggle sort, and click a cover tile
        scroll_into_view(window, "creator-lab-scroll", "wall-sort-newest", cx);
        assert!(window.find("creator-lab-packaging-wall").visible());
        window.click("wall-sort-newest", cx);
        window.render_frame(cx);
        assert_eq!(
            ws.read(cx).creator_lab_view().read(cx).wall_sort(),
            PackagingWallSort::Newest
        );
        window.click("wall-sort-views", cx);
        window.render_frame(cx);
        assert_eq!(
            ws.read(cx).creator_lab_view().read(cx).wall_sort(),
            PackagingWallSort::Views
        );

        scroll_into_view(window, "creator-lab-scroll", "wall-tile-peer_v08", cx);
        window.click("wall-tile-peer_v08", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("peer_v08")
        );

        // 3. Switch to ZhCn inside Creator Lab to verify bilingual copy renders cleanly
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);

        // 4. Verify My Channel & Recent Lookups sidebar rows render, open My Channel, then unbind -> onboarding card
        let sidebar_items = window.find_all("sidebar-item");
        assert!(
            sidebar_items
                .iter()
                .any(|item| item.label() == Some("My Channel"))
        );
        assert!(
            sidebar_items
                .iter()
                .any(|item| item.label() == Some("Recent Lookups"))
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.open_my_channel_lab(cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_MY_CHANNEL".into())
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.unbind_my_channel(cx);
            store.open_my_channel_lab(cx);
        });
        window.render_frame(cx);
        assert!(window.find("creator-lab-my-channel-onboarding").visible());

        // 5. Recent Lookups view lists saved history, uses standardized FILTER_CONTROL_HEIGHT buttons,
        // requires secondary confirmation before clearing history, and reopens a cached video at 0 quota
        let recent_vid = RecentLookup::for_video(
            "peer_v08",
            "Stop Making These 4 SaaS Mistakes (2026)",
            "18.0x · @emergingpeer",
            now.timestamp(),
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_recent_lookups(vec![recent_vid], cx);
            store.select_discover_nav(NavTarget::RecentLookups, cx);
        });
        window.render_frame(cx);
        assert!(window.find("center-recent-lookups-pane").visible());
        for btn_id in [
            "recent-filter-all",
            "recent-filter-video",
            "recent-filter-channel",
            "recent-filter-keyword",
            "btn-clear-recent-lookups",
        ] {
            assert_eq!(
                window.find(btn_id).bounds().size.height,
                FILTER_CONTROL_HEIGHT,
                "Recent Lookups header control `{btn_id}` must match canonical FILTER_CONTROL_HEIGHT"
            );
        }

        // First click on Clear opens AlertDialog without wiping history; Cancel preserves records
        window.click("btn-clear-recent-lookups", cx);
        window.render_frame(cx);
        assert!(window.find("confirm-clear-recent-lookups").visible());
        assert!(window.find("cancel-clear-recent-lookups").visible());
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).recent_lookups_count(),
            1,
            "recent lookups must NOT be cleared before secondary confirmation"
        );
        window.click("cancel-clear-recent-lookups", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).recent_lookups_count(),
            1
        );

        // Confirming clears history cleanly
        window.click("btn-clear-recent-lookups", cx);
        window.render_frame(cx);
        window.click("confirm-clear-recent-lookups", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).recent_lookups_count(),
            0
        );

        // Re-seed and verify click-to-reopen works at 0 quota
        let recent_vid_reopen = RecentLookup::for_video(
            "peer_v08",
            "Stop Making These 4 SaaS Mistakes (2026)",
            "18.0x · @emergingpeer",
            now.timestamp(),
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_recent_lookups(vec![recent_vid_reopen], cx);
        });
        window.render_frame(cx);
        window.click("recent-item-video:peer_v08", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::AllOutliers
        );
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("peer_v08")
        );

        // 6. Clicking "Lab" button in Right Teardown Inspector jumps straight to the video's Creator Lab
        window.click("insp-open-creator-lab", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).active_nav,
            NavTarget::CreatorLab("UC_EMERGING_PEER".into())
        );

        // 7. One-click promote keyword blitz via real "+ Save as Pack" banner button
        let blitz_hit = make_fixture_outlier(
            "blitz_rust_01",
            "Why Local Rust Desktop Apps Beat Electron",
            "UC_RUST_DEV",
            "custom:rust desktop",
            6_400,
            125_000,
            19.5,
        );
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(std::slice::from_ref(&blitz_hit), cx);
            store.active_custom_query = Some("rust desktop".into());
            store.active_direct_banner = None;
            store.select_discover_nav(NavTarget::AllOutliers, cx);
            store.active_custom_query = Some("rust desktop".into());
        });
        window.render_frame(cx);
        assert!(window.find("btn-save-blitz-as-pack").visible());
        window.click("btn-save-blitz-as-pack", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert!(matches!(store.active_nav, NavTarget::NichePack(_)));
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "blitz_rust_01");
        }
    });
    assert!(step1.is_ok());

    // Confirm promoted custom pack persisted to SQLite
    cx.run_until_parked();
    let conn = open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db: {e}"));
    let packs = list_niche_packs(&conn).unwrap_or_else(|e| panic!("list packs: {e}"));
    assert!(
        packs
            .iter()
            .any(|p| !p.is_builtin && p.name_en == "rust desktop")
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

        // 4. Selecting vid_b hydrates cached video_forensics_ext from isolated SQLite with 0 network
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_video(Some(Arc::clone(&arc_b)), cx);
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

fn write_solid_png(
    dir: &std::path::Path,
    name: &str,
    width: u32,
    height: u32,
    rgb: [u8; 3],
) -> std::path::PathBuf {
    let path = dir.join(name);
    let img = image::RgbImage::from_pixel(width, height, image::Rgb(rgb));
    img.save_with_format(&path, image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("failed saving fixture png {name}: {e}"));
    path
}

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

    // 1. Seed 3 videos (A auto-selected) and hydrate A from SQLite
    let step1 = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(
                &[Arc::clone(&vid_a), Arc::clone(&vid_b), Arc::clone(&vid_c)],
                cx,
            );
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
            s.select_video(Some(Arc::clone(&vid_b)), cx);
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

        // Select C (legacy forensics cached, NULL transcript) -> must also settle to Unavailable without refetching
        GlobalStore::get(cx).update(cx, |s, cx| {
            s.select_video(Some(Arc::clone(&vid_c)), cx);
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
            s.select_video(Some(Arc::clone(&vid_a)), cx);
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

#[gpui_kit::test]
fn dual_mode_radar_switcher_preserves_independent_presets_and_renders_vph_highlights(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    let mut v_fresh_big = (*make_fixture_outlier(
        "vid_fresh_big_ai",
        "New Coding Agent Benchmark Beats Everything (6h Breakout)",
        "ch_big_ai",
        PACK_TECH_AI,
        240_000,
        60_000,
        2.2,
    ))
    .clone();
    v_fresh_big.age_days = 0.25;
    v_fresh_big.age_hours = 6.0;
    v_fresh_big.views_per_hour = 10_000;
    v_fresh_big.views_per_day = 240_000;
    v_fresh_big.views_to_subs = 0.25;

    let mut v_fresh_small = (*make_fixture_outlier(
        "vid_fresh_small_ai",
        "Solo Dev Built Local MCP Tool in 48 Hours",
        "ch_small_ai",
        PACK_TECH_AI,
        8_000,
        36_000,
        7.2,
    ))
    .clone();
    v_fresh_small.age_days = 0.5;
    v_fresh_small.age_hours = 12.0;
    v_fresh_small.views_per_hour = 3_000;
    v_fresh_small.views_per_day = 72_000;
    v_fresh_small.views_to_subs = 4.5;

    let mut v_evergreen = (*make_fixture_outlier(
        "vid_evergreen_outlier",
        "How This Boring Utility App Quietly Makes $80K/Mo",
        "ch_evergreen",
        PACK_TECH_AI,
        12_000,
        540_000,
        60.0,
    ))
    .clone();
    v_evergreen.age_days = 45.0;
    v_evergreen.age_hours = 1_080.0;
    v_evergreen.views_per_hour = 500;
    v_evergreen.views_per_day = 12_000;
    v_evergreen.views_to_subs = 45.0;

    let step_dual_mode = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers(
                &[
                    Arc::new(v_fresh_big),
                    Arc::new(v_fresh_small),
                    Arc::new(v_evergreen),
                ],
                cx,
            );
        });
        window.render_frame(cx);

        // 1. Default mode is Outlier: preserves strict <=50K / >=3.5x purity (excludes 240K / 2.2x big video)
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::Outlier);
            assert_eq!(store.filters.max_subs, 50_000);
            assert!((store.filters.min_multiplier - 3.5).abs() < 0.01);
            assert_eq!(store.filters.max_age_days, 180);
            assert_eq!(store.filters.sort_by, SortBy::TeardownPriority);
            assert_eq!(store.visible_outliers.len(), 2);
            assert!(
                store
                    .visible_outliers
                    .iter()
                    .all(|v| v.video_id != "vid_fresh_big_ai"),
                "Outlier mode must exclude high-sub/low-mult fresh videos by default"
            );
        }

        // Verify mode switcher geometry obeys FILTER_CONTROL_HEIGHT and top 2-row filter bar bounds
        let switcher_b = window.find("radar-mode-switcher").bounds();
        assert_eq!(switcher_b.size.height, FILTER_CONTROL_HEIGHT);
        assert!(switcher_b.bottom() <= px(132.0));
        let subs_b = window.find("filter-select-max-subs").bounds();
        let mult_b = window.find("filter-select-min-mult").bounds();
        assert_eq!(subs_b.origin.y, mult_b.origin.y);
        assert!(mult_b.origin.x > subs_b.right());

        // Customize Outlier mode's max_subs to 15K to verify independent persistence across mode toggles
        GlobalStore::get(cx).update(cx, |store, cx| {
            let mut custom_outlier = store.filters.clone();
            custom_outlier.max_subs = 15_000;
            store.update_filters(custom_outlier, cx);
        });
        window.render_frame(cx);

        // 2. One-click switch to Fresh Breakout mode via live UI button
        window.click("btn-mode-fresh", cx);
        window.render_frame(cx);

        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert_eq!(store.filters.max_subs, UNLIMITED_MAX_SUBS);
            assert!(store.filters.min_multiplier.abs() < 0.01);
            assert_eq!(store.filters.max_age_days, 7);
            assert_eq!(store.filters.sort_by, SortBy::ViewsPerHour);
            // 45d evergreen video is excluded by 7d window; remaining 2 fresh hits sort by VPH descending
            assert_eq!(store.visible_outliers.len(), 2);
            assert_eq!(store.visible_outliers[0].video_id, "vid_fresh_big_ai");
            assert_eq!(store.visible_outliers[1].video_id, "vid_fresh_small_ai");
        }

        // <48h fresh breakout card renders both VPH surge pill and VPH velocity metric cell
        assert!(window.find("outlier-vph-pill-vid_fresh_big_ai").visible());
        assert!(window.find("outlier-velocity-vid_fresh_big_ai").visible());
        assert!(window.find("outlier-vph-pill-vid_fresh_small_ai").visible());

        // Customize Fresh Breakout to 24h + TotalViews and ensure clicking a sidebar pack does NOT clobber unlimited subs
        GlobalStore::get(cx).update(cx, |store, cx| {
            let mut fresh_custom = store.filters.clone();
            fresh_custom.max_age_days = 1;
            fresh_custom.sort_by = SortBy::TotalViews;
            store.update_filters(fresh_custom, cx);
            let tech_id: gpui_kit::SharedString = PACK_TECH_AI.into();
            store.select_niche_pack(&tech_id, cx);
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert_eq!(
                store.filters.max_subs, UNLIMITED_MAX_SUBS,
                "selecting a Niche Pack in Fresh Breakout mode must not reset unlimited subs to 50K"
            );
            assert_eq!(store.filters.max_age_days, 1);
            assert_eq!(store.filters.sort_by, SortBy::TotalViews);
        }

        // 3. Click back to Outlier mode: Outlier's own customized 15K / 180d / TeardownPriority is intact
        window.click("btn-mode-outlier", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::Outlier);
            assert_eq!(store.filters.max_subs, 15_000);
            assert_eq!(store.filters.max_age_days, 180);
            assert_eq!(store.filters.sort_by, SortBy::TeardownPriority);
        }

        // 4. Switch back to Fresh Breakout: Fresh's own customized 24h / TotalViews is intact,
        // and Reset restores Fresh Breakout's own preset (7d / unlimited / VPH) without touching Outlier!
        window.click("btn-mode-fresh", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.filters.max_age_days, 1);
            assert_eq!(store.filters.sort_by, SortBy::TotalViews);
        }
        GlobalStore::get(cx).update(cx, AppStore::reset_all_filters);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert_eq!(store.filters.max_age_days, 7);
            assert_eq!(store.filters.max_subs, UNLIMITED_MAX_SUBS);
            assert_eq!(store.filters.sort_by, SortBy::ViewsPerHour);
            assert_eq!(
                store.filters_for_mode(RadarMode::Outlier).max_subs,
                15_000,
                "resetting Fresh Breakout filters must not alter saved Outlier filters"
            );
        }

        // 5. Pack Editor exposes 1-click AI/CS/App/Startup/Business starter templates with registered Lucide icons
        let form = open_pack_editor_dialog_with_handle(None, window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.click("pack-tpl-tpl_ai_agents_radar", cx);
        window.render_frame(cx);
        let draft = form.read(cx).build_draft(None, cx);
        assert_eq!(draft.name_en, "AI Agents & Coding Tools");
        assert_eq!(draft.icon, "Sparkles");
        assert!(
            !draft.queries.is_empty(),
            "starter template must populate seed queries"
        );
        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(step_dual_mode.is_ok());
}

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

    // 1b. Verify Right Inspector fixed header Dossier menu + Prompt tab Dossier strip
    let step1 = cx.update_window(window.into(), |_, window, cx| {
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

    // 2. Check 2 videos on the center grid -> verify Compare Action Bar keeps existing buttons + Cross-Source Dossier row
    let step5 = cx.update_window(window.into(), |_, window, cx| {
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

#[gpui_kit::test]
fn step_5_1_include_long_toggle_sub_7d_fresh_survival_and_velocity_multiplier_ui_work(
    cx: &mut TestAppContext,
) {
    use outspike_core::models::{ScanParams, SearchOrder};

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    // 1. Sub-7d (6h old) surging AI breakout on a 320K-sub channel:
    //    cumulative outlier_multiplier = 0.45x (< 1.5x, previously killed!), velocity_multiplier = 42.5x!
    let mut v_sub7d_surge = (*make_fixture_outlier(
        "vid_s5_surge_6h",
        "AI Coding Agent Architecture Benchmark",
        "UC_S5_BIG_AI",
        PACK_TECH_AI,
        320_000,
        45_000,
        0.45,
    ))
    .clone();
    v_sub7d_surge.median_views = 100_000;
    v_sub7d_surge.age_hours = 6.0;
    v_sub7d_surge.age_days = 0.25;
    v_sub7d_surge.views_per_hour = 7_500;
    v_sub7d_surge.views_per_day = 180_000;
    v_sub7d_surge.views_to_subs = 0.14;
    v_sub7d_surge.velocity_multiplier = 42.5;

    // 2. >20min (34:10) deep systems breakdown with higher total views & higher VPH (`9,000/h`),
    //    but lower relative velocity_multiplier (`12.0x`) on a giant channel -> proves VelocityMultiplier sort!
    let mut v_deep_long = (*make_fixture_outlier(
        "vid_s5_long_34m",
        "34-Minute Systems Engineering Deep Breakdown",
        "UC_S5_GIANT_CS",
        PACK_TECH_AI,
        850_000,
        90_000,
        0.90,
    ))
    .clone();
    v_deep_long.duration_sec = 2_050;
    v_deep_long.duration_fmt = "34:10".to_owned();
    v_deep_long.median_views = 100_000;
    v_deep_long.age_hours = 10.0;
    v_deep_long.age_days = 0.42;
    v_deep_long.views_per_hour = 9_000;
    v_deep_long.views_per_day = 216_000;
    v_deep_long.views_to_subs = 0.11;
    v_deep_long.velocity_multiplier = 12.0;

    // 3. Low-sub 20-day evergreen outlier (`18K` subs, `8.5x` median, `9.2x` velocity_multiplier)
    let mut v_low_sub = (*make_fixture_outlier(
        "vid_s5_low_sub",
        "How This Solo Rust App Quietly Makes $40K/Month",
        "UC_S5_SMALL_DEV",
        PACK_TECH_AI,
        18_000,
        85_000,
        8.5,
    ))
    .clone();
    v_low_sub.age_hours = 480.0;
    v_low_sub.age_days = 20.0;
    v_low_sub.views_per_hour = 177;
    v_low_sub.views_per_day = 4_250;
    v_low_sub.velocity_multiplier = 9.2;

    let step = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers(
                &[
                    Arc::new(v_sub7d_surge),
                    Arc::new(v_deep_long),
                    Arc::new(v_low_sub),
                ],
                cx,
            );
        });
        window.render_frame(cx);

        // Verify `btn-filter-include-long` obeys exact FILTER_CONTROL_HEIGHT and 2-row top filter bar bounds
        let long_btn_b = window.find("btn-filter-include-long").bounds();
        assert_eq!(long_btn_b.size.height, FILTER_CONTROL_HEIGHT);
        assert!(
            long_btn_b.bottom() <= px(132.0),
            "include_long toggle must fit within compact 2-row filter bar: {long_btn_b:?}"
        );
        assert!(!cx.global::<GlobalStore>().read(cx).filters.include_long);

        // In default Outlier mode, only the <=50K / >=3.5x low-sub video is visible;
        // verify card & Inspector render velocity_multiplier selectors cleanly
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::Outlier);
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "vid_s5_low_sub");
        }
        assert!(window.find("outlier-vel-mult-vid_s5_low_sub").visible());
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-velocity-multiplier-row",
            cx,
        );
        assert!(window.find("inspector-velocity-multiplier-row").visible());

        // Switch into Fresh Breakout mode: default min_multiplier == 0.0 rescues BOTH <1.0x cumulative <24h surges!
        window.click("btn-mode-fresh", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert!(store.filters.min_multiplier.abs() < 0.01);
            assert!(!store.filters.include_long);
            // Default VPH sort puts 9,000/h (`vid_s5_long_34m`) ahead of 7,500/h (`vid_s5_surge_6h`)
            assert_eq!(store.visible_outliers.len(), 2);
            assert_eq!(store.visible_outliers[0].video_id, "vid_s5_long_34m");
            assert_eq!(store.visible_outliers[1].video_id, "vid_s5_surge_6h");
        }
        assert!(window.find("outlier-vel-mult-vid_s5_surge_6h").visible());
        assert!(window.find("outlier-vel-mult-vid_s5_long_34m").visible());

        // Click `btn-filter-include-long` in Fresh Breakout mode -> enables include_long + shows Reset button
        window.click("btn-filter-include-long", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert!(store.filters.include_long);
            assert!(
                !store.filters_for_mode(RadarMode::Outlier).include_long,
                "toggling include_long in FreshBreakout must not mutate Outlier mode's state"
            );
            let pack = store
                .active_pack()
                .unwrap_or_else(|| panic!("expected active pack"));
            let scan_params = ScanParams::for_pack_with_mode(
                &pack,
                store.radar_mode,
                &store.filters,
                store.search_lang.as_ref(),
            );
            assert_eq!(scan_params.search_order, SearchOrder::ViewCount);
            assert!(scan_params.include_long);
        }
        assert!(window.find("filter-bar-reset").visible());
        assert!(
            window.find("filter-select-sort").bounds().bottom() <= px(132.0),
            "filter-select-sort must stay inside 2-row filter bar even when Reset is visible"
        );

        // Sort by VelocityMultiplier: 42.5x (`vid_s5_surge_6h`) jumps ahead of 12.0x (`vid_s5_long_34m`)!
        GlobalStore::get(cx).update(cx, |store, cx| {
            let mut next = store.filters.clone();
            next.sort_by = SortBy::VelocityMultiplier;
            store.update_filters(next, cx);
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers[0].video_id, "vid_s5_surge_6h");
            assert_eq!(store.visible_outliers[1].video_id, "vid_s5_long_34m");
        }

        // Click `vid_s5_surge_6h` and verify Inspector Math tab renders `inspector-velocity-multiplier-row`
        window.click("outlier-card-vid_s5_surge_6h", cx);
        window.render_frame(cx);
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-velocity-multiplier-row",
            cx,
        );
        assert!(window.find("inspector-velocity-multiplier-row").visible());

        // Switch to ZhCn and verify `btn-filter-include-long` still fits strictly inside 2-row filter bar (`<= 132px`)
        window.click("btn-toggle-locale", cx);
        window.render_frame(cx);
        let zh_long_b = window.find("btn-filter-include-long").bounds();
        assert_eq!(zh_long_b.size.height, FILTER_CONTROL_HEIGHT);
        assert!(zh_long_b.bottom() <= px(132.0));

        // Reset restores include_long = false and SortBy::ViewsPerHour
        window.click("filter-bar-reset", cx);
        window.render_frame(cx);
        assert!(!cx.global::<GlobalStore>().read(cx).filters.include_long);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).filters.sort_by,
            SortBy::ViewsPerHour
        );

        // Restore English locale
        window.click("btn-toggle-locale", cx);
        window.render_frame(cx);
    });
    assert!(step.is_ok());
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

        // Hot-switch EN <-> ZhCn and verify badges render cleanly in both locales
        window.click("btn-toggle-locale", cx);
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
        window.click("btn-toggle-locale", cx);
        window.render_frame(cx);
    });
    assert!(res.is_ok());
}

#[gpui_kit::test]
fn step_5_3_mode_context_banner_pack_editor_seed_toggles_and_compact_table_view(
    cx: &mut TestAppContext,
) {
    use image::{ImageFormat, Rgb, RgbImage};
    use outspike::core::models::{RadarViewMode, ScanParams};
    use outspike::states::PoolSourceKind;
    use outspike::storage::db::commit_scan_results_at;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (temp_dir, paths, window, workspace) = mount_isolated_workspace(cx);

    // Prepare 20 real local PNG thumbnail fixtures so Compact Table tests 15--20 visible rows + BoundedImageCache
    let thumb_paths: Vec<std::path::PathBuf> = (0..20)
        .map(|ix| {
            let p = temp_dir.path().join(format!("s53_thumb_{ix:02}.png"));
            let img = RgbImage::from_pixel(
                320,
                180,
                Rgb([
                    24 + (ix as u8) * 8,
                    96,
                    210_u8.saturating_sub((ix as u8) * 4),
                ]),
            );
            img.save_with_format(&p, ImageFormat::Png)
                .unwrap_or_else(|e| panic!("write s53 png fixture {ix}: {e}"));
            p
        })
        .collect();

    let seeded_twenty: Vec<Arc<VideoOutlier>> = (0..20)
        .map(|ix| {
            let vid = format!("vid_s53_row_{ix:02}");
            let cid = format!("UC_S53_CH_{ix:02}");
            let mut base = (*make_fixture_outlier(
                &vid,
                &format!("Step 5.3 Breakout Case #{ix:02}: High-VPH Architecture"),
                &cid,
                PACK_TECH_AI,
                8_000 + (ix as u64) * 2_000,
                60_000 + (ix as u64) * 15_000,
                4.0 + (ix as f64) * 0.5,
            ))
            .clone();
            let hours = 6.0 + (ix as f64) * 6.0;
            base.age_hours = hours;
            base.age_days = hours / 24.0;
            base.views_per_hour = (base.views as f64 / hours).round() as u64;
            base.velocity_multiplier = 2.2 + ((19 - ix) as f64) * 0.4;
            base.local_thumb_path = Some(thumb_paths[ix].clone());
            Arc::new(base)
        })
        .collect();

    // Pre-commit a fresh SQLite cache snapshot for `(PACK_TECH_AI, FreshBreakout, 7d)` so clicking
    // `btn-context-scan-mode` verifies 0-unit SQLite cache hydration and provenance transition end-to-end.
    let tech_builtin = outspike::core::niche_presets::find_builtin_pack(PACK_TECH_AI)
        .unwrap_or_else(|| panic!("PACK_TECH_AI builtin must exist"));
    let fresh_default_filters = RadarMode::FreshBreakout.default_filter_spec();
    let fresh_params = ScanParams::for_pack_with_mode(
        &tech_builtin,
        RadarMode::FreshBreakout,
        &fresh_default_filters,
        "en",
    );
    let fresh_cache_key =
        fresh_params.pack_scan_cache_key(&tech_builtin, RadarMode::FreshBreakout, "en");
    let now_utc = chrono::Utc::now();
    {
        let conn =
            open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open isolated db: {e}"));
        commit_scan_results_at(&conn, &fresh_cache_key, &seeded_twenty, &[], now_utc)
            .unwrap_or_else(|e| panic!("commit fresh 7d snapshot: {e}"));
    }

    // 1. Seed initial 90d merged pool & verify Mode Context Bar transitions (`90d 低粉合并池` -> `~660` -> `0 点缓存命中` -> `最新 7d 实扫结果`)
    let step_ctx_1 = cx.update_window(window.into(), |_, window, cx| {
        let pack_id: gpui::SharedString = PACK_TECH_AI.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.quota.used_units = 660;
            store.seed_test_outliers(&seeded_twenty, cx);
            store.select_niche_pack(&pack_id, cx);
        });
        window.render_frame(cx);

        for selector in [
            "radar-mode-context-bar",
            "radar-context-pool-badge",
            "radar-context-freshness",
            "radar-context-quota-pill",
            "btn-context-scan-mode",
            "radar-view-switcher",
            "btn-view-grid",
            "btn-view-table",
        ] {
            assert!(
                window.find(selector).visible(),
                "expected {selector} to be visible in center discovery workbench"
            );
        }

        // Before switching mode, pool is classified as `90d Low-Sub Merged Pool`
        let ctx_outlier = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected active_discovery_context on NichePack"));
        assert!(matches!(
            ctx_outlier.pool_source,
            PoolSourceKind::MergedOrMismatchedPool { .. }
        ));
        assert_eq!(
            ctx_outlier.source_badge_label(Locale::ZhCn),
            "90d 低粉合并池"
        );

        // Switch to Fresh Breakout (7d, order=viewCount, Top-45 guardrail): uncached estimate = ~660 units
        window.click("btn-mode-fresh", cx);
        window.render_frame(cx);
        let ctx_fresh_uncached = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected active_discovery_context in FreshBreakout"));
        assert_eq!(ctx_fresh_uncached.radar_mode, RadarMode::FreshBreakout);
        assert!(!ctx_fresh_uncached.quota_estimate.cache_hit);
        assert_eq!(ctx_fresh_uncached.quota_estimate.estimated_units, 660);
        assert_eq!(
            ctx_fresh_uncached
                .quota_estimate
                .format_with_remaining(Locale::ZhCn),
            "~660 点 · 剩余 9,340 点"
        );

        // Register the SQLite snapshot timestamp -> estimate switches to 0-unit cache hit, then click scan CTA!
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_pack_scan_snapshot(
                fresh_cache_key.clone(),
                now_utc.timestamp(),
                None,
                cx,
            );
        });
        window.render_frame(cx);
        let ctx_fresh_cached = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected cached discovery context"));
        assert!(ctx_fresh_cached.quota_estimate.cache_hit);
        assert_eq!(ctx_fresh_cached.quota_estimate.estimated_units, 0);
        assert_eq!(
            ctx_fresh_cached
                .quota_estimate
                .format_compact_cost(Locale::ZhCn),
            "0 点缓存命中"
        );

        window.click("btn-context-scan-mode", cx);
        window.render_frame(cx);
    });
    assert!(step_ctx_1.is_ok());

    cx.run_until_parked();

    let step_ctx_2 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let ctx_loaded = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected loaded discovery context"));
        assert!(ctx_loaded.is_exact_mode_loaded());
        assert_eq!(
            ctx_loaded.source_badge_label(Locale::ZhCn),
            "最新 7d 实扫结果"
        );
        assert_eq!(
            ctx_loaded.source_badge_label(Locale::En),
            "Latest 7d Live Scan"
        );
    });
    assert!(step_ctx_2.is_ok());

    // 2. Pack Editor Per-Seed Enable/Pause Toggles, Live Quota Preview & BC-07 Stability
    let step_pack_editor = cx.update_window(window.into(), |_, window, cx| {
        let form = open_pack_editor_dialog_with_handle(None, window, cx);
        window.render_frame(cx);

        window.click("pack-tpl-tpl_ai_agents_radar", cx);
        window.render_frame(cx);

        let queries_entity_id = form.read(cx).queries_state().entity_id();
        assert!(window.find("pack-editor-seed-toggles").visible());
        assert!(window.find("pack-editor-quota-preview").visible());
        for ix in 0..5 {
            let toggle_id = gpui::SharedString::from(format!("pack-seed-toggle-{ix}"));
            assert!(window.find(toggle_id).visible());
        }

        let est_before = form.read(cx).current_quota_estimate(cx);
        assert_eq!(est_before.total_seed_count, 5);
        assert_eq!(est_before.enabled_seed_count, 5);

        // Pause 2 individual seed phrases (`1` and `3`) across multiple redraws (BC-07 check)
        window.click("pack-seed-toggle-1", cx);
        window.render_frame(cx);
        window.click("pack-seed-toggle-3", cx);
        window.render_frame(cx);
        window.render_frame(cx);

        assert_eq!(
            form.read(cx).queries_state().entity_id(),
            queries_entity_id,
            "BC-07: TextareaState entity must remain stable across per-seed toggle redraws"
        );
        let est_after = form.read(cx).current_quota_estimate(cx);
        assert_eq!(est_after.total_seed_count, 5);
        assert_eq!(est_after.enabled_seed_count, 3);
        assert!(est_after.estimated_units < est_before.estimated_units);

        let draft_before_save = form.read(cx).build_draft(None, cx);
        assert_eq!(
            draft_before_save.queries.len(),
            5,
            "pausing seeds must never delete original phrases from queries"
        );
        assert_eq!(draft_before_save.disabled_queries.len(), 2);

        window.click("save-pack-editor", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(step_pack_editor.is_ok());

    cx.run_until_parked();

    // Verify custom pack persisted both 5 original queries and 2 disabled queries in SQLite
    {
        let conn =
            open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db check: {e}"));
        let saved_custom = list_niche_packs(&conn)
            .unwrap_or_else(|e| panic!("list_niche_packs: {e}"))
            .into_iter()
            .find(|p| !p.is_builtin)
            .unwrap_or_else(|| panic!("expected saved custom pack in SQLite"));
        assert_eq!(saved_custom.queries.len(), 5);
        assert_eq!(saved_custom.disabled_queries.len(), 2);
        assert_eq!(saved_custom.enabled_query_count(), 3);
    }

    // 3. Grid vs 120Hz Virtualized Compact Leaderboard Table (15--20 visible rows, BoundedImageCache, selection/compare/bookmark)
    let step_table_1 = cx.update_window(window.into(), |_, window, cx| {
        let pack_id: gpui::SharedString = PACK_TECH_AI.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_niche_pack(&pack_id, cx);
        });
        window.render_frame(cx);

        assert_eq!(
            cx.global::<GlobalStore>().read(cx).radar_view_mode,
            RadarViewMode::Grid
        );
        assert!(window.find("outlier-card-vid_s53_row_00").visible());

        // Switch to Compact Leaderboard Table
        window.click("btn-view-table", cx);
        window.render_frame(cx);
        window.render_frame(cx);

        assert_eq!(
            cx.global::<GlobalStore>().read(cx).radar_view_mode,
            RadarViewMode::CompactTable
        );
        assert!(window.find("radar-table-header").visible());

        let visible_table_rows = (0..20)
            .filter(|ix| {
                let sel = gpui::SharedString::from(format!("table-row-vid_s53_row_{ix:02}"));
                window.find_all(sel.clone()).len() == 1 && window.find(sel).visible()
            })
            .count();
        assert!(
            (15..=20).contains(&visible_table_rows),
            "Compact Leaderboard Table must display 15--20 rows on a single screen (got {visible_table_rows})"
        );

        // Sort by Velocity Multiplier via clickable table column header
        window.click("radar-th-vel-mult", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).filters.sort_by,
            SortBy::VelocityMultiplier
        );

        // Click row to select & sync Right Teardown Inspector
        window.click("table-row-vid_s53_row_03", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("vid_s53_row_03")
        );

        // Check 2 videos for Topic Compare & toggle Bookmark without clobbering selected_video
        window.click("table-cmp-vid_s53_row_01", cx);
        window.click("table-cmp-vid_s53_row_02", cx);
        window.click("table-bm-vid_s53_row_01", cx);
        window.render_frame(cx);

        assert!(window.find("compare-action-bar").visible());
        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(store.compare_selected_ids.len(), 2);
        assert_eq!(store.saved_bookmarks_count(), 1);
        assert_eq!(
            store.selected_video.as_ref().map(|v| v.video_id.as_str()),
            Some("vid_s53_row_03"),
            "compare/bookmark clicks inside table row must stop propagation and preserve active selection"
        );
    });
    assert!(step_table_1.is_ok());

    // Wait for backgroundBoundedImageCache decoding of table micro-thumbnails and assert zero global leak
    cx.run_until_parked();
    let step_table_cache_and_bilingual = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let grid_entity = workspace.read(cx).radar_grid_view().clone();
        let cache_entity = grid_entity.read(cx).thumb_cache().clone();
        assert!(
            cache_entity.read(cx).loaded_image_count() > 0,
            "Compact Table micro-thumbnails must decode through RadarGridView's BoundedImageCache"
        );
        for p in &thumb_paths {
            assert!(
                !ImageSource::from(p.clone()).is_asset_cached(cx),
                "micro-thumbnail {} leaked into unbounded global App::loading_assets!",
                p.display()
            );
        }

        // Hot-switch En <-> ZhCn across both Compact Table and Grid views without panic
        window.click("btn-toggle-locale", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
        assert!(window.find("radar-mode-context-bar").visible());
        assert!(window.find("radar-table-header").visible());

        window.click("btn-view-grid", cx);
        window.render_frame(cx);
        assert!(window.find("outlier-card-vid_s53_row_00").visible());

        window.click("btn-view-table", cx);
        window.render_frame(cx);
        assert!(window.find("table-row-vid_s53_row_00").visible());

        window.click("btn-toggle-locale", cx);
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::En);
    });
    assert!(step_table_cache_and_bilingual.is_ok());

    // 4. 1120x640 Minimum Window Width Layout Fit Verification (both left sidebar & right inspector open)
    let (_narrow_tmp, _narrow_paths, narrow_win, _narrow_ws) =
        mount_isolated_workspace_with_size(cx, size(px(1120.0), px(640.0)));
    let narrow_check = cx.update_window(narrow_win.into(), |_, window, cx| {
        let pack_id: gpui::SharedString = PACK_TECH_AI.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&seeded_twenty[..6], cx);
            store.select_niche_pack(&pack_id, cx);
            store.set_radar_view_mode(RadarViewMode::CompactTable, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        let pane_bounds = window.find("center-radar-pane").bounds();
        let context_bar_bounds = window.find("radar-mode-context-bar").bounds();
        let scan_btn_bounds = window.find("btn-context-scan-mode").bounds();
        let row_bounds = window.find("table-row-vid_s53_row_00").bounds();

        assert!(
            scan_btn_bounds.right() <= pane_bounds.right() + px(1.5),
            "1120px min-width: mode context scan button ({scan_btn_bounds:?}) must not overflow center pane ({pane_bounds:?})"
        );
        assert!(
            context_bar_bounds.size.width <= pane_bounds.size.width + px(1.5),
            "1120px min-width: mode context bar must fit inside center pane"
        );
        assert!(
            row_bounds.right() <= pane_bounds.right() + px(1.5),
            "1120px min-width: compact table row ({row_bounds:?}) must fit inside 464px center pane ({pane_bounds:?}) without horizontal overflow"
        );
    });
    assert!(narrow_check.is_ok());
}
