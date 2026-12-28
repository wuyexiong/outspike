use chrono::{TimeZone, Utc};
use outspike_core::{
    models::{
        ChannelRecentUpload, ContentStyle, QuotaSpendEntry, RadarMode, SourceMode,
        StudyWorkflowStatus, VideoOutlier, VideoStudyNote, WatchedChannel,
    },
    scoring::format_duration,
    youtube_api::ApiCacheStore,
};
use outspike_storage::{
    StorageError,
    db::{
        SqliteApiCache, commit_non_discovery_results, commit_scan_results_at, get_api_cache_at,
        get_cached_outlier_by_id, list_cached_outliers_for_mode, list_persisted_outlier_entries,
        open_db, put_api_cache_at, read_pt_quota_at, record_quota_spend_entry_at,
        save_cached_outlier, upsert_video_study_note,
    },
    paths::{AppPaths, sanitize_video_id_filename},
    thumb_cache::measure_app_cache_bytes,
    watchlist_io::merge_existing_watchlist_channels_only,
};
use std::sync::Arc;
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn make_discovery_outlier(video_id: &str, views: u64) -> VideoOutlier {
    VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: "Solo SaaS $40K MRR Breakdown".to_owned(),
        description: "Full teardown".to_owned(),
        channel_id: "UC_DISC_0000000000000001".to_owned(),
        channel_title: "SaaS Scout".to_owned(),
        channel_handle: "@saasscout".to_owned(),
        channel_url: "https://www.youtube.com/@saasscout".to_owned(),
        published_at: "2026-12-10".to_owned(),
        age_days: 10.0,
        age_hours: 240.0,
        duration_sec: 720,
        duration_fmt: format_duration(720),
        views,
        likes: views / 20,
        comments: 150,
        views_per_day: views / 10,
        views_per_hour: views / 240,
        thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: "indie_saas".to_owned(),
        lane_label: "Indie SaaS".to_owned(),
        matched_query: "solo saas mrr".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs: 8_000,
        channel_video_count: 25,
        median_views: 5_000,
        recent_longform_count: 15,
        outlier_multiplier: views as f64 / 5_000.0,
        velocity_multiplier: views as f64 / 5_000.0,
        views_to_subs: views as f64 / 8_000.0,
        is_consistent_winner: false,
        effective_outlier_score: views as f64 / 5_000.0,
        teardown_priority_score: 18.0,
        recent_uploads: vec![ChannelRecentUpload {
            video_id: "base_vid_01".to_owned(),
            title: "Baseline Upload".to_owned(),
            views: 5_000,
            duration_sec: 640,
            published_at: "2026-11-20T10:00:00Z".to_owned(),
        }],
        is_bookmarked: false,
    }
}

#[test]
fn non_discovery_upserts_preserve_discovery_provenance_and_baseline() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    let scan_dt = Utc
        .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
        .single()
        .ok_or("valid dt")?;
    let discovered = Arc::new(make_discovery_outlier("vidDISC0001", 100_000));
    commit_scan_results_at(
        &conn,
        "pack_outliers:indie_saas:mode_outlier:lang_en",
        std::slice::from_ref(&discovered),
        &[],
        scan_dt,
    )?;

    // Simulate a direct URL inspect / Creator Lab upsert with non-discovery pack_id and empty baseline
    let mut direct_copy = make_discovery_outlier("vidDISC0001", 145_000);
    "direct_inspect".clone_into(&mut direct_copy.pack_id);
    "Direct Inspect".clone_into(&mut direct_copy.lane_label);
    direct_copy.matched_query.clear();
    direct_copy.source_mode = SourceMode::Mined;
    direct_copy.median_views = 0;
    direct_copy.recent_longform_count = 0;
    direct_copy.recent_uploads.clear();

    commit_non_discovery_results(
        &conn,
        "direct_inspect",
        &[Arc::new(direct_copy.clone())],
        &[],
    )?;
    save_cached_outlier(&conn, &direct_copy)?;

    let reloaded =
        get_cached_outlier_by_id(&conn, "vidDISC0001")?.ok_or("expected cached outlier")?;
    assert_eq!(reloaded.views, 145_000);
    assert_eq!(reloaded.pack_id, "indie_saas");
    assert_eq!(reloaded.lane_label, "Indie SaaS");
    assert_eq!(reloaded.matched_query, "solo saas mrr");
    assert_eq!(reloaded.source_mode, SourceMode::Search);
    assert_eq!(reloaded.median_views, 5_000);
    assert_eq!(reloaded.recent_longform_count, 15);
    assert_eq!(reloaded.recent_uploads.len(), 1);

    // Must remain visible in Outlier mode pool and keep `last_pack_id = pack_outliers:indie_saas...`
    let mode_pool = list_cached_outliers_for_mode(&conn, RadarMode::Outlier)?;
    assert_eq!(mode_pool.len(), 1);
    assert_eq!(mode_pool[0].pack_id, "indie_saas");

    let entries = list_persisted_outlier_entries(&conn)?;
    assert_eq!(entries.len(), 1);
    assert!(entries[0].pools.in_outlier_pool);
    let last_pack_id: String = conn.query_row(
        "SELECT last_pack_id FROM saved_outliers WHERE video_id = 'vidDISC0001'",
        [],
        |row| row.get(0),
    )?;
    assert!(last_pack_id.starts_with("pack_outliers:indie_saas"));
    Ok(())
}

#[test]
fn live_quota_spend_is_persisted_once_without_double_counting_on_commit() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    let now = Utc::now();
    let mut entry = QuotaSpendEntry {
        endpoint: "search".to_owned(),
        units: 100,
        created_at_unix: now.timestamp(),
        persisted: false,
    };

    {
        let mut cache = SqliteApiCache::new(&conn).with_ttl_secs(3600);
        cache.record_live_spend(&mut entry);
    }
    assert!(entry.persisted);
    assert_eq!(read_pt_quota_at(&conn, now)?.used_units, 100);

    // Subsequent commit_scan_results_at and record_quota_spend_entry_at must skip already-persisted entry
    record_quota_spend_entry_at(&conn, &entry, now)?;
    commit_scan_results_at(
        &conn,
        "pack_outliers:indie_saas:mode_outlier:lang_en",
        &[],
        &[entry],
        now,
    )?;
    assert_eq!(read_pt_quota_at(&conn, now)?.used_units, 100);
    Ok(())
}

#[test]
fn api_cache_ttl_zero_and_backward_clock_skew_return_miss() -> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    let t0 = 1_766_500_000_i64;
    put_api_cache_at(&conn, "videos?id=abc", "videos", r#"{"items":[]}"#, t0)?;

    // ttl_secs <= 0 (--refresh semantics) must never hit even on exact same second
    assert!(get_api_cache_at(&conn, "videos?id=abc", t0, 0)?.is_none());
    assert!(get_api_cache_at(&conn, "videos?id=abc", t0, -1)?.is_none());

    // Backward wall-clock skew (fetched_at > now_unix) must treat entry as miss instead of immortal
    assert!(get_api_cache_at(&conn, "videos?id=abc", t0 - 5, 86_400)?.is_none());
    assert!(get_api_cache_at(&conn, "videos?id=abc", t0, 86_400)?.is_some());
    Ok(())
}

#[test]
fn video_id_filename_sanitizer_and_storyboard_byte_accounting_are_strict() -> TestResult {
    assert_eq!(
        sanitize_video_id_filename("-abc_123XYZ").as_deref(),
        Some("-abc_123XYZ")
    );
    for invalid in [
        "",
        "   ",
        "../secret",
        "a/b",
        "a\\b",
        "vid:stream",
        "CON",
        "con",
        "prn",
        "AUX",
        "nul",
        "COM1",
        "com9",
        "LPT1",
        "lpt9",
        &"a".repeat(65),
    ] {
        assert!(
            sanitize_video_id_filename(invalid).is_none(),
            "expected '{invalid}' to be rejected"
        );
    }

    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let _conn = open_db(&paths.sqlite_db_path())?;

    let base_bytes = measure_app_cache_bytes(&paths);
    std::fs::write(paths.thumb_cache_dir().join("vidA.jpg"), vec![1_u8; 1_024])?;
    std::fs::write(
        paths.storyboard_cache_dir().join("vidA_s0.jpg"),
        vec![2_u8; 2_048],
    )?;
    let after_bytes = measure_app_cache_bytes(&paths);
    assert!(
        after_bytes >= base_bytes + 3_072,
        "expected measure_app_cache_bytes to include both thumbs and storyboards ({base_bytes} -> {after_bytes})"
    );
    Ok(())
}

#[test]
fn study_notes_enforce_zero_emoji_and_watchlist_refresh_merge_never_resurrects_deleted()
-> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    let forbidden_fire = "\u{1F525}";
    let bad_note = VideoStudyNote {
        video_id: "vidNOTE0001".to_owned(),
        workflow_status: StudyWorkflowStatus::Adaptable,
        takeaway_note: format!("Great hook {forbidden_fire}"),
        tags: vec!["hook".to_owned()],
        updated_at_unix: 1_766_500_000,
    };
    assert!(matches!(
        upsert_video_study_note(&conn, &bad_note),
        Err(StorageError::Validation(_))
    ));

    let mut current = vec![WatchedChannel {
        channel_id: "UC_KEEP_0000000000000001".to_owned(),
        channel_title: "Keep Creator".to_owned(),
        channel_handle: "@keepcreator".to_owned(),
        subs: 10_000,
        median_views: 4_000,
        group_name: "Renamed Group".to_owned(),
        added_at_unix: 1_766_000_000,
    }];
    let worker_results = vec![
        WatchedChannel {
            channel_id: "UC_KEEP_0000000000000001".to_owned(),
            channel_title: "Keep Creator Updated".to_owned(),
            channel_handle: "@keepcreator".to_owned(),
            subs: 12_500,
            median_views: 5_200,
            group_name: "Stale Group".to_owned(),
            added_at_unix: 1_766_000_000,
        },
        WatchedChannel {
            channel_id: "UC_DELETED_MID_SCAN_0002".to_owned(),
            channel_title: "Deleted Mid Scan".to_owned(),
            channel_handle: "@deletedmidscan".to_owned(),
            subs: 50_000,
            median_views: 20_000,
            group_name: String::new(),
            added_at_unix: 1_766_000_010,
        },
    ];
    let obsolete_stubs = merge_existing_watchlist_channels_only(&mut current, worker_results);
    assert_eq!(obsolete_stubs.len(), 0);
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].channel_id, "UC_KEEP_0000000000000001");
    assert_eq!(current[0].subs, 12_500);
    assert_eq!(current[0].median_views, 5_200);
    assert_eq!(current[0].group_name, "Renamed Group");
    Ok(())
}

#[test]
fn open_db_heals_stale_uncustomized_builtin_pack_seeds_even_when_user_version_matches() -> TestResult
{
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();

    {
        let conn = open_db(&db_path)?;
        // Customize `tech_ai` (`seeds_customized = 1`), while simulating an older v0.2.0 binary
        // overwriting uncustomized `indie_saas` (`seeds_customized = 0`) without touching `PRAGMA user_version`.
        conn.execute(
            "UPDATE niche_packs
             SET fresh_queries_json = '[\"custom_ai_seed\"]', seeds_customized = 1
             WHERE id = 'tech_ai'",
            [],
        )?;
        conn.execute(
            "UPDATE niche_packs
             SET fresh_queries_json = '[\"stale_v020_seed\"]'
             WHERE id = 'indie_saas' AND seeds_customized = 0",
            [],
        )?;
    }

    // Re-opening must detect stale uncustomized built-in seeds and heal `indie_saas` while preserving `tech_ai`.
    let reopened = open_db(&db_path)?;
    let indie = outspike_storage::db::get_niche_pack(&reopened, "indie_saas")?
        .ok_or("indie_saas pack missing")?;
    let expected_factory = outspike_core::niche_presets::find_builtin_pack("indie_saas")
        .ok_or("factory indie_saas missing")?;
    assert_eq!(indie.fresh_queries, expected_factory.fresh_queries);

    let tech = outspike_storage::db::get_niche_pack(&reopened, "tech_ai")?
        .ok_or("tech_ai pack missing")?;
    assert_eq!(tech.fresh_queries, vec!["custom_ai_seed".to_owned()]);
    Ok(())
}

#[test]
fn custom_pack_delete_purges_parameterized_last_pack_id_outliers_and_builtin_heal_checks_all_packs()
-> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    // 1. Create custom pack `coffee_roasting` and commit unprefixed parameterized `cache_pack_key`
    let custom_pack = outspike_core::models::NichePack {
        id: "coffee_roasting".to_owned(),
        name_en: "Coffee Roasting".to_owned(),
        name_zh: "咖啡烘焙".to_owned(),
        icon: "Flame".to_owned(),
        queries: vec!["home coffee roasting".to_owned()],
        fresh_queries: vec!["espresso workflow".to_owned()],
        default_lang: "en".to_owned(),
        default_max_subs: 30_000,
        is_builtin: false,
        is_pinned: true,
        sort_order: 250,
        ..outspike_core::models::NichePack::default()
    };
    outspike_storage::db::upsert_custom_niche_pack(&conn, &custom_pack)?;

    let mut unbookmarked = make_discovery_outlier("vid_coffee_unbm", 90_000);
    unbookmarked.pack_id = "coffee_roasting".to_owned();
    let mut bookmarked = make_discovery_outlier("vid_coffee_bm", 120_000);
    bookmarked.pack_id = "coffee_roasting".to_owned();
    bookmarked.is_bookmarked = true;

    let cache_pack_key =
        "coffee_roasting:outlier:90d:md180:s30000:v15000:m35:vs30:o_relevance:q_abc123";
    outspike_storage::db::commit_scan_results_for_mode(
        &conn,
        cache_pack_key,
        RadarMode::Outlier,
        &[Arc::new(unbookmarked), Arc::new(bookmarked)],
        &[],
    )?;

    assert!(outspike_storage::db::delete_custom_niche_pack(
        &conn,
        "coffee_roasting"
    )?);
    assert!(
        get_cached_outlier_by_id(&conn, "vid_coffee_unbm")?.is_none(),
        "deleting custom pack must purge unbookmarked rows keyed by `{cache_pack_key}`"
    );
    assert!(
        get_cached_outlier_by_id(&conn, "vid_coffee_bm")?.is_some(),
        "deleting custom pack must preserve bookmarked rows"
    );

    // 2. Customizing `indie_saas` must NOT prevent `open_db` from healing stale `biz_finance` seeds
    conn.execute(
        "UPDATE niche_packs SET queries_json = '[\"my_indie\"]', seeds_customized = 1 WHERE id = 'indie_saas'",
        [],
    )?;
    conn.execute(
        "UPDATE niche_packs SET fresh_queries_json = '[\"stale_fin\"]' WHERE id = 'biz_finance' AND seeds_customized = 0",
        [],
    )?;
    drop(conn);

    let reopened = open_db(&paths.sqlite_db_path())?;
    let fin = outspike_storage::db::get_niche_pack(&reopened, "biz_finance")?
        .ok_or("biz_finance missing")?;
    let exp_fin = outspike_core::niche_presets::find_builtin_pack("biz_finance")
        .ok_or("factory biz_finance missing")?;
    assert_eq!(fin.fresh_queries, exp_fin.fresh_queries);
    Ok(())
}

#[test]
fn non_discovery_merge_recomputes_velocity_multiplier_and_ensure_dirs_rejects_symlinks()
-> TestResult {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    let mut disc = make_discovery_outlier("vid_vel_merge", 100_000);
    disc.published_at = "2026-12-20T00:00:00Z".to_owned();
    disc.age_hours = 10.0;
    disc.views_per_hour = 10_000;
    disc.channel_video_count = 42;
    disc.median_views = 10_000;
    disc.recent_uploads = vec![
        ChannelRecentUpload {
            video_id: "sib_1".to_owned(),
            title: "Sibling 1".to_owned(),
            views: 10_000,
            duration_sec: 600,
            published_at: "2026-12-19T14:00:00Z".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "sib_2".to_owned(),
            title: "Sibling 2".to_owned(),
            views: 10_000,
            duration_sec: 600,
            published_at: "2026-12-19T14:00:00Z".to_owned(),
        },
    ];
    commit_scan_results_at(
        &conn,
        "indie_saas",
        &[Arc::new(disc)],
        &[],
        Utc.with_ymd_and_hms(2026, 12, 20, 10, 0, 0)
            .single()
            .ok_or("invalid timestamp")?,
    )?;

    // Simulate a later unbaselined 0-median Watchlist RSS hit updating views to 150_000
    let mut rss_hit = make_discovery_outlier("vid_vel_merge", 150_000);
    rss_hit.pack_id = "watchlist_rss".to_owned();
    rss_hit.published_at = "2026-12-20T00:00:00Z".to_owned();
    rss_hit.age_hours = 10.0;
    rss_hit.views_per_hour = 15_000;
    rss_hit.subs = 0;
    rss_hit.channel_video_count = 0;
    rss_hit.median_views = 0;
    rss_hit.recent_uploads.clear();
    rss_hit.outlier_multiplier = 1.0;
    rss_hit.velocity_multiplier = 1.0;
    rss_hit.effective_outlier_score = 1.0;
    rss_hit.teardown_priority_score = 1.0;

    commit_non_discovery_results(&conn, "watchlist_rss", &[Arc::new(rss_hit)], &[])?;

    let merged =
        get_cached_outlier_by_id(&conn, "vid_vel_merge")?.ok_or("merged outlier missing")?;
    assert_eq!(merged.channel_video_count, 42);
    assert_eq!(merged.outlier_multiplier, 15.0);
    assert!(
        merged.velocity_multiplier > 10.0,
        "expected recomputed velocity_multiplier > 10.0, got {}",
        merged.velocity_multiplier
    );
    assert!(merged.effective_outlier_score >= 15.0);

    #[cfg(unix)]
    {
        let real_target = temp.path().join("real_dir");
        std::fs::create_dir_all(&real_target)?;
        let symlink_cfg = temp.path().join("sym_cfg");
        std::os::unix::fs::symlink(&real_target, &symlink_cfg)?;
        let bad_paths = AppPaths::from_isolated_root(&symlink_cfg);
        assert!(
            bad_paths.ensure_dirs().is_err(),
            "ensure_dirs must reject symlinked config_dir"
        );
    }

    Ok(())
}
