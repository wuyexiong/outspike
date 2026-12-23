use crate::{TestResult, make_test_outlier};
use outspike_core::{
    i18n::Locale,
    youtube_api::{DEFAULT_LOCAL_PROXY, build_proxied_agent},
};
use outspike_storage::{
    StorageError,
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
    assert_eq!(
        defaults.outlier_view_mode,
        outspike_core::models::RadarViewMode::Grid
    );
    assert_eq!(
        defaults.fresh_view_mode,
        outspike_core::models::RadarViewMode::CompactTable
    );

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

    // 3. Blank theme name backfill, legacy right_inspector_* field ignore, and ui_radius clamp (0..=16)
    std::fs::write(
        &settings_path,
        r#"{"theme":"system","theme_dark":"   ","theme_light":"","ui_radius":99,"ui_scale":"extra_large","app_icon":"prism","window":{"width":1440.0,"height":900.0,"right_inspector_width":418.0,"right_inspector_open":true}}"#,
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
        locale: Locale::Ja,
        follow_system_locale: false,
        previous_locale: Some(Locale::ZhTw),
        theme: ThemePreference::System,
        theme_dark: "Catppuccin Mocha".to_owned(),
        theme_light: "Outspike Amber Ice Light".to_owned(),
        ui_radius: Some(12),
        ui_scale: UiScale::Large,
        app_icon: AppIcon::Obsidian,
        outlier_view_mode: outspike_core::models::RadarViewMode::CompactTable,
        fresh_view_mode: outspike_core::models::RadarViewMode::Grid,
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

    // 6. Legacy settings.json without `watchlist_roster_collapsed` defaults to `false`, and `true` round-trips cleanly
    let roster_settings_path = temp.path().join("watchlist_roster_settings.json");
    std::fs::write(
        &roster_settings_path,
        r#"{"window":{"width":1280.0,"height":800.0}}"#,
    )?;
    let legacy_roster = load_settings_from(&roster_settings_path)?;
    assert!(!legacy_roster.window.watchlist_roster_collapsed);

    let mut collapsed_roster = legacy_roster;
    collapsed_roster.window.watchlist_roster_collapsed = true;
    save_settings_to(&roster_settings_path, &collapsed_roster)?;
    let reloaded_roster = load_settings_from(&roster_settings_path)?;
    assert!(reloaded_roster.window.watchlist_roster_collapsed);
    Ok(())
}
