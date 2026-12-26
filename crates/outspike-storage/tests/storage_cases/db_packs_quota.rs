use crate::{TestResult, make_test_outlier};
use chrono::{TimeZone, Utc};
use outspike_core::{
    models::{HotComment, NichePack, QuotaSpendEntry, TranscriptSegment, WatchedChannel},
    niche_presets::{PACK_INDIE_SAAS, PACK_PETS_ANIMALS},
};
use outspike_storage::{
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
};
use std::sync::Arc;
use tempfile::TempDir;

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
        "hidden_videos",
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
        default_lang: "en".to_owned(),
        default_max_subs: 10_000,
        is_builtin: false,
        sort_order: 1,
        ..NichePack::default()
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
        fresh_queries: vec!["espresso machine".to_owned(), "coffee roasting".to_owned()],
        default_lang: "en".to_owned(),
        default_max_subs: 30_000,
        is_builtin: false,
        is_pinned: true,
        sort_order: 110,
        ..NichePack::default()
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
        persisted: false,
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

#[test]
fn v1_dual_pool_isolation_legacy_migration_pinning_and_builtin_seed_customization() -> TestResult {
    use outspike_core::models::RadarMode;
    use outspike_storage::db::{
        commit_non_discovery_results, commit_scan_results_for_mode, init_connection,
        list_bookmarked_outliers, list_cached_outliers_for_mode, list_persisted_outlier_entries,
        reset_single_builtin_niche_pack, set_niche_pack_pinned, update_builtin_niche_pack_config,
    };
    use rusqlite::Connection;

    // 1. Simulate a pre-V1 legacy SQLite database without `fresh_queries_json`, `is_pinned`, or `in_*_pool`
    let temp = TempDir::new()?;
    let db_path = temp.path().join("legacy_upgrade.db");
    {
        let raw_conn = Connection::open(&db_path)?;
        raw_conn.execute_batch(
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
            CREATE TABLE saved_outliers (
                video_id         TEXT PRIMARY KEY,
                channel_id       TEXT NOT NULL,
                payload_json     TEXT NOT NULL,
                is_bookmarked    INTEGER NOT NULL DEFAULT 0,
                last_pack_id     TEXT,
                updated_at_unix  INTEGER NOT NULL
            );
            INSERT INTO niche_packs VALUES ('indie_saas', 'Indie SaaS', '独立开发', 'Rocket', '[\"legacy\"]', 'en', 50000, 1, 10);
            INSERT INTO niche_packs VALUES ('cycling_gear', 'Cycling', '骑行', 'Bike', '[\"legacy\"]', 'en', 50000, 1, 60);
            INSERT INTO niche_packs VALUES ('user_custom_1', 'My Pack', '我的自建', 'Code', '[\"my seed\"]', 'en', 30000, 0, 120);",
        )?;
        let v_out = make_test_outlier("vid_leg_out", "UC_OUT", "https://example.com/1.jpg");
        let v_fresh = make_test_outlier("vid_leg_fresh", "UC_MEGA", "https://example.com/2.jpg");
        let v_wl = make_test_outlier("vid_leg_wl", "UC_WL", "https://example.com/3.jpg");
        raw_conn.execute(
            "INSERT INTO saved_outliers VALUES (?1, 'UC_OUT', ?2, 0, 'indie_saas', 100)",
            rusqlite::params!["vid_leg_out", serde_json::to_string(v_out.as_ref())?],
        )?;
        raw_conn.execute(
            "INSERT INTO saved_outliers VALUES (?1, 'UC_MEGA', ?2, 0, 'tech_ai:fresh:7d:s0:m0:o_viewCount', 101)",
            rusqlite::params!["vid_leg_fresh", serde_json::to_string(v_fresh.as_ref())?],
        )?;
        raw_conn.execute(
            "INSERT INTO saved_outliers VALUES (?1, 'UC_WL', ?2, 1, 'watchlist_rss_fast_radar', 102)",
            rusqlite::params!["vid_leg_wl", serde_json::to_string(v_wl.as_ref())?],
        )?;
        init_connection(&raw_conn)?;
    }

    // Reopen via `open_db` to verify idempotence across multiple openings
    let conn = open_db(&db_path)?;
    let indie = get_niche_pack(&conn, "indie_saas")?.ok_or("indie_saas missing")?;
    let cycling = get_niche_pack(&conn, "cycling_gear")?.ok_or("cycling_gear missing")?;
    let custom = get_niche_pack(&conn, "user_custom_1")?.ok_or("user_custom_1 missing")?;
    assert!(indie.is_pinned);
    assert_eq!(indie.fresh_queries.len(), 6);
    assert!(!cycling.is_pinned);
    assert_eq!(cycling.fresh_queries.len(), 5);
    assert!(
        custom.is_pinned,
        "legacy user custom packs must auto-pin on upgrade"
    );

    // Verify legacy `:fresh:` and `watchlist` rows were isolated out of `in_outlier_pool`!
    let outlier_only = list_cached_outliers_for_mode(&conn, RadarMode::Outlier)?;
    let fresh_only = list_cached_outliers_for_mode(&conn, RadarMode::FreshBreakout)?;
    assert_eq!(outlier_only.len(), 1);
    assert_eq!(outlier_only[0].video_id, "vid_leg_out");
    assert_eq!(fresh_only.len(), 1);
    assert_eq!(fresh_only[0].video_id, "vid_leg_fresh");
    assert_eq!(list_bookmarked_outliers(&conn)?.len(), 1);

    // 2. Pin/unpin persists across `open_db` without getting clobbered by `seed_builtin_niche_packs`
    assert!(set_niche_pack_pinned(&conn, "indie_saas", false)?);
    assert!(set_niche_pack_pinned(&conn, "cycling_gear", true)?);
    drop(conn);

    let conn = open_db(&db_path)?;
    assert!(
        !get_niche_pack(&conn, "indie_saas")?
            .ok_or("indie")?
            .is_pinned
    );
    assert!(
        get_niche_pack(&conn, "cycling_gear")?
            .ok_or("cycling")?
            .is_pinned
    );

    // 3. Built-in dual-track seed customization survives `open_db` and restores cleanly via `reset_single_builtin_niche_pack`
    let mut edited_cycling = get_niche_pack(&conn, "cycling_gear")?.ok_or("cycling")?;
    edited_cycling.queries = vec!["custom gravel bike build breakdown".to_owned()];
    edited_cycling.fresh_queries = vec!["gravel bike".to_owned(), "shimano di2".to_owned()];
    edited_cycling.disabled_fresh_queries = vec!["SHIMANO DI2".to_owned()];
    update_builtin_niche_pack_config(&conn, &edited_cycling)?;
    drop(conn);

    let conn = open_db(&db_path)?;
    let persisted_cycling = get_niche_pack(&conn, "cycling_gear")?.ok_or("cycling")?;
    assert_eq!(
        persisted_cycling.queries,
        vec!["custom gravel bike build breakdown".to_owned()]
    );
    assert_eq!(
        persisted_cycling.fresh_queries,
        vec!["gravel bike".to_owned(), "shimano di2".to_owned()]
    );
    assert_eq!(
        persisted_cycling.disabled_fresh_queries,
        vec!["shimano di2".to_owned()]
    );

    let restored = reset_single_builtin_niche_pack(&conn, "cycling_gear")?.ok_or("restored")?;
    assert_eq!(restored.queries.len(), 6);
    assert_eq!(restored.disabled_fresh_queries.len(), 0);
    assert!(
        restored.is_pinned,
        "single-pack seed restore preserves current pin state"
    );

    // 4. Live scan dual-pool physical isolation: Mega-channel FreshBreakout hit NEVER enters Outlier pool,
    //    while a video genuinely hit by both modes belongs to both pools (`MAX(...)`), and Watchlist stays out of both.
    let v_mega = make_test_outlier(
        "vid_mega_fresh",
        "UC_3M_SUBS",
        "https://example.com/mega.jpg",
    );
    let v_shared = make_test_outlier(
        "vid_shared_gem",
        "UC_20K_SUBS",
        "https://example.com/gem.jpg",
    );
    let v_watch = make_test_outlier(
        "vid_watch_only",
        "UC_WATCH_CH",
        "https://example.com/wl.jpg",
    );

    commit_scan_results_for_mode(
        &conn,
        "tech_ai:fresh:7d:s0:m0:o_viewCount",
        RadarMode::FreshBreakout,
        &[Arc::clone(&v_mega), Arc::clone(&v_shared)],
        &[],
    )?;
    commit_scan_results_for_mode(
        &conn,
        "tech_ai",
        RadarMode::Outlier,
        &[Arc::clone(&v_shared)],
        &[],
    )?;
    commit_non_discovery_results(
        &conn,
        "watchlist_rss_fast_radar",
        &[Arc::clone(&v_watch)],
        &[],
    )?;

    let entries = list_persisted_outlier_entries(&conn)?;
    let find_pools = |vid: &str| {
        entries
            .iter()
            .find(|e| e.outlier.video_id == vid)
            .map(|e| e.pools)
    };
    let mega_pools = find_pools("vid_mega_fresh").ok_or("mega row")?;
    assert!(!mega_pools.in_outlier_pool);
    assert!(mega_pools.in_fresh_pool);

    let shared_pools = find_pools("vid_shared_gem").ok_or("shared row")?;
    assert!(shared_pools.in_outlier_pool);
    assert!(shared_pools.in_fresh_pool);

    let watch_pools = find_pools("vid_watch_only").ok_or("watch row")?;
    assert!(!watch_pools.in_outlier_pool);
    assert!(!watch_pools.in_fresh_pool);

    Ok(())
}

#[test]
fn hidden_videos_persist_across_cache_clear_and_rescans() -> TestResult {
    let conn = outspike_storage::db::open_in_memory_db()?;

    // Reject empty IDs cleanly
    assert!(outspike_storage::db::hide_video(&conn, "   ").is_err());
    assert!(!outspike_storage::db::is_video_hidden(&conn, "vid_h1")?);

    // Idempotent hide + listing
    assert!(outspike_storage::db::hide_video(&conn, "vid_h1")?);
    assert!(!outspike_storage::db::hide_video(&conn, "vid_h1")?);
    assert!(outspike_storage::db::hide_video(&conn, "vid_h2")?);
    assert!(outspike_storage::db::hide_video(&conn, "vid_h3")?);
    assert!(outspike_storage::db::is_video_hidden(&conn, "vid_h1")?);
    assert_eq!(outspike_storage::db::list_hidden_video_ids(&conn)?.len(), 3);

    // Clearing transient scan cache & committing fresh scan results must NEVER clear hidden_videos
    let sample = make_test_outlier("vid_h1", "UC_HIDE_1", "indie_saas");
    outspike_storage::db::commit_scan_results_for_mode(
        &conn,
        "indie_saas",
        outspike_core::models::RadarMode::Outlier,
        &[sample],
        &[],
    )?;
    let _ = outspike_storage::db::clear_transient_scan_cache(&conn)?;
    assert!(outspike_storage::db::is_video_hidden(&conn, "vid_h1")?);
    assert_eq!(outspike_storage::db::list_hidden_video_ids(&conn)?.len(), 3);

    // Single unhide + batch unhide + clear all
    assert!(outspike_storage::db::unhide_video(&conn, "vid_h1")?);
    assert!(!outspike_storage::db::unhide_video(&conn, "vid_h1")?);
    assert!(!outspike_storage::db::is_video_hidden(&conn, "vid_h1")?);

    let batch_removed = outspike_storage::db::unhide_videos_batch(
        &conn,
        &["vid_h2".to_owned(), "nonexistent".to_owned()],
    )?;
    assert_eq!(batch_removed, 1);
    assert_eq!(
        outspike_storage::db::list_hidden_video_ids(&conn)?,
        vec!["vid_h3".to_owned()]
    );

    let cleared = outspike_storage::db::clear_hidden_videos(&conn)?;
    assert_eq!(cleared, 1);
    assert_eq!(outspike_storage::db::list_hidden_video_ids(&conn)?.len(), 0);

    Ok(())
}
