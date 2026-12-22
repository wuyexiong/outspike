use chrono::{TimeZone, Utc};
use outspike_core::{
    i18n::Locale,
    models::{
        ChannelRecentUpload, ContentStyle, HotComment, NichePack, QuotaSpendEntry, SourceMode,
        TranscriptSegment, VideoOutlier, WatchedChannel,
    },
    niche_presets::{PACK_INDIE_SAAS, PACK_PETS_ANIMALS},
    youtube_api::{DEFAULT_LOCAL_PROXY, build_proxied_agent},
};
use outspike_storage::{
    StorageError,
    db::{
        clear_all_api_cache, commit_scan_results_at, delete_custom_niche_pack, get_api_cache_at,
        get_niche_pack, is_channel_watched, is_outlier_bookmarked, list_bookmarked_outliers,
        list_niche_packs, list_watched_channels, load_cached_pack_outliers_at,
        load_teardown_materials, open_db, purge_expired_api_cache, put_api_cache_at,
        read_pt_quota_at, record_quota_spend_at, remove_watched_channel, reset_builtin_niche_packs,
        save_hot_comments, save_transcript, seed_builtin_niche_packs, set_outlier_bookmarked,
        upsert_custom_niche_pack, upsert_watched_channel,
    },
    paths::AppPaths,
    secrets::{
        SecretSource, VAULT_ENVELOPE_PREFIX, delete_youtube_api_key_with_paths,
        read_persisted_youtube_api_key_with_paths, read_youtube_api_key_with_paths,
        read_youtube_api_key_with_paths_and_env, read_youtube_api_key_with_source_and_env,
        write_youtube_api_key_with_paths,
    },
    settings::{
        AppIcon, AppSettings, DEFAULT_DARK_THEME_NAME, DEFAULT_LIGHT_THEME_NAME, MAX_UI_RADIUS_PX,
        ThemePreference, UiScale, WindowGeometry, load_settings_from, save_settings_to,
    },
    thumb_cache::cache_thumbnails_concurrently,
};
use std::{
    ffi::OsStr,
    io::{Read as _, Write as _},
    net::TcpListener,
    sync::Arc,
};
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_test_outlier(video_id: &str, channel_id: &str, thumb_url: &str) -> Arc<VideoOutlier> {
    Arc::new(VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: format!("Outlier Case Study {video_id}"),
        description: "Forensic teardown sample".to_owned(),
        channel_id: channel_id.to_owned(),
        channel_title: "Rough Cut Pete".to_owned(),
        channel_handle: "@roughcutpete".to_owned(),
        channel_url: "https://www.youtube.com/@roughcutpete".to_owned(),
        published_at: "2026-12-10".to_owned(),
        age_days: 7.0,
        age_hours: 168.0,
        duration_sec: 969,
        duration_fmt: "16:09".to_owned(),
        views: 1_890_000,
        likes: 74_000,
        comments: 4_100,
        views_per_day: 270_000,
        views_per_hour: 11_250,
        thumbnail_url: thumb_url.to_owned(),
        local_thumb_path: None,
        pack_id: PACK_INDIE_SAAS.to_owned(),
        lane_label: "Indie SaaS & Apps".to_owned(),
        matched_query: "how this simple app makes month".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs: 10_500,
        channel_video_count: 19,
        median_views: 7_660,
        recent_longform_count: 12,
        outlier_multiplier: 246.74,
        velocity_multiplier: 246.74,
        views_to_subs: 180.0,
        is_consistent_winner: false,
        effective_outlier_score: 246.74,
        teardown_priority_score: 283.75,
        recent_uploads: vec![ChannelRecentUpload {
            video_id: "b1".to_owned(),
            title: "Earlier upload".to_owned(),
            views: 7_660,
            duration_sec: 610,
            published_at: "2026-11-20".to_owned(),
        }],
        is_bookmarked: false,
    })
}

#[test]
fn isolated_app_paths_resolve_cleanly_from_override() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::resolve_with_override(Some(temp.path().as_os_str()));
    assert!(paths.is_isolated);
    assert_eq!(paths.config_dir, temp.path());
    assert!(paths.sqlite_db_path().starts_with(temp.path()));
    assert!(paths.settings_file_path().starts_with(temp.path()));
    assert!(paths.fallback_secret_file_path().starts_with(temp.path()));
    assert!(paths.thumb_cache_dir().starts_with(temp.path()));
    paths.ensure_dirs()?;
    assert!(paths.thumb_cache_dir().is_dir());

    let prod_paths = AppPaths::resolve_with_override(Some(OsStr::new("")));
    assert!(!prod_paths.is_isolated);
    Ok(())
}

#[test]
fn sqlite_six_tables_wal_and_niche_pack_crud_work_idempotently() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    let conn = open_db(&paths.sqlite_db_path())?;

    let journal_mode: String = conn.query_row("PRAGMA journal_mode;", [], |r| r.get(0))?;
    assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

    // Verify all SQLite tables exist (v1 + v2 Creator Lab & Recent Lookups)
    let expected_tables = [
        "api_cache",
        "channel_dna_profiles",
        "niche_packs",
        "quota_ledger",
        "recent_lookups",
        "saved_outliers",
        "teardown_materials",
        "video_study_notes",
        "watched_channels",
    ];
    for table in expected_tables {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )?;
        assert_eq!(count, 1, "missing table {table}");
    }

    // Verify 9 built-in packs seeded idempotently AND stale built-in queries_json auto-syncs on upgrade
    let packs = list_niche_packs(&conn)?;
    assert_eq!(packs.len(), 9);
    assert_eq!(seed_builtin_niche_packs(&conn)?, 0);
    conn.execute(
        "UPDATE niche_packs SET queries_json = '[\"legacy_v1_query\"]' WHERE id = ?1 AND is_builtin = 1",
        [PACK_PETS_ANIMALS],
    )?;
    assert_eq!(seed_builtin_niche_packs(&conn)?, 0);
    let upgraded_pets = get_niche_pack(&conn, PACK_PETS_ANIMALS)?.ok_or("pets_animals upgraded")?;
    assert!(
        upgraded_pets.queries.len() >= 6
            && upgraded_pets.queries.iter().all(|q| q != "legacy_v1_query"),
        "seed_builtin_niche_packs must auto-upgrade stale built-in queries_json on DB open"
    );

    let pets = get_niche_pack(&conn, PACK_PETS_ANIMALS)?.ok_or("pets_animals seeded")?;
    assert_eq!(pets.icon, "PawPrint");
    assert!(pets.is_builtin);

    // Built-in pack cannot be deleted or overwritten by custom pack CRUD
    assert!(!delete_custom_niche_pack(&conn, PACK_PETS_ANIMALS)?);
    let illegal_overwrite = NichePack {
        id: PACK_PETS_ANIMALS.to_owned(),
        name_en: "Hacked".to_owned(),
        name_zh: "篡改".to_owned(),
        icon: "Rocket".to_owned(),
        queries: vec!["test".to_owned()],
        disabled_queries: Vec::new(),
        default_lang: "en".to_owned(),
        default_max_subs: 10_000,
        is_builtin: false,
        sort_order: 1,
    };
    assert!(upsert_custom_niche_pack(&conn, &illegal_overwrite).is_err());

    // Create, update, and delete custom Niche Pack
    let mut custom = NichePack {
        id: "coffee_roasting".to_owned(),
        name_en: "Specialty Coffee".to_owned(),
        name_zh: "精品咖啡烘焙".to_owned(),
        icon: "Sparkles".to_owned(),
        queries: vec![
            "espresso setup mistakes".to_owned(),
            "home coffee roasting breakdown".to_owned(),
        ],
        disabled_queries: Vec::new(),
        default_lang: "en".to_owned(),
        default_max_subs: 30_000,
        is_builtin: false,
        sort_order: 110,
    };
    upsert_custom_niche_pack(&conn, &custom)?;
    assert_eq!(list_niche_packs(&conn)?.len(), 10);

    custom.default_max_subs = 20_000;
    upsert_custom_niche_pack(&conn, &custom)?;
    let loaded_custom = get_niche_pack(&conn, "coffee_roasting")?.ok_or("custom pack exists")?;
    assert_eq!(loaded_custom.default_max_subs, 20_000);
    assert!(!loaded_custom.is_builtin);

    // Resetting built-ins preserves user custom pack
    reset_builtin_niche_packs(&conn)?;
    assert_eq!(list_niche_packs(&conn)?.len(), 10);

    assert!(delete_custom_niche_pack(&conn, "coffee_roasting")?);
    assert_eq!(list_niche_packs(&conn)?.len(), 9);
    Ok(())
}

#[test]
fn pacific_time_quota_ledger_resets_across_pst_and_pdt_midnights() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    let conn = open_db(&paths.sqlite_db_path())?;

    // Winter PST (UTC-8): 2026-12-18 07:50:00 UTC == 2026-12-17 23:50:00 PST
    let before_midnight_utc = Utc
        .with_ymd_and_hms(2026, 12, 18, 7, 50, 0)
        .single()
        .ok_or("valid utc")?;
    record_quota_spend_at(&conn, "search", 100, before_midnight_utc)?;
    record_quota_spend_at(&conn, "videos", 4, before_midnight_utc)?;

    let status_before = read_pt_quota_at(&conn, before_midnight_utc)?;
    assert_eq!(status_before.pt_date, "2026-12-17");
    assert_eq!(status_before.used_units, 104);
    assert_eq!(status_before.remaining_units(), 9_896);
    assert_eq!(status_before.seconds_until_reset, 600);

    // 11 minutes later: 2026-12-18 08:01:00 UTC == 2026-12-18 00:01:00 PST (new PT day -> auto reset to 0!)
    let after_midnight_utc = Utc
        .with_ymd_and_hms(2026, 12, 18, 8, 1, 0)
        .single()
        .ok_or("valid utc")?;
    let status_after = read_pt_quota_at(&conn, after_midnight_utc)?;
    assert_eq!(status_after.pt_date, "2026-12-18");
    assert_eq!(status_after.used_units, 0);
    assert_eq!(status_after.remaining_units(), 10_000);

    // Summer PDT (UTC-7): 2026-07-10 06:55:00 UTC == 2026-07-09 23:55:00 PDT
    let pdt_late_utc = Utc
        .with_ymd_and_hms(2026, 7, 10, 6, 55, 0)
        .single()
        .ok_or("valid pdt utc")?;
    record_quota_spend_at(&conn, "search", 200, pdt_late_utc)?;
    let pdt_status = read_pt_quota_at(&conn, pdt_late_utc)?;
    assert_eq!(pdt_status.pt_date, "2026-07-09");
    assert_eq!(pdt_status.used_units, 200);
    assert_eq!(pdt_status.seconds_until_reset, 300);

    let pdt_next_day_utc = Utc
        .with_ymd_and_hms(2026, 7, 10, 7, 0, 5)
        .single()
        .ok_or("valid pdt next day")?;
    let pdt_reset_status = read_pt_quota_at(&conn, pdt_next_day_utc)?;
    assert_eq!(pdt_reset_status.pt_date, "2026-07-10");
    assert_eq!(pdt_reset_status.used_units, 0);
    Ok(())
}

#[test]
fn api_cache_ttl_bookmarks_watchlist_and_teardown_materials_persist() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    let conn = open_db(&paths.sqlite_db_path())?;

    // 1. 24h api_cache hit & expiration
    let t0 = 1_765_000_000_i64;
    put_api_cache_at(&conn, "search?q=saas", "search", r#"{"items":[]}"#, t0)?;
    assert!(get_api_cache_at(&conn, "search?q=saas", t0 + 3_600, 86_400)?.is_some());
    assert!(get_api_cache_at(&conn, "search?q=saas", t0 + 86_401, 86_400)?.is_none());
    assert_eq!(purge_expired_api_cache(&conn, t0 + 90_000, 86_400)?, 1);

    // 2. commit_scan_results + bookmark preservation across re-scans
    let scan_dt = Utc
        .with_ymd_and_hms(2026, 12, 17, 18, 0, 0)
        .single()
        .ok_or("valid dt")?;
    let v1 = make_test_outlier("vid_1", "UC_1", "https://example.com/1.jpg");
    let v2 = make_test_outlier("vid_2", "UC_2", "https://example.com/2.jpg");
    let spends = vec![QuotaSpendEntry {
        endpoint: "search".to_owned(),
        units: 100,
        created_at_unix: scan_dt.timestamp(),
    }];

    commit_scan_results_at(
        &conn,
        PACK_INDIE_SAAS,
        &[Arc::clone(&v1), Arc::clone(&v2)],
        &spends,
        scan_dt,
    )?;

    // Bookmark vid_1, then re-commit unbookmarked scan snapshot -> bookmark flag must survive!
    set_outlier_bookmarked(&conn, &v1, true)?;
    assert!(is_outlier_bookmarked(&conn, "vid_1")?);
    commit_scan_results_at(
        &conn,
        PACK_INDIE_SAAS,
        &[Arc::clone(&v1), Arc::clone(&v2)],
        &[],
        scan_dt,
    )?;
    assert!(is_outlier_bookmarked(&conn, "vid_1")?);
    assert_eq!(list_bookmarked_outliers(&conn)?.len(), 1);

    let cached_pack =
        load_cached_pack_outliers_at(&conn, PACK_INDIE_SAAS, scan_dt.timestamp() + 120, 86_400)?
            .ok_or("24h pack cache hit")?;
    assert_eq!(cached_pack.len(), 2);
    assert!(cached_pack[0].is_bookmarked);
    assert!(!cached_pack[1].is_bookmarked);

    // 3. Watchlist CRUD
    let watched = WatchedChannel {
        channel_id: "UC_1".to_owned(),
        channel_title: "Rough Cut Pete".to_owned(),
        channel_handle: "@roughcutpete".to_owned(),
        subs: 10_500,
        median_views: 7_660,
        group_name: String::new(),
        added_at_unix: scan_dt.timestamp(),
    };
    upsert_watched_channel(&conn, &watched)?;
    assert!(is_channel_watched(&conn, "UC_1")?);
    assert_eq!(list_watched_channels(&conn)?.len(), 1);
    assert!(remove_watched_channel(&conn, "UC_1")?);
    assert!(!is_channel_watched(&conn, "UC_1")?);

    // 4. Teardown Materials partial upserts (comments first, transcript second -> both retained)
    assert!(outspike_storage::db::load_cached_teardown_record(&conn, "vid_1")?.is_none());
    save_hot_comments(
        &conn,
        "vid_1",
        &[HotComment {
            comment_id: "hc_1".to_owned(),
            author: "Alex".to_owned(),
            text: "Pure gold breakdown.".to_owned(),
            like_count: 880,
            reply_count: 12,
            published_at: "2026-12-11".to_owned(),
        }],
    )?;
    let partial_rec = outspike_storage::db::load_cached_teardown_record(&conn, "vid_1")?
        .ok_or("partial record cached")?;
    assert!(partial_rec.comments.is_some());
    assert!(partial_rec.transcript.is_none());

    save_transcript(
        &conn,
        "vid_1",
        &[
            TranscriptSegment::new(0.0, 4.0, "Hook line inside 45 seconds."),
            TranscriptSegment::new(52.0, 5.0, "Main body evidence."),
        ],
    )?;

    let full_rec = outspike_storage::db::load_cached_teardown_record(&conn, "vid_1")?
        .ok_or("full record cached")?;
    assert_eq!(full_rec.comments.as_ref().map(Vec::len), Some(1));
    assert_eq!(full_rec.transcript.as_ref().map(Vec::len), Some(2));

    let mats = load_teardown_materials(&conn, "vid_1")?.ok_or("materials cached")?;
    assert_eq!(mats.comments.len(), 1);
    assert_eq!(mats.transcript.len(), 2);
    assert!(mats.transcript[0].is_golden_hook);
    assert!(!mats.transcript[1].is_golden_hook);

    assert!(clear_all_api_cache(&conn)? >= 1);
    Ok(())
}

#[test]
fn secrets_fallback_0600_atomic_settings_and_concurrent_thumb_cache_work() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());

    // 1. Isolated AES-256-GCM 0600 secret vault (zero plaintext on disk, zero macOS Keychain prompt!)
    assert!(matches!(
        read_youtube_api_key_with_paths_and_env(&paths, None),
        Err(StorageError::SecretNotFound)
    ));
    write_youtube_api_key_with_paths(&paths, "  AIzaSyTestKey_1234567890  ")?;
    assert_eq!(
        read_youtube_api_key_with_paths_and_env(&paths, None)?,
        "AIzaSyTestKey_1234567890"
    );

    let raw_secret_on_disk = std::fs::read_to_string(paths.fallback_secret_file_path())?;
    assert!(raw_secret_on_disk.starts_with(VAULT_ENVELOPE_PREFIX));
    assert!(!raw_secret_on_disk.contains("AIzaSyTestKey_1234567890"));
    assert!(!raw_secret_on_disk.contains("AIzaSy"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(paths.fallback_secret_file_path())?
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // 2. Atomic AppSettings defaults & round-trip (zero secret leakage in settings.json)
    let settings_path = paths.settings_file_path();
    let defaults = load_settings_from(&settings_path)?;
    assert_eq!(defaults.proxy_url, DEFAULT_LOCAL_PROXY);
    assert_eq!(defaults.locale, Locale::En);
    assert_eq!(defaults.theme, ThemePreference::Dark);

    let updated = AppSettings {
        proxy_url: String::new(), // Empty string persists to enable OS system proxy auto-detection
        locale: Locale::ZhCn,
        theme: ThemePreference::Light,
        window: WindowGeometry {
            width: 800.0,  // Below 1120 minimum -> sanitized to 1120
            height: 500.0, // Below 640 minimum -> sanitized to 640
            ..WindowGeometry::default()
        },
        ..AppSettings::default()
    };
    save_settings_to(&settings_path, &updated)?;
    let raw_settings_json = std::fs::read_to_string(&settings_path)?;
    assert!(!raw_settings_json.contains("AIzaSyTestKey"));

    let reloaded = load_settings_from(&settings_path)?;
    assert_eq!(reloaded.proxy_url, "");
    assert_eq!(reloaded.locale, Locale::ZhCn);
    assert_eq!(reloaded.theme, ThemePreference::Light);
    assert!((reloaded.window.width - 1120.0).abs() < f32::EPSILON);
    assert!((reloaded.window.height - 640.0).abs() < f32::EPSILON);

    delete_youtube_api_key_with_paths(&paths)?;
    assert!(matches!(
        read_youtube_api_key_with_paths_and_env(&paths, None),
        Err(StorageError::SecretNotFound)
    ));

    // 3. Local HTTP server verifying concurrent ureq thumbnail download & atomic caching
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let fake_jpeg: &'static [u8] = b"\xFF\xD8\xFF\xE0OUTSPIKE_TEST_THUMB\xFF\xD9";

    let server_handle = std::thread::spawn(move || {
        for _ in 0..2 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0_u8; 512];
                let _ = stream.read(&mut req_buf);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    fake_jpeg.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(fake_jpeg);
                let _ = stream.flush();
            }
        }
    });

    let mut outliers = vec![
        make_test_outlier("vid_a", "UC_A", &format!("http://{addr}/vi/vid_a.jpg")),
        make_test_outlier("vid_b", "UC_B", &format!("http://{addr}/vi/vid_b.jpg")),
    ];
    let direct_agent = build_proxied_agent("none")?;
    let thumb_dir = paths.thumb_cache_dir();
    let downloaded = cache_thumbnails_concurrently(&direct_agent, &thumb_dir, &mut outliers, 2);

    let _ = server_handle.join();
    assert_eq!(downloaded.len(), 2);
    for item in &outliers {
        let local_path = item
            .local_thumb_path
            .as_ref()
            .ok_or("local_thumb_path populated")?;
        assert!(local_path.is_file());
        assert_eq!(std::fs::read(local_path)?, fake_jpeg);
    }

    // Second call hits local disk cache without needing the closed HTTP server
    let cached_hit = cache_thumbnails_concurrently(&direct_agent, &thumb_dir, &mut outliers, 2);
    assert_eq!(cached_hit.len(), 2);

    // 4. Atomic JSON & CSV export writer into isolated downloads_dir()
    let json_path = outspike_storage::exporter::write_outlier_export_file(
        &paths,
        "indie_saas",
        outspike_core::export::ExportFormat::Json,
        &outliers,
    )?;
    let csv_path = outspike_storage::exporter::write_outlier_export_file(
        &paths,
        "indie_saas",
        outspike_core::export::ExportFormat::Csv,
        &outliers,
    )?;
    assert!(json_path.starts_with(paths.downloads_dir()));
    assert!(csv_path.starts_with(paths.downloads_dir()));
    assert!(std::fs::read_to_string(&json_path)?.contains("\"video_id\": \"vid_a\""));
    let csv_text = std::fs::read_to_string(&csv_path)?;
    assert!(csv_text.starts_with(outspike_core::export::CSV_UTF8_BOM));
    assert!(csv_text.contains("1,vid_a,"));
    Ok(())
}

#[test]
fn csv_and_json_exporter_handles_utf8_bom_cjk_collisions_and_explicit_save_paths() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());

    let mut cjk_outlier = (*make_test_outlier(
        "vid_cjk_1",
        "UC_CJK",
        "https://i.ytimg.com/vi/vid_cjk_1/hqdefault.jpg",
    ))
    .clone();
    cjk_outlier.title = "千万播放复盘：\"低粉爆款\", 为什么能跑通？".to_owned();
    cjk_outlier.channel_title = "出海独立开发实验室".to_owned();
    let records = vec![Arc::new(cjk_outlier)];

    // 1. Rapid consecutive CSV exports in the same second must never overwrite or fail on collision
    let p1 = outspike_storage::exporter::write_outlier_export_file(
        &paths,
        "biz_finance",
        outspike_core::export::ExportFormat::Csv,
        &records,
    )?;
    let p2 = outspike_storage::exporter::write_outlier_export_file(
        &paths,
        "biz_finance",
        outspike_core::export::ExportFormat::Csv,
        &records,
    )?;
    let p3 = outspike_storage::exporter::write_outlier_export_file(
        &paths,
        "biz_finance",
        outspike_core::export::ExportFormat::Csv,
        &records,
    )?;
    assert_ne!(p1, p2);
    assert_ne!(p2, p3);
    assert_ne!(p1, p3);

    for path in [&p1, &p2, &p3] {
        let content = std::fs::read_to_string(path)?;
        assert!(
            content.starts_with(outspike_core::export::CSV_UTF8_BOM),
            "CSV must start with UTF-8 BOM for Excel/Numbers CJK compatibility"
        );
        // Verify RFC-4180 double-quote & comma escaping for CJK title
        assert!(content.contains("\"千万播放复盘：\"\"低粉爆款\"\", 为什么能跑通？\""));
        assert!(content.contains("出海独立开发实验室"));
    }

    // 2. Explicit Save-Panel fallback writer (`write_outlier_export_to_path`) creates nested dirs & writes valid CSV/JSON
    let custom_csv = temp
        .path()
        .join("user_chosen_folder")
        .join("nested")
        .join("custom_outliers.csv");
    let custom_json = temp
        .path()
        .join("user_chosen_folder")
        .join("nested")
        .join("custom_outliers.json");
    outspike_storage::exporter::write_outlier_export_to_path(
        &custom_csv,
        outspike_core::export::ExportFormat::Csv,
        &records,
    )?;
    outspike_storage::exporter::write_outlier_export_to_path(
        &custom_json,
        outspike_core::export::ExportFormat::Json,
        &records,
    )?;

    let saved_csv_bytes = std::fs::read(&custom_csv)?;
    assert!(
        saved_csv_bytes.starts_with(b"\xEF\xBB\xBF"),
        "CSV export must begin with exact UTF-8 BOM bytes for Windows Excel compatibility"
    );
    assert!(
        !saved_csv_bytes.starts_with(b"\xEF\xBB\xBF\xEF\xBB\xBF"),
        "CSV export must never double-prepend UTF-8 BOM"
    );
    let saved_csv = std::fs::read_to_string(&custom_csv)?;
    assert!(saved_csv.starts_with(outspike_core::export::CSV_UTF8_BOM));
    assert!(saved_csv.contains("vid_cjk_1"));

    let saved_json_bytes = std::fs::read(&custom_json)?;
    assert!(
        !saved_json_bytes.starts_with(b"\xEF\xBB\xBF"),
        "JSON export must remain pure UTF-8 without BOM"
    );
    let saved_json = std::fs::read_to_string(&custom_json)?;
    let parsed: Vec<outspike_core::export::OutlierExportRow> = serde_json::from_str(&saved_json)?;
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].video_id, "vid_cjk_1");
    assert_eq!(parsed[0].channel_title, "出海独立开发实验室");
    Ok(())
}

#[test]
fn settings_v2_backward_compat_sanitization_and_full_roundtrip() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    let settings_path = paths.settings_file_path();

    // 1. Legacy v1 JSON containing only `theme` deserializes cleanly with v2 defaults
    std::fs::write(&settings_path, r#"{"theme":"light"}"#)?;
    let legacy = load_settings_from(&settings_path)?;
    assert_eq!(legacy.theme, ThemePreference::Light);
    assert_eq!(legacy.theme_dark, DEFAULT_DARK_THEME_NAME);
    assert_eq!(legacy.theme_light, DEFAULT_LIGHT_THEME_NAME);
    assert_eq!(legacy.ui_radius, None);
    assert_eq!(legacy.ui_scale, UiScale::Normal);
    assert_eq!(legacy.app_icon, AppIcon::AmberIce);

    // 2. toggle_from_effective truth table
    assert_eq!(
        ThemePreference::toggle_from_effective(true),
        ThemePreference::Light
    );
    assert_eq!(
        ThemePreference::toggle_from_effective(false),
        ThemePreference::Dark
    );

    // 3. Blank theme name backfill and ui_radius upper-bound clamp (0..=16)
    std::fs::write(
        &settings_path,
        r#"{"theme":"system","theme_dark":"   ","theme_light":"","ui_radius":99,"ui_scale":"extra_large","app_icon":"prism"}"#,
    )?;
    let sanitized = load_settings_from(&settings_path)?;
    assert_eq!(sanitized.theme, ThemePreference::System);
    assert_eq!(sanitized.theme_dark, DEFAULT_DARK_THEME_NAME);
    assert_eq!(sanitized.theme_light, DEFAULT_LIGHT_THEME_NAME);
    assert_eq!(sanitized.ui_radius, Some(MAX_UI_RADIUS_PX));
    assert_eq!(sanitized.ui_scale, UiScale::ExtraLarge);
    assert_eq!(sanitized.app_icon, AppIcon::Prism);

    // 4. Full v2 field atomic save + reload round-trip
    let custom = AppSettings {
        proxy_url: "none".to_owned(),
        my_channel_handle: "@myindiechannel".to_owned(),
        locale: Locale::ZhCn,
        theme: ThemePreference::System,
        theme_dark: "Catppuccin Mocha".to_owned(),
        theme_light: "Outspike Amber Ice Light".to_owned(),
        ui_radius: Some(12),
        ui_scale: UiScale::Large,
        app_icon: AppIcon::Obsidian,
        window: WindowGeometry::default(),
    };
    save_settings_to(&settings_path, &custom)?;
    let reloaded = load_settings_from(&settings_path)?;
    assert_eq!(reloaded, custom);
    assert_eq!(UiScale::Small.percent(), 90);
    assert_eq!(UiScale::Normal.percent(), 100);
    assert_eq!(UiScale::Large.percent(), 110);
    assert_eq!(UiScale::ExtraLarge.percent(), 125);
    assert!(AppIcon::AmberIce.is_default());
    assert!(!AppIcon::Obsidian.is_default());
    assert_eq!(AppIcon::Quartz.slug(), "quartz");
    Ok(())
}

#[test]
fn aead_vault_env_override_legacy_migration_and_tamper_guards_work() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());

    // 1. Zero-disk env override wins even when nothing exists on disk
    let (env_key, env_src) =
        read_youtube_api_key_with_source_and_env(&paths, Some("  AIzaSyEnvZeroDisk999  "))?;
    assert_eq!(env_key, "AIzaSyEnvZeroDisk999");
    assert_eq!(env_src, SecretSource::Environment);
    assert!(!paths.fallback_secret_file_path().exists());

    // 2. Persisted encrypted vault is read when env override is absent or blank
    write_youtube_api_key_with_paths(&paths, "AIzaSyPersistedVault111")?;
    let (disk_key, disk_src) = read_youtube_api_key_with_source_and_env(&paths, Some("   "))?;
    assert_eq!(disk_key, "AIzaSyPersistedVault111");
    assert_eq!(disk_src, SecretSource::EncryptedLocalFile);

    // Env override takes precedence over persisted vault without touching disk
    let (override_key, override_src) =
        read_youtube_api_key_with_source_and_env(&paths, Some("AIzaSyEnvOverride222"))?;
    assert_eq!(override_key, "AIzaSyEnvOverride222");
    assert_eq!(override_src, SecretSource::Environment);

    // Persisted reader still returns the on-disk key so Settings never leaks env key to disk
    let (persisted_key, persisted_src) = read_persisted_youtube_api_key_with_paths(&paths)?;
    assert_eq!(persisted_key, "AIzaSyPersistedVault111");
    assert_eq!(persisted_src, SecretSource::EncryptedLocalFile);

    // 3. Legacy pre-v0.1.1 plaintext `.youtube_api_key` seamlessly reads & auto-upgrades to AEAD
    let secret_file = paths.fallback_secret_file_path();
    std::fs::write(&secret_file, "AIzaSyLegacyPlaintextKey333\n")?;
    let migrated = read_youtube_api_key_with_paths_and_env(&paths, None)?;
    assert_eq!(migrated, "AIzaSyLegacyPlaintextKey333");
    let upgraded_raw = std::fs::read_to_string(&secret_file)?;
    assert!(upgraded_raw.starts_with(VAULT_ENVELOPE_PREFIX));
    assert!(!upgraded_raw.contains("AIzaSyLegacyPlaintextKey333"));

    // 4. Corrupted AEAD envelope fails with StorageError::Crypto (never silent fallback)
    std::fs::write(
        &secret_file,
        format!("{VAULT_ENVELOPE_PREFIX}AAAAcorrupted!!!"),
    )?;
    assert!(matches!(
        read_youtube_api_key_with_paths_and_env(&paths, None),
        Err(StorageError::Crypto(_))
    ));

    // 5. On macOS, even non-isolated desktop AppPaths uses the encrypted 0600 file directly (never Keychain)
    #[cfg(target_os = "macos")]
    {
        let mac_temp = TempDir::new()?;
        let non_isolated_mac_paths = AppPaths {
            config_dir: mac_temp.path().to_path_buf(),
            cache_dir: mac_temp.path().join("cache"),
            is_isolated: false,
        };
        write_youtube_api_key_with_paths(&non_isolated_mac_paths, "AIzaSyMacZeroPrompt444")?;
        let raw_mac = std::fs::read_to_string(non_isolated_mac_paths.fallback_secret_file_path())?;
        assert!(raw_mac.starts_with(VAULT_ENVELOPE_PREFIX));
        assert!(!raw_mac.contains("AIzaSyMacZeroPrompt444"));
        let (mac_key, mac_src) =
            read_youtube_api_key_with_source_and_env(&non_isolated_mac_paths, None)?;
        assert_eq!(mac_key, "AIzaSyMacZeroPrompt444");
        assert_eq!(mac_src, SecretSource::EncryptedLocalFile);
        delete_youtube_api_key_with_paths(&non_isolated_mac_paths)?;
        assert!(!non_isolated_mac_paths.fallback_secret_file_path().exists());
    }

    // Keep legacy wrapper exercised cleanly when env var is unset
    let _ = read_youtube_api_key_with_paths(&paths);
    Ok(())
}

#[test]
fn video_study_notes_crud_cleanup_and_cache_clear_preservation_work() -> TestResult {
    use outspike_core::models::{StudyWorkflowStatus, VideoStudyNote};
    use outspike_storage::db::{
        clear_transient_scan_cache, delete_video_study_note, get_video_study_note,
        list_all_video_study_notes, open_in_memory_db, upsert_video_study_note,
    };

    let conn = open_in_memory_db()?;

    // 1. Insert note with Adaptable status + tags
    let note_a = VideoStudyNote {
        video_id: "vid_study_a".to_owned(),
        workflow_status: StudyWorkflowStatus::Adaptable,
        takeaway_note: "Steal the 02:15 unit-economics twist".to_owned(),
        tags: vec!["hook".to_owned(), "pricing".to_owned()],
        updated_at_unix: 1_765_100_000,
    };
    upsert_video_study_note(&conn, &note_a)?;

    let loaded = get_video_study_note(&conn, "vid_study_a")?.ok_or("expected saved study note")?;
    assert_eq!(loaded.workflow_status, StudyWorkflowStatus::Adaptable);
    assert_eq!(loaded.takeaway_note, "Steal the 02:15 unit-economics twist");
    assert_eq!(loaded.tags, vec!["hook".to_owned(), "pricing".to_owned()]);

    // 2. Update to Produced and verify list_all_video_study_notes
    let note_a_v2 = VideoStudyNote {
        workflow_status: StudyWorkflowStatus::Produced,
        takeaway_note: "Published our Rust desktop spin-off".to_owned(),
        ..note_a
    };
    upsert_video_study_note(&conn, &note_a_v2)?;
    let all = list_all_video_study_notes(&conn)?;
    assert_eq!(all.len(), 1);
    assert_eq!(
        all.get("vid_study_a").map(|n| n.workflow_status),
        Some(StudyWorkflowStatus::Produced)
    );

    // 3. Clearing transient scan cache must NEVER erase user study notes
    let _ = clear_transient_scan_cache(&conn)?;
    assert!(get_video_study_note(&conn, "vid_study_a")?.is_some());

    // 4. Resetting to default ToStudy + empty note + empty tags cleans up row automatically
    upsert_video_study_note(
        &conn,
        &VideoStudyNote {
            video_id: "vid_study_a".to_owned(),
            workflow_status: StudyWorkflowStatus::ToStudy,
            takeaway_note: "   ".to_owned(),
            tags: Vec::new(),
            updated_at_unix: 1_765_100_100,
        },
    )?;
    assert!(get_video_study_note(&conn, "vid_study_a")?.is_none());

    // 5. Explicit delete works idempotently
    upsert_video_study_note(&conn, &note_a_v2)?;
    assert!(delete_video_study_note(&conn, "vid_study_a")?);
    assert!(!delete_video_study_note(&conn, "vid_study_a")?);
    Ok(())
}

#[test]
fn channel_dna_profiles_and_recent_lookups_crud_enforce_self_uniqueness_and_20_cap() -> TestResult {
    use outspike_core::{
        creator_lab::{ChannelDnaInput, analyze_channel_dna},
        models::{RecentLookup, RecentLookupKind},
    };
    use outspike_storage::db::{
        DEFAULT_RECENT_LOOKUPS_LIMIT, clear_recent_lookups, delete_recent_lookup,
        get_channel_dna_profile, get_self_channel_dna_profile, list_channel_dna_profiles,
        list_recent_lookups, open_in_memory_db, set_self_channel_dna_flag,
        upsert_channel_dna_profile, upsert_recent_lookup,
    };

    let conn = open_in_memory_db()?;
    let now = Utc
        .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
        .single()
        .ok_or("valid utc timestamp")?;

    let mut uploads = Vec::new();
    for i in 1..=12 {
        let mut o = (*make_test_outlier(&format!("dna_v{i:02}"), "UC_ALPHA", "")).clone();
        o.title = format!("How This App #{i} Makes $10K/Mo?");
        o.views = if i <= 2 { 150_000 } else { 8_000 + i * 200 };
        o.likes = o.views / 20;
        o.age_days = 10.0 + (i as f64 * 7.0);
        o.published_at = format!("2026-09-{:02}", (i % 28) + 1);
        uploads.push(o);
    }

    let prof_alpha = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_ALPHA".to_owned(),
            channel_handle: "@alpha".to_owned(),
            channel_title: "Alpha Studio".to_owned(),
            channel_url: "https://www.youtube.com/@alpha".to_owned(),
            channel_published_at: Some("2026-04-01".to_owned()),
            subs: 12_000,
            video_count: 15,
            is_self_channel: true,
            raw_uploads: uploads.clone(),
        },
        now,
    );
    upsert_channel_dna_profile(&conn, &prof_alpha)?;

    let loaded_alpha = get_channel_dna_profile(&conn, "UC_ALPHA")?.ok_or("alpha stored")?;
    assert!(loaded_alpha.is_self_channel);
    assert_eq!(loaded_alpha.sample_count, 12);
    assert!(loaded_alpha.contrast.top_20.is_some());
    assert_eq!(loaded_alpha.recent_uploads.len(), 12);
    assert_eq!(
        get_self_channel_dna_profile(&conn)?.map(|p| p.channel_id),
        Some("UC_ALPHA".to_owned())
    );

    // Upserting a second self channel clears is_self_channel on UC_ALPHA atomically
    let prof_beta = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_BETA".to_owned(),
            channel_handle: "@beta".to_owned(),
            channel_title: "Beta Lab".to_owned(),
            channel_url: "https://www.youtube.com/@beta".to_owned(),
            channel_published_at: None,
            subs: 4_500,
            video_count: 12,
            is_self_channel: true,
            raw_uploads: uploads,
        },
        now,
    );
    upsert_channel_dna_profile(&conn, &prof_beta)?;
    assert!(
        !get_channel_dna_profile(&conn, "UC_ALPHA")?
            .ok_or("alpha still present")?
            .is_self_channel
    );
    assert_eq!(
        get_self_channel_dna_profile(&conn)?.map(|p| p.channel_id),
        Some("UC_BETA".to_owned())
    );
    assert_eq!(list_channel_dna_profiles(&conn)?.len(), 2);

    // Clearing self flag unbinds cleanly
    set_self_channel_dna_flag(&conn, None)?;
    assert!(get_self_channel_dna_profile(&conn)?.is_none());

    // Recent lookups: inserting 25 items prunes down to 20 newest-first
    for i in 1..=25_i64 {
        let entry = match i % 3 {
            0 => RecentLookup::for_video(
                format!("vid_{i:02}"),
                format!("Video Title {i}"),
                "12.0x · @creator",
                1_765_000_000 + i,
            ),
            1 => RecentLookup::for_channel(
                format!("UC_CH_{i:02}"),
                format!("Creator {i}"),
                &format!("@creator{i}"),
                "10K subs",
                1_765_000_000 + i,
            ),
            _ => RecentLookup::for_keyword(format!("niche query {i}"), "8 hits", 1_765_000_000 + i),
        };
        upsert_recent_lookup(&conn, &entry, DEFAULT_RECENT_LOOKUPS_LIMIT)?;
    }

    let recent = list_recent_lookups(&conn, DEFAULT_RECENT_LOOKUPS_LIMIT)?;
    assert_eq!(recent.len(), 20);
    assert_eq!(recent[0].last_used_unix, 1_765_000_025);
    assert_eq!(recent[0].lookup_kind, RecentLookupKind::Channel);
    assert!(delete_recent_lookup(&conn, &recent[0].lookup_key)?);
    assert_eq!(list_recent_lookups(&conn, 20)?.len(), 19);
    assert_eq!(clear_recent_lookups(&conn)?, 19);
    assert_eq!(list_recent_lookups(&conn, 20)?.len(), 0);
    Ok(())
}

#[test]
fn video_forensics_ext_crud_nullable_degradation_and_cache_clear_preservation_work() -> TestResult {
    use outspike_core::{
        forensics::{CommentInsights, VideoChapter},
        retention::{
            HeatmapBucket, HeatmapCurve, HeatmapSource, PaceUnit, PacingTelemetry,
            ProductionHintKind, RetentionPeakWindow, SponsorSegment, StoryboardLevel,
            StoryboardSpec, VideoForensicsExt,
        },
    };
    use outspike_storage::db::{
        clear_transient_scan_cache, delete_video_forensics_ext, get_video_forensics_ext,
        open_in_memory_db, upsert_video_forensics_ext,
    };

    let conn = open_in_memory_db()?;

    // 1. Validation rejects empty video_id
    let invalid = VideoForensicsExt {
        video_id: "   ".to_owned(),
        fetched_at_unix: 1_765_000_000,
        ..VideoForensicsExt::default()
    };
    assert!(upsert_video_forensics_ext(&conn, &invalid).is_err());

    // 2. Full extended forensics round-trip
    let full = VideoForensicsExt {
        video_id: "vid_forensics_full".to_owned(),
        chapters: vec![
            VideoChapter {
                start_sec: 0,
                end_sec: Some(120),
                title: "Opening Hook".to_owned(),
            },
            VideoChapter {
                start_sec: 120,
                end_sec: Some(600),
                title: "Deep Breakdown".to_owned(),
            },
        ],
        comment_insights: CommentInsights::default(),
        heatmap: Some(HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            buckets: vec![
                HeatmapBucket {
                    start_sec: 0.0,
                    duration_sec: 60.0,
                    intensity: 0.35,
                },
                HeatmapBucket {
                    start_sec: 60.0,
                    duration_sec: 60.0,
                    intensity: 1.0,
                },
            ],
            peak_windows: vec![RetentionPeakWindow {
                rank: 1,
                start_sec: 60.0,
                end_sec: 120.0,
                peak_sec: 90.0,
                peak_intensity: 1.0,
                chapter_title: Some("Opening Hook".to_owned()),
                transcript_excerpt: Some("Here is the verified smoking gun figure.".to_owned()),
                comment_anchor_sec: Some(92),
                comment_anchor_mentions: 3,
                comment_anchor_likes: 1_450,
            }],
        }),
        storyboard: Some(StoryboardSpec {
            base_url: "https://i.ytimg.com/sb/vid_forensics_full/L$L/$N.jpg".to_owned(),
            levels: vec![StoryboardLevel {
                level_index: 2,
                frame_width: 160,
                frame_height: 90,
                frame_count: 100,
                cols: 5,
                rows: 5,
                interval_ms: 6_000,
                name_template: "M$M".to_owned(),
                sigh: "rs$SIG".to_owned(),
            }],
        }),
        sponsor_segments: vec![SponsorSegment {
            uuid: "sb_uuid_1".to_owned(),
            category: "sponsor".to_owned(),
            start_sec: 210.0,
            end_sec: 265.0,
            votes: 7,
            video_duration_sec: Some(600.0),
        }],
        pacing: Some(PacingTelemetry {
            unit: PaceUnit::WordsPerMin,
            hook_pace: 172.0,
            body_pace: 151.0,
            overall_pace: 155.0,
            hook_to_body_pace_ratio: Some(1.14),
            opening_15s_units: 42,
            opening_15s_excerpt: "Opening 15 seconds validate the title promise.".to_owned(),
            numeric_evidence_count: 11,
            numeric_density_per_min: 2.2,
            pause_count: 4,
            avg_gap_sec: 0.65,
            spoken_duration_sec: 300.0,
            segment_count: 45,
        }),
        production_hints: vec![
            ProductionHintKind::CaseStudyOrDataDeck,
            ProductionHintKind::ChapterStructured,
        ],
        fetched_at_unix: 1_765_111_222,
    };

    upsert_video_forensics_ext(&conn, &full)?;
    let loaded = get_video_forensics_ext(&conn, "vid_forensics_full")?.ok_or("full cached")?;
    assert_eq!(loaded, full);

    // 3. Gracefully degraded row (no heatmap, no storyboard, no SponsorBlock) stores NULLs cleanly
    let degraded = VideoForensicsExt {
        video_id: "vid_no_heatmap".to_owned(),
        chapters: full.chapters.clone(),
        comment_insights: CommentInsights::default(),
        heatmap: None,
        storyboard: None,
        sponsor_segments: Vec::new(),
        pacing: None,
        production_hints: vec![ProductionHintKind::TalkingHeadOrEssay],
        fetched_at_unix: 1_765_222_333,
    };
    upsert_video_forensics_ext(&conn, &degraded)?;
    let loaded_deg = get_video_forensics_ext(&conn, "vid_no_heatmap")?.ok_or("degraded cached")?;
    assert_eq!(loaded_deg, degraded);
    assert!(loaded_deg.heatmap.is_none());
    assert_eq!(loaded_deg.sponsor_segments.len(), 0);

    // 4. Clearing transient scan cache preserves offline video_forensics_ext cache rows
    let _ = clear_transient_scan_cache(&conn)?;
    assert!(get_video_forensics_ext(&conn, "vid_forensics_full")?.is_some());
    assert!(get_video_forensics_ext(&conn, "vid_no_heatmap")?.is_some());

    // 5. Explicit delete removes row cleanly
    assert!(delete_video_forensics_ext(&conn, "vid_no_heatmap")?);
    assert!(!delete_video_forensics_ext(&conn, "vid_no_heatmap")?);
    assert!(get_video_forensics_ext(&conn, "vid_no_heatmap")?.is_none());
    Ok(())
}

#[test]
fn swipe_atoms_study_notes_search_cached_lookups_and_text_exports_work() -> TestResult {
    use outspike_core::{
        creator_lab::{ChannelDnaInput, analyze_channel_dna},
        models::{StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, VideoStudyNote},
    };
    use outspike_storage::{
        db::{
            delete_swipe_atom, find_channel_dna_profile_by_handle_or_id, get_cached_outlier_by_id,
            open_in_memory_db, save_cached_outlier, search_swipe_atoms, search_video_study_notes,
            upsert_channel_dna_profile, upsert_swipe_atom, upsert_video_study_note,
        },
        exporter::{write_text_export_file, write_text_export_to_path},
    };

    let conn = open_in_memory_db()?;

    // 1. Single-video save & lookup preserves bookmark flag
    let v1 = make_test_outlier(
        "vid_cli_a01",
        "UC_CLI_ALPHA",
        "https://i.ytimg.com/vi/vid_cli_a01/hqdefault.jpg",
    );
    save_cached_outlier(&conn, &v1)?;
    outspike_storage::db::set_outlier_bookmarked(&conn, &v1, true)?;
    save_cached_outlier(&conn, &v1)?; // must preserve is_bookmarked = true
    let loaded_v1 = get_cached_outlier_by_id(&conn, "vid_cli_a01")?.ok_or("cached v1")?;
    assert!(loaded_v1.is_bookmarked);

    // 2. Channel DNA lookup by case-insensitive handle AND fallback lookup for recent upload video
    let v_lab = make_test_outlier(
        "vid_lab_only",
        "UC_LAB_CHAN",
        "https://i.ytimg.com/vi/vid_lab_only/hqdefault.jpg",
    );
    let dna = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_LAB_CHAN".to_owned(),
            channel_handle: "@LabMaster".to_owned(),
            channel_title: "Lab Master".to_owned(),
            channel_url: "https://www.youtube.com/@LabMaster".to_owned(),
            channel_published_at: Some("2025-11-01".to_owned()),
            subs: 14_000,
            video_count: 15,
            is_self_channel: false,
            raw_uploads: vec![(*v_lab).clone()],
        },
        chrono::Utc::now(),
    );
    upsert_channel_dna_profile(&conn, &dna)?;
    let by_handle =
        find_channel_dna_profile_by_handle_or_id(&conn, "@labmaster")?.ok_or("found by handle")?;
    assert_eq!(by_handle.channel_id, "UC_LAB_CHAN");
    let from_lab_video =
        get_cached_outlier_by_id(&conn, "vid_lab_only")?.ok_or("found from lab recent_uploads")?;
    assert_eq!(from_lab_video.channel_id, "UC_LAB_CHAN");

    // 3. swipe_atoms CRUD + Zero-Emoji validation + kind/tag/query search
    let atom_hook = SwipeAtom {
        id: "atom_hook_1".to_owned(),
        platform: "youtube".to_owned(),
        atom_kind: SwipeAtomKind::Hook,
        source_video_id: Some("vid_cli_a01".to_owned()),
        source_channel: Some("@alpha".to_owned()),
        niche_pack_id: Some("indie_saas".to_owned()),
        start_sec: Some(0.0),
        end_sec: Some(22.0),
        title_or_template: "Zero-Ad Revenue Reveal Hook".to_owned(),
        content_body: "This boring invoice app made $48K last month without a single ad."
            .to_owned(),
        takeaway_note: "Open with exact dollar proof in first 8 seconds".to_owned(),
        tags: vec!["SaaS".to_owned(), "hook".to_owned()],
        outlier_multiplier: Some(42.5),
        created_at_unix: 1_766_000_100,
    };
    let atom_title = SwipeAtom {
        id: "atom_title_1".to_owned(),
        platform: "youtube".to_owned(),
        atom_kind: SwipeAtomKind::TitleFormula,
        source_video_id: Some("vid_cli_a01".to_owned()),
        source_channel: Some("@alpha".to_owned()),
        niche_pack_id: Some("indie_saas".to_owned()),
        start_sec: None,
        end_sec: None,
        title_or_template: "How This Boring [App] Makes $[X]/Month".to_owned(),
        content_body: "Works best with a stark contrast thumbnail.".to_owned(),
        takeaway_note: "Avoid repeating dollar figure in thumbnail".to_owned(),
        tags: vec!["packaging".to_owned()],
        outlier_multiplier: Some(42.5),
        created_at_unix: 1_766_000_200,
    };
    upsert_swipe_atom(&conn, &atom_hook)?;
    upsert_swipe_atom(&conn, &atom_title)?;

    // Rejects forbidden emoji cleanly
    let mut bad_atom = atom_hook.clone();
    bad_atom.id = "atom_bad".to_owned();
    bad_atom.title_or_template = format!("Bad {}", char::from_u32(0x1F680).unwrap_or('?'));
    assert!(matches!(
        upsert_swipe_atom(&conn, &bad_atom),
        Err(StorageError::Validation(_))
    ));

    let hooks = search_swipe_atoms(
        &conn,
        Some(SwipeAtomKind::Hook),
        Some("saas"),
        Some("invoice"),
        20,
    )?;
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0].id, "atom_hook_1");
    assert_eq!(hooks[0].platform, "youtube");

    let all_atoms = search_swipe_atoms(&conn, None, None, None, 20)?;
    assert_eq!(all_atoms.len(), 2);
    assert!(delete_swipe_atom(&conn, "atom_title_1")?);
    assert_eq!(search_swipe_atoms(&conn, None, None, None, 20)?.len(), 1);

    // 4. video_study_notes search joins cached outlier title & filters by status/tag/query
    upsert_video_study_note(
        &conn,
        &VideoStudyNote {
            video_id: "vid_cli_a01".to_owned(),
            workflow_status: StudyWorkflowStatus::Adaptable,
            takeaway_note: "Use exact pricing breakdown in Act 2".to_owned(),
            tags: vec!["pricing".to_owned(), "SaaS".to_owned()],
            updated_at_unix: 1_766_000_300,
        },
    )?;
    let note_hits = search_video_study_notes(
        &conn,
        Some(StudyWorkflowStatus::Adaptable),
        Some("PRICING"),
        Some("breakdown"),
        20,
    )?;
    assert_eq!(note_hits.len(), 1);
    assert_eq!(note_hits[0].video_id, "vid_cli_a01");
    assert!(note_hits[0].video_title.is_some());
    assert_eq!(
        search_video_study_notes(&conn, Some(StudyWorkflowStatus::Produced), None, None, 20)?.len(),
        0
    );

    // 5. Generic Markdown/JSON text exporter handles collisions cleanly
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    let md1 = write_text_export_file(&paths, "compare", "md", "# Brief 1\n")?;
    let md2 = write_text_export_file(&paths, "compare", "md", "# Brief 2\n")?;
    assert_ne!(md1, md2);
    assert_eq!(std::fs::read_to_string(&md1)?, "# Brief 1\n");
    let explicit = temp.path().join("custom").join("brief.md");
    write_text_export_to_path(&explicit, "# Explicit\n")?;
    assert_eq!(std::fs::read_to_string(&explicit)?, "# Explicit\n");
    Ok(())
}

#[test]
fn legacy_sqlite_cached_outliers_without_vph_fields_hydrate_with_fallbacks() -> TestResult {
    use outspike_storage::db::{
        get_cached_outlier_by_id, list_all_cached_outliers, open_in_memory_db,
    };

    let conn = open_in_memory_db()?;
    let now_unix = Utc::now().timestamp();

    // Exact legacy v1.0 JSON payload missing `age_hours` and `views_per_hour`
    let legacy_outlier_json = r#"{
        "video_id": "vid_legacy_sql_1",
        "url": "https://www.youtube.com/watch?v=vid_legacy_sql_1",
        "title": "Legacy SQLite Cached Outlier",
        "description": "Stored prior to Stage 4 VPH fields",
        "channel_id": "UC_LEGACY_SQL",
        "channel_title": "Legacy Channel",
        "channel_handle": "@legacych",
        "channel_url": "https://www.youtube.com/@legacych",
        "published_at": "2026-12-05",
        "age_days": 5.0,
        "duration_sec": 720,
        "duration_fmt": "12:00",
        "views": 120000,
        "likes": 5200,
        "comments": 280,
        "views_per_day": 24000,
        "thumbnail_url": "https://i.ytimg.com/vi/vid_legacy_sql_1/hqdefault.jpg",
        "pack_id": "tech_ai",
        "lane_label": "Tech, AI & Coding",
        "matched_query": "github repos blowing up",
        "source_mode": "search",
        "content_style": "teardown",
        "subs": 11000,
        "channel_video_count": 21,
        "median_views": 4000,
        "recent_longform_count": 12,
        "outlier_multiplier": 30.0,
        "views_to_subs": 10.91,
        "is_consistent_winner": false,
        "effective_outlier_score": 30.0,
        "teardown_priority_score": 34.5
    }"#;

    conn.execute(
        "INSERT INTO saved_outliers (video_id, channel_id, payload_json, is_bookmarked, last_pack_id, updated_at_unix)
         VALUES (?1, ?2, ?3, 1, ?4, ?5)",
        rusqlite::params![
            "vid_legacy_sql_1",
            "UC_LEGACY_SQL",
            legacy_outlier_json,
            "tech_ai",
            now_unix
        ],
    )?;

    let legacy_pack_array = format!("[{legacy_outlier_json}]");
    put_api_cache_at(
        &conn,
        "pack_outliers:tech_ai",
        "pack_outliers",
        &legacy_pack_array,
        now_unix,
    )?;

    let all_cached = list_all_cached_outliers(&conn)?;
    assert_eq!(all_cached.len(), 1);
    assert!((all_cached[0].age_hours - 120.0).abs() < 0.01);
    assert_eq!(all_cached[0].views_per_hour, 1_000);

    let single =
        get_cached_outlier_by_id(&conn, "vid_legacy_sql_1")?.ok_or("expected cached row")?;
    assert!((single.age_hours - 120.0).abs() < 0.01);
    assert_eq!(single.views_per_hour, 1_000);

    let pack_cached = load_cached_pack_outliers_at(&conn, "tech_ai", now_unix + 30, 86_400)?
        .ok_or("expected legacy pack cache hit")?;
    assert_eq!(pack_cached.len(), 1);
    assert!((pack_cached[0].age_hours - 120.0).abs() < 0.01);
    assert_eq!(pack_cached[0].views_per_hour, 1_000);
    assert!(pack_cached[0].is_bookmarked);

    Ok(())
}

#[test]
fn watched_channels_group_migration_is_idempotent_and_group_crud_works() -> TestResult {
    use outspike_storage::db::{
        init_connection, list_watched_channels_by_group, list_watchlist_groups,
        rename_watchlist_group, update_watched_channel_group, upsert_watched_channels_batch,
    };

    // 1. Construct a legacy v1.0 SQLite DB where `watched_channels` has NO `group_name` column
    let conn = rusqlite::Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE watched_channels (
            channel_id       TEXT PRIMARY KEY,
            channel_title    TEXT NOT NULL,
            channel_handle   TEXT NOT NULL,
            subs             INTEGER NOT NULL,
            median_views     INTEGER NOT NULL,
            added_at_unix    INTEGER NOT NULL
        );
        INSERT INTO watched_channels (channel_id, channel_title, channel_handle, subs, median_views, added_at_unix)
        VALUES ('UC_LEGACY_CH_00000000001', 'Legacy Creator', '@legacycreator', 12000, 5400, 1765000000);",
    )?;

    // Run `init_connection` twice to verify PRAGMA table_info migration & index creation are idempotent
    init_connection(&conn)?;
    init_connection(&conn)?;

    let mut cols = Vec::new();
    {
        let mut stmt = conn.prepare("PRAGMA table_info(watched_channels)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        for r in rows {
            cols.push(r?);
        }
    }
    assert!(cols.iter().any(|c| c == "group_name"));

    let idx_exists: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'idx_watched_channels_group'",
            [],
            |r| r.get(0),
        )
        .ok();
    assert_eq!(idx_exists.as_deref(), Some("idx_watched_channels_group"));

    // Legacy row reads back cleanly with default empty group_name
    let all_initial = list_watched_channels(&conn)?;
    assert_eq!(all_initial.len(), 1);
    assert_eq!(all_initial[0].channel_id, "UC_LEGACY_CH_00000000001");
    assert_eq!(all_initial[0].group_name, "");

    // 2. Group assignment, batch upsert preservation, group listing, and batch rename
    assert!(update_watched_channel_group(
        &conn,
        "UC_LEGACY_CH_00000000001",
        "AI & Dev"
    )?);
    let batch_added = upsert_watched_channels_batch(
        &conn,
        &[
            // Re-importing lightweight stub for existing channel must NOT clobber richer subs/median/group
            WatchedChannel {
                channel_id: "UC_LEGACY_CH_00000000001".to_owned(),
                channel_title: "UC_LEGACY_CH_00000000001".to_owned(),
                channel_handle: "UC_LEGACY_CH_00000000001".to_owned(),
                subs: 0,
                median_views: 0,
                group_name: String::new(),
                added_at_unix: 1_765_000_100,
            },
            WatchedChannel {
                channel_id: "UC_INDIE_CH__00000000002".to_owned(),
                channel_title: "Indie Maker".to_owned(),
                channel_handle: "@indiemaker".to_owned(),
                subs: 24_000,
                median_views: 9_800,
                group_name: "Indie Apps".to_owned(),
                added_at_unix: 1_765_000_200,
            },
            WatchedChannel {
                channel_id: "UC_UNGRP_CH__00000000003".to_owned(),
                channel_title: "General Biz".to_owned(),
                channel_handle: "@generalbiz".to_owned(),
                subs: 18_000,
                median_views: 7_200,
                group_name: String::new(),
                added_at_unix: 1_765_000_300,
            },
        ],
    )?;
    assert_eq!(batch_added, 3);

    let ai_group = list_watched_channels_by_group(&conn, "AI & Dev")?;
    assert_eq!(ai_group.len(), 1);
    assert_eq!(ai_group[0].channel_title, "Legacy Creator");
    assert_eq!(ai_group[0].subs, 12_000);

    let ungrouped = list_watched_channels_by_group(&conn, "")?;
    assert_eq!(ungrouped.len(), 1);
    assert_eq!(ungrouped[0].channel_id, "UC_UNGRP_CH__00000000003");

    let groups = list_watchlist_groups(&conn)?;
    assert_eq!(
        groups,
        vec![("AI & Dev".to_owned(), 1), ("Indie Apps".to_owned(), 1)]
    );

    assert_eq!(rename_watchlist_group(&conn, "AI & Dev", "AI Coding")?, 1);
    assert_eq!(list_watched_channels_by_group(&conn, "AI Coding")?.len(), 1);
    assert_eq!(list_watched_channels_by_group(&conn, "AI & Dev")?.len(), 0);

    // Zero-Emoji guard rejects Unicode emoji in group name
    let rocket = char::from_u32(0x1F680).unwrap_or('?');
    let bad_group = format!("AI {rocket}");
    assert!(update_watched_channel_group(&conn, "UC_LEGACY_CH_00000000001", &bad_group).is_err());

    Ok(())
}

#[test]
fn watchlist_txt_and_json_batch_import_export_round_trip_cleanly() -> TestResult {
    use outspike_core::youtube_api::ChannelLookupRef;
    use outspike_storage::watchlist_io::{
        parse_watchlist_import_text, serialize_watchlist_json, serialize_watchlist_txt,
    };

    // 1. TXT parsing: handles, URLs, channel/UC... URLs, section headers, inline groups, comments & dedup
    let raw_txt = "\
# Personal benchmark list
https://www.youtube.com/channel/UC1234567890123456789012
@Fireship | AI & Dev

[Indie Apps]
https://www.youtube.com/@marc_lou/videos
https://youtube.com/channel/UCabcdefghijklmnopqrstuv/featured
@fireship
not-a-valid-channel-line
";
    let parsed_txt = parse_watchlist_import_text(raw_txt, "Default Group")?;
    assert_eq!(parsed_txt.entries.len(), 4);
    assert_eq!(parsed_txt.skipped_lines, vec!["not-a-valid-channel-line"]);
    assert_eq!(
        parsed_txt.entries[0].lookup,
        ChannelLookupRef::Id("UC1234567890123456789012".to_owned())
    );
    assert_eq!(parsed_txt.entries[0].group_name, "Default Group");
    assert_eq!(
        parsed_txt.entries[1].lookup,
        ChannelLookupRef::Handle("@Fireship".to_owned())
    );
    assert_eq!(parsed_txt.entries[1].group_name, "AI & Dev");
    assert_eq!(
        parsed_txt.entries[2].lookup,
        ChannelLookupRef::Handle("@marc_lou".to_owned())
    );
    assert_eq!(parsed_txt.entries[2].group_name, "Indie Apps");
    assert_eq!(
        parsed_txt.entries[3].lookup,
        ChannelLookupRef::Id("UCabcdefghijklmnopqrstuv".to_owned())
    );
    assert_eq!(parsed_txt.entries[3].group_name, "Indie Apps");

    // 2. TXT & JSON serialization round-trip
    let sample_channels = vec![
        WatchedChannel {
            channel_id: "UC1234567890123456789012".to_owned(),
            channel_title: "Ungrouped Creator".to_owned(),
            channel_handle: "@ungroupeddev".to_owned(),
            subs: 15_000,
            median_views: 8_000,
            group_name: String::new(),
            added_at_unix: 1_765_000_000,
        },
        WatchedChannel {
            channel_id: "UCabcdefghijklmnopqrstuv".to_owned(),
            channel_title: "AI Breakdown".to_owned(),
            channel_handle: "UCabcdefghijklmnopqrstuv".to_owned(),
            subs: 42_000,
            median_views: 19_000,
            group_name: "AI & Dev".to_owned(),
            added_at_unix: 1_765_000_010,
        },
    ];

    let exported_txt = serialize_watchlist_txt(&sample_channels);
    assert!(exported_txt.contains("https://www.youtube.com/@ungroupeddev"));
    assert!(exported_txt.contains("[AI & Dev]"));
    assert!(exported_txt.contains("https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv"));
    let reparsed_txt = parse_watchlist_import_text(&exported_txt, "")?;
    assert_eq!(reparsed_txt.entries.len(), 2);
    assert_eq!(reparsed_txt.entries[0].group_name, "");
    assert_eq!(reparsed_txt.entries[1].group_name, "AI & Dev");

    let exported_json = serialize_watchlist_json(&sample_channels)?;
    let reparsed_json = parse_watchlist_import_text(&exported_json, "")?;
    assert_eq!(reparsed_json.entries.len(), 2);
    let direct_restored = reparsed_json.entries[1]
        .to_direct_watched_channel(1_765_000_999)
        .ok_or("expected direct UC channel")?;
    assert_eq!(direct_restored.channel_id, "UCabcdefghijklmnopqrstuv");
    assert_eq!(direct_restored.channel_title, "AI Breakdown");
    assert_eq!(direct_restored.subs, 42_000);
    assert_eq!(direct_restored.median_views, 19_000);
    assert_eq!(direct_restored.group_name, "AI & Dev");

    // 3. JSON `groups` wrapper format
    let grouped_json = r#"{
        "groups": {
            "Business": ["@hormozi", "https://www.youtube.com/channel/UC1234567890123456789012"]
        }
    }"#;
    let parsed_grouped = parse_watchlist_import_text(grouped_json, "")?;
    assert_eq!(parsed_grouped.entries.len(), 2);
    assert!(
        parsed_grouped
            .entries
            .iter()
            .all(|e| e.group_name == "Business")
    );

    Ok(())
}

#[test]
fn step_5_2_curated_seed_import_entries_and_merge_preserve_user_renamed_groups_and_baselines()
-> TestResult {
    use outspike_storage::db::{
        apply_watchlist_batch_with_stub_cleanup, init_connection, list_watched_channels,
        upsert_watched_channels_batch,
    };
    use outspike_storage::watchlist_io::{
        assign_channels_to_group_deduped, builtin_curated_seed_import_entries,
        curated_seed_entries_for_groups, merge_resolved_watchlist_channels,
        parse_watchlist_import_text, plan_watchlist_import_merge,
        serialize_curated_seed_groups_txt,
    };

    // 1. All 80 embedded curated channels convert cleanly into deduplicated WatchlistImportEntry items
    let all_entries = builtin_curated_seed_import_entries()?;
    assert_eq!(all_entries.len(), 80);

    let two_group_entries = curated_seed_entries_for_groups(&["ai_agents", "cs_systems"])?;
    assert_eq!(two_group_entries.len(), 18 + 16);

    let txt_preview = serialize_curated_seed_groups_txt(&["Indie App & SaaS"]);
    let reparsed_preview = parse_watchlist_import_text(&txt_preview, "")?;
    assert_eq!(reparsed_preview.entries.len(), 16);
    assert!(
        reparsed_preview
            .entries
            .iter()
            .all(|e| e.group_name == "Indie App & SaaS")
    );

    // 2. Importing `"AI & Agents"` against existing channels must preserve user-renamed groups & baselines
    let conn = rusqlite::Connection::open_in_memory()?;
    init_connection(&conn)?;

    let mut existing = vec![
        // Already tracked & renamed by user from "AI & Agents" -> "My Core AI" with rich baseline
        WatchedChannel {
            channel_id: "UC_FIRESHIP_000000000001".to_owned(),
            channel_title: "Fireship".to_owned(),
            channel_handle: "@Fireship".to_owned(),
            subs: 3_500_000,
            median_views: 820_000,
            group_name: "My Core AI".to_owned(),
            added_at_unix: 1_765_000_000,
        },
        // Already tracked as Ungrouped ("") with rich baseline -> upgrades group to "AI & Agents" at 0 quota
        WatchedChannel {
            channel_id: "UC_KARPATHY_000000000002".to_owned(),
            channel_title: "Andrej Karpathy".to_owned(),
            channel_handle: "@AndrejKarpathy".to_owned(),
            subs: 920_000,
            median_views: 1_400_000,
            group_name: String::new(),
            added_at_unix: 1_765_000_010,
        },
    ];
    upsert_watched_channels_batch(&conn, &existing)?;

    let ai_entries = curated_seed_entries_for_groups(&["AI & Agents"])?;
    assert_eq!(ai_entries.len(), 18);

    let plan = plan_watchlist_import_merge(&existing, &ai_entries, 1_765_100_000);
    assert_eq!(plan.preserved_existing_count, 1);
    assert_eq!(plan.upgraded_ungrouped_count, 1);
    assert_eq!(plan.newly_added_count, 16);
    // Neither UC_FIRESHIP nor UC_KARPATHY requires online API resolution!
    assert_eq!(plan.to_resolve_online.len(), 16);

    let _ = merge_resolved_watchlist_channels(&mut existing, plan.immediate_channels.clone());
    upsert_watched_channels_batch(&conn, &plan.immediate_channels)?;

    let stored = list_watched_channels(&conn)?;
    assert_eq!(stored.len(), 18);
    let fireship = stored
        .iter()
        .find(|c| c.channel_id == "UC_FIRESHIP_000000000001")
        .ok_or("expected Fireship row")?;
    assert_eq!(fireship.group_name, "My Core AI");
    assert_eq!(fireship.subs, 3_500_000);
    assert_eq!(fireship.median_views, 820_000);

    let karpathy = stored
        .iter()
        .find(|c| c.channel_id == "UC_KARPATHY_000000000002")
        .ok_or("expected Karpathy row")?;
    assert_eq!(karpathy.group_name, "AI & Agents");
    assert_eq!(karpathy.subs, 920_000);
    assert_eq!(karpathy.median_views, 1_400_000);

    // 3. Resolving an `@handle` stub (`@indydevdan`) online upgrades it cleanly to `UC...` with zero orphan stub
    let resolved_indy = WatchedChannel {
        channel_id: "UC_INDYDEVDAN_0000000003".to_owned(),
        channel_title: "IndyDevDan".to_owned(),
        channel_handle: "@IndyDevDan".to_owned(),
        subs: 88_000,
        median_views: 0,
        group_name: "AI & Agents".to_owned(),
        added_at_unix: 1_765_100_500,
    };
    let obsolete_stubs = merge_resolved_watchlist_channels(&mut existing, vec![resolved_indy]);
    assert_eq!(obsolete_stubs, vec!["@indydevdan".to_owned()]);
    apply_watchlist_batch_with_stub_cleanup(&conn, &obsolete_stubs, &existing, false)?;

    let after_upgrade = list_watched_channels(&conn)?;
    assert_eq!(after_upgrade.len(), 18);
    assert!(after_upgrade.iter().all(|c| c.channel_id != "@indydevdan"));
    assert!(
        after_upgrade
            .iter()
            .any(|c| c.channel_id == "UC_INDYDEVDAN_0000000003" && c.subs == 88_000)
    );

    // 4. Explicit batch group assignment from discovered videos deduplicates channels & enforces Zero-Emoji
    let selected_video_channels = vec![
        WatchedChannel {
            channel_id: "UC_INDIE_DUP__0000000010".to_owned(),
            channel_title: "Indie Builder".to_owned(),
            channel_handle: "@indiebuilder".to_owned(),
            subs: 14_000,
            median_views: 6_200,
            group_name: String::new(),
            added_at_unix: 1_765_200_000,
        },
        // Second video from same channel with higher refreshed subs
        WatchedChannel {
            channel_id: "UC_INDIE_DUP__0000000010".to_owned(),
            channel_title: "Indie Builder".to_owned(),
            channel_handle: "@indiebuilder".to_owned(),
            subs: 14_800,
            median_views: 6_200,
            group_name: String::new(),
            added_at_unix: 1_765_200_001,
        },
        // Already tracked channel explicitly moved by user to new group while preserving 820K median
        WatchedChannel {
            channel_id: "UC_FIRESHIP_000000000001".to_owned(),
            channel_title: "Fireship".to_owned(),
            channel_handle: "@Fireship".to_owned(),
            subs: 3_500_000,
            median_views: 0,
            group_name: String::new(),
            added_at_unix: 1_765_200_002,
        },
    ];

    let rocket = char::from_u32(0x1F680).unwrap_or('?');
    assert!(
        assign_channels_to_group_deduped(
            &mut existing,
            &selected_video_channels,
            &format!("Indie {rocket}"),
            1_765_200_000
        )
        .is_err()
    );

    let (upserted, stubs) = assign_channels_to_group_deduped(
        &mut existing,
        &selected_video_channels,
        "Breakout Gems",
        1_765_200_000,
    )?;
    assert_eq!(upserted.len(), 2);
    assert_eq!(stubs.len(), 0);
    apply_watchlist_batch_with_stub_cleanup(&conn, &stubs, &upserted, true)?;

    let final_rows = list_watched_channels(&conn)?;
    assert_eq!(final_rows.len(), 19);
    let indie = final_rows
        .iter()
        .find(|c| c.channel_id == "UC_INDIE_DUP__0000000010")
        .ok_or("expected Indie Builder")?;
    assert_eq!(indie.group_name, "Breakout Gems");
    assert_eq!(indie.subs, 14_800);

    let moved_fireship = final_rows
        .iter()
        .find(|c| c.channel_id == "UC_FIRESHIP_000000000001")
        .ok_or("expected Fireship")?;
    assert_eq!(moved_fireship.group_name, "Breakout Gems");
    assert_eq!(moved_fireship.median_views, 820_000);

    Ok(())
}

#[test]
fn step_5_3_niche_packs_disabled_queries_migration_roundtrip_and_snapshot_timestamps() -> TestResult
{
    use outspike_storage::db::{init_connection, list_pack_scan_cache_timestamps};
    use rusqlite::Connection;

    // 1. Legacy `niche_packs` table without `disabled_queries_json` migrates idempotently
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE niche_packs (
            id               TEXT PRIMARY KEY,
            name_en          TEXT NOT NULL,
            name_zh          TEXT NOT NULL,
            icon             TEXT NOT NULL,
            queries_json     TEXT NOT NULL,
            default_lang     TEXT NOT NULL DEFAULT 'en',
            default_max_subs INTEGER NOT NULL DEFAULT 50000,
            is_builtin       INTEGER NOT NULL DEFAULT 0,
            sort_order       INTEGER NOT NULL DEFAULT 100
        );
        INSERT INTO niche_packs (id, name_en, name_zh, icon, queries_json, default_lang, default_max_subs, is_builtin, sort_order)
        VALUES ('user_pre_v53', 'Pre v5.3 Pack', '旧版自定义包', 'Code', '[\"rust ui\",\"gpu compute\"]', 'en', 40000, 0, 120);",
    )?;

    init_connection(&conn)?;
    init_connection(&conn)?;

    let migrated = get_niche_pack(&conn, "user_pre_v53")?.ok_or("migrated custom pack missing")?;
    assert_eq!(migrated.queries.len(), 2);
    assert_eq!(migrated.disabled_queries.len(), 0);

    // 2. Saving paused seed phrases preserves all original `queries` and canonicalizes `disabled_queries`
    let mut updated = migrated;
    updated.queries.push("wgpu shader tutorial".to_owned());
    updated.disabled_queries = vec![
        "  GPU COMPUTE  ".to_owned(),
        "stale_nonexistent_phrase".to_owned(),
    ];
    upsert_custom_niche_pack(&conn, &updated)?;

    let reloaded = get_niche_pack(&conn, "user_pre_v53")?.ok_or("reloaded custom pack missing")?;
    assert_eq!(
        reloaded.queries,
        vec![
            "rust ui".to_owned(),
            "gpu compute".to_owned(),
            "wgpu shader tutorial".to_owned(),
        ]
    );
    assert_eq!(reloaded.disabled_queries, vec!["gpu compute".to_owned()]);
    assert_eq!(reloaded.enabled_query_count(), 2);

    // Zero-Emoji guard rejects emoji inside `disabled_queries`
    let mut bad = reloaded.clone();
    let emoji = char::from_u32(0x1F525).unwrap_or('?');
    bad.disabled_queries = vec![format!("bad {emoji}")];
    assert!(upsert_custom_niche_pack(&conn, &bad).is_err());

    // 3. `list_pack_scan_cache_timestamps` returns stripped `cache_pack_key -> fetched_at_unix`
    let sample = make_test_outlier(
        "vid_s53_snap",
        "UC_S53_SNAP",
        "https://i.ytimg.com/vi/vid_s53_snap/hqdefault.jpg",
    );
    let snap_dt = Utc
        .with_ymd_and_hms(2026, 12, 23, 8, 30, 0)
        .single()
        .ok_or("valid snap_dt")?;
    commit_scan_results_at(
        &conn,
        "tech_ai:fresh:7d:s0:m0:o_viewCount",
        &[sample],
        &[],
        snap_dt,
    )?;
    let timestamps = list_pack_scan_cache_timestamps(&conn)?;
    assert_eq!(
        timestamps
            .get("tech_ai:fresh:7d:s0:m0:o_viewCount")
            .copied(),
        Some(snap_dt.timestamp())
    );

    Ok(())
}
