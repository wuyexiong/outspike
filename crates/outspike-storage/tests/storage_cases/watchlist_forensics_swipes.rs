use crate::{TestResult, make_test_outlier};
use outspike_core::models::WatchedChannel;
use outspike_storage::{StorageError, db::list_watched_channels, paths::AppPaths};
use tempfile::TempDir;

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
            channel_id: "UC_TWOMINPAPERS_00000002".to_owned(),
            channel_title: "Two Minute Papers".to_owned(),
            channel_handle: "@TwoMinutePapers".to_owned(),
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
    // Neither UC_FIRESHIP nor UC_TWOMINPAPERS requires online API resolution!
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

    let twomin = stored
        .iter()
        .find(|c| c.channel_id == "UC_TWOMINPAPERS_00000002")
        .ok_or("expected Two Minute Papers row")?;
    assert_eq!(twomin.group_name, "AI & Agents");
    assert_eq!(twomin.subs, 920_000);
    assert_eq!(twomin.median_views, 1_400_000);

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
fn remove_watched_channels_batch_atomic_savepoint_and_rollback_work() -> TestResult {
    use outspike_storage::db::{
        open_in_memory_db, remove_watched_channels_batch, upsert_watched_channels_batch,
    };

    let conn = open_in_memory_db()?;
    let seed_rows = vec![
        WatchedChannel {
            channel_id: "UC_PRUNE_BATCH_01".to_owned(),
            channel_title: "Batch One".to_owned(),
            channel_handle: "@batchone".to_owned(),
            subs: 20_000,
            median_views: 8_000,
            group_name: "AI & Agents".to_owned(),
            added_at_unix: 1_766_100_001,
        },
        WatchedChannel {
            channel_id: "UC_PRUNE_BATCH_02".to_owned(),
            channel_title: "Batch Two".to_owned(),
            channel_handle: "@batchtwo".to_owned(),
            subs: 45_000,
            median_views: 19_000,
            group_name: "AI & Agents".to_owned(),
            added_at_unix: 1_766_100_002,
        },
        WatchedChannel {
            channel_id: "UC_PRUNE_BATCH_03".to_owned(),
            channel_title: "Batch Three".to_owned(),
            channel_handle: "@batchthree".to_owned(),
            subs: 12_000,
            median_views: 4_500,
            group_name: "CS & Systems".to_owned(),
            added_at_unix: 1_766_100_003,
        },
    ];
    assert_eq!(upsert_watched_channels_batch(&conn, &seed_rows)?, 3);

    // 1. Empty slice is a zero-op
    assert_eq!(remove_watched_channels_batch(&conn, &[])?, 0);
    assert_eq!(list_watched_channels(&conn)?.len(), 3);

    // 2. Invalid blank ID mid-batch triggers SAVEPOINT rollback so earlier rows stay intact
    let invalid_batch = vec!["UC_PRUNE_BATCH_01".to_owned(), "   ".to_owned()];
    assert!(matches!(
        remove_watched_channels_batch(&conn, &invalid_batch),
        Err(StorageError::Validation(_))
    ));
    assert_eq!(
        list_watched_channels(&conn)?.len(),
        3,
        "SAVEPOINT rollback must preserve UC_PRUNE_BATCH_01 when a subsequent ID fails validation"
    );

    // 3. Valid batch deletes matching IDs atomically and ignores already-absent IDs
    let valid_batch = vec![
        "UC_PRUNE_BATCH_01".to_owned(),
        "UC_PRUNE_BATCH_03".to_owned(),
        "UC_PRUNE_NONEXISTENT".to_owned(),
    ];
    assert_eq!(remove_watched_channels_batch(&conn, &valid_batch)?, 2);

    let remaining = list_watched_channels(&conn)?;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].channel_id, "UC_PRUNE_BATCH_02");
    Ok(())
}
