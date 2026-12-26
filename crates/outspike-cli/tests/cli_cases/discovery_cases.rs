use super::{TestResult, make_video, run_cli_bin, seed_isolated_cli_workspace};
use outspike_core::{
    briefing::{AtomSearchReport, ScanDiscoveryReport, WatchlistHotReport},
    dossier::{DossierScope, SOURCE_DOSSIER_SCHEMA_VERSION, SourceDossier},
    models::{
        HotComment, RadarMode, ScanParams, SortBy, TranscriptSegment, WatchedChannel,
        WatchlistDurationMode,
    },
    niche_presets::{contains_forbidden_emoji, find_builtin_pack},
    retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, build_video_forensics_ext,
        detect_retention_peaks,
    },
};
use outspike_storage::db::{
    commit_scan_results, hide_video, open_db, save_cached_outlier, save_hot_comments,
    save_transcript, unhide_video, upsert_video_forensics_ext, upsert_watched_channel,
};
use std::{process::Command, sync::Arc};

#[test]
fn cli_watchlist_hot_scan_and_dossier_work_across_cache_and_offline_modes() -> TestResult {
    let (_temp, paths) = seed_isolated_cli_workspace()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    let ch_ai = WatchedChannel {
        channel_id: "UC_WL_AI_000000000000001".to_owned(),
        channel_title: "AI Systems Lab".to_owned(),
        channel_handle: "@aisystemslab".to_owned(),
        subs: 24_000,
        median_views: 15_000,
        group_name: "AI & Dev".to_owned(),
        added_at_unix: 1_766_000_000,
    };
    let ch_indie = WatchedChannel {
        channel_id: "UC_WL_INDIE_000000000002".to_owned(),
        channel_title: "Indie Revenue".to_owned(),
        channel_handle: "@indierevenue".to_owned(),
        subs: 11_000,
        median_views: 8_000,
        group_name: "Indie App".to_owned(),
        added_at_unix: 1_766_000_010,
    };
    let ch_ungrp = WatchedChannel {
        channel_id: "UC_WL_UNGRP_000000000003".to_owned(),
        channel_title: "Solo Craft".to_owned(),
        channel_handle: "@solocraft".to_owned(),
        subs: 6_200,
        median_views: 4_500,
        group_name: String::new(),
        added_at_unix: 1_766_000_020,
    };
    upsert_watched_channel(&conn, &ch_ai)?;
    upsert_watched_channel(&conn, &ch_indie)?;
    upsert_watched_channel(&conn, &ch_ungrp)?;

    let mut wl_6h_long = make_video(
        "wlCLI000001",
        "Local AI Coding Agent 24h Surge Test",
        96_000,
        24_000,
        6.4,
        780,
    );
    wl_6h_long.channel_id = ch_ai.channel_id.clone();
    wl_6h_long.channel_title = ch_ai.channel_title.clone();
    wl_6h_long.age_hours = 6.0;
    wl_6h_long.age_days = 0.25;
    wl_6h_long.views_per_hour = 16_000;
    wl_6h_long.views_per_day = 384_000;
    wl_6h_long.pack_id = "tech_ai".to_owned();
    wl_6h_long.description = "\
00:00 Hook & Benchmark
03:10 Local SQLite Stack
08:20 Cost Math

Tools mentioned:
- Cursor IDE: https://www.cursor.com/?utm_source=youtube&ref=desc1
- Source Repo: https://github.com/outspike/agent-bench?ref=main&utm_medium=video
"
    .to_owned();

    let mut wl_3d_short = make_video(
        "wlCLI000002",
        "90-Second MCP Server Launch Demo",
        180_000,
        24_000,
        12.0,
        95,
    );
    wl_3d_short.channel_id = ch_ai.channel_id.clone();
    wl_3d_short.channel_title = ch_ai.channel_title.clone();
    wl_3d_short.age_hours = 72.0;
    wl_3d_short.age_days = 3.0;
    wl_3d_short.views_per_hour = 2_500;
    wl_3d_short.views_per_day = 60_000;

    let mut wl_2h_shorts = make_video(
        "wlCLI000003",
        "Crazy GPU Trick #shorts",
        420_000,
        24_000,
        28.0,
        42,
    );
    wl_2h_shorts.channel_id = ch_ai.channel_id.clone();
    wl_2h_shorts.channel_title = ch_ai.channel_title.clone();
    wl_2h_shorts.age_hours = 2.0;
    wl_2h_shorts.age_days = 0.08;
    wl_2h_shorts.views_per_hour = 210_000;
    wl_2h_shorts.views_per_day = 5_040_000;

    let mut wl_12d_indie = make_video(
        "wlCLI000004",
        "How One iOS Paywall Made $95K",
        650_000,
        11_000,
        81.25,
        900,
    );
    wl_12d_indie.channel_id = ch_indie.channel_id.clone();
    wl_12d_indie.channel_title = ch_indie.channel_title.clone();
    wl_12d_indie.age_hours = 288.0;
    wl_12d_indie.age_days = 12.0;
    wl_12d_indie.views_per_hour = 2_256;
    wl_12d_indie.views_per_day = 54_166;
    wl_12d_indie.pack_id = "custom:ios paywall".to_owned();
    wl_12d_indie.matched_query = "ios paywall".to_owned();

    let mut wl_4d_ungrp = make_video(
        "wlCLI000005",
        "Why Static Binaries Win on Windows",
        54_000,
        6_200,
        12.0,
        620,
    );
    wl_4d_ungrp.channel_id = ch_ungrp.channel_id.clone();
    wl_4d_ungrp.channel_title = ch_ungrp.channel_title.clone();
    wl_4d_ungrp.age_hours = 96.0;
    wl_4d_ungrp.age_days = 4.0;
    wl_4d_ungrp.views_per_hour = 562;
    wl_4d_ungrp.views_per_day = 13_500;

    for v in [
        &wl_6h_long,
        &wl_3d_short,
        &wl_2h_shorts,
        &wl_12d_indie,
        &wl_4d_ungrp,
    ] {
        save_cached_outlier(&conn, v)?;
    }

    let mut d1 = make_video(
        "vidDOS00001",
        "Cursor Agent Cost Audit After 30 Days",
        240_000,
        8_500,
        24.0,
        780,
    );
    d1.age_hours = 18.0;
    d1.age_days = 0.75;
    d1.views_per_hour = 13_333;
    d1.views_per_day = 320_000;
    d1.description = "\
00:00 Hook & Totals
03:00 Token Billing Audit
09:00 Final Verdict

Tools:
- Cursor IDE: https://www.cursor.com/?utm_source=yt&ref=creator
- Benchmark Repo: https://github.com/outspike/cost-audit
"
    .to_owned();
    let mut d2 = make_video(
        "vidDOS00002",
        "Why Our Team Switched to Local AI Agents",
        195_000,
        6_100,
        19.5,
        700,
    );
    d2.age_hours = 30.0;
    d2.age_days = 1.25;
    d2.views_per_hour = 6_500;
    d2.views_per_day = 156_000;
    d2.description = "\
00:00 Intro
04:00 Latency Results

Links:
- Cursor: https://cursor.com/
- Docs: https://docs.rs/ureq?utm_campaign=desc
"
    .to_owned();
    save_cached_outlier(&conn, &d1)?;
    save_cached_outlier(&conn, &d2)?;

    let d1_comments = vec![HotComment {
        comment_id: "dc1".to_owned(),
        author: "arch_dev".to_owned(),
        text: "What about context caching and token pricing on large Rust monorepos at 03:10?"
            .to_owned(),
        like_count: 210,
        reply_count: 11,
        published_at: "2026-12-22".to_owned(),
    }];
    let d2_comments = vec![HotComment {
        comment_id: "dc2".to_owned(),
        author: "team_lead".to_owned(),
        text: "You forgot to compare enterprise token pricing and rate limits for teams."
            .to_owned(),
        like_count: 175,
        reply_count: 8,
        published_at: "2026-12-22".to_owned(),
    }];
    let d1_transcript = vec![
        TranscriptSegment::new(0.0, 12.0, "Here is our exact 30-day agent billing invoice."),
        TranscriptSegment::new(
            188.0,
            16.0,
            "Token caching cut monthly spend by 62 percent across four repos.",
        ),
        TranscriptSegment::new(
            545.0,
            12.0,
            "Full benchmark scripts are linked in the description.",
        ),
    ];
    save_hot_comments(&conn, &d1.video_id, &d1_comments)?;
    save_hot_comments(&conn, &d2.video_id, &d2_comments)?;
    save_transcript(&conn, &d1.video_id, &d1_transcript)?;

    let d1_buckets: Vec<HeatmapBucket> = (0..13)
        .map(|i| HeatmapBucket {
            start_sec: f64::from(i) * 60.0,
            duration_sec: 60.0,
            intensity: if i == 3 { 0.97 } else { 0.22 },
        })
        .collect();
    let mut d1_ext = build_video_forensics_ext(
        &d1,
        &d1_comments,
        &d1_transcript,
        None,
        Vec::new(),
        1_766_400_000,
    );
    d1_ext.heatmap = Some(HeatmapCurve {
        source: HeatmapSource::MacroMarkersListEntity,
        peak_windows: detect_retention_peaks(&d1_buckets),
        buckets: d1_buckets,
    });
    upsert_video_forensics_ext(&conn, &d1_ext)?;

    // Seed exact SQLite pack cache for `scan tech_ai --days 7 --mode fresh`
    let tech_pack = find_builtin_pack("tech_ai")
        .ok_or_else(|| std::io::Error::other("missing tech_ai pack"))?;
    let mut fresh_filters = RadarMode::FreshBreakout.default_filter_spec();
    fresh_filters.max_age_days = 7;
    let fresh_params =
        ScanParams::for_pack_with_mode(&tech_pack, RadarMode::FreshBreakout, &fresh_filters, "en");
    let fresh_cache_key =
        fresh_params.pack_scan_cache_key(&tech_pack, RadarMode::FreshBreakout, "en");
    commit_scan_results(
        &conn,
        &fresh_cache_key,
        &[Arc::new(wl_6h_long.clone()), Arc::new(d1.clone())],
        &[],
    )?;

    // A1. 1-day window + group "AI & Dev" + longform only + sort vph (--offline --json)
    let wl_1d = run_cli_bin(
        &paths,
        &[
            "watchlist",
            "hot",
            "--days",
            "1",
            "--group",
            "AI & Dev",
            "--duration",
            "long",
            "--sort",
            "vph",
            "--offline",
            "--json",
        ],
    )?;
    assert!(
        wl_1d.status.success(),
        "watchlist hot 1d failed: {}",
        String::from_utf8_lossy(&wl_1d.stderr)
    );
    let parsed_wl_1d: WatchlistHotReport = serde_json::from_slice(&wl_1d.stdout)?;
    assert_eq!(parsed_wl_1d.data_source, "cache_offline");
    assert_eq!(parsed_wl_1d.days, 1);
    assert_eq!(parsed_wl_1d.tracked_channel_count, 1);
    assert_eq!(parsed_wl_1d.video_count, 1);
    assert_eq!(parsed_wl_1d.videos[0].video_id, "wlCLI000001");

    // A2. 5-day window + short clips (>=60s excl. #shorts) + sort mult
    let wl_5d_short = run_cli_bin(
        &paths,
        &[
            "watchlist",
            "hot",
            "--days",
            "5",
            "--group",
            "AI & Dev",
            "--duration",
            "short",
            "--sort",
            "mult",
            "--json",
        ],
    )?;
    assert!(wl_5d_short.status.success());
    let parsed_wl_5d: WatchlistHotReport = serde_json::from_slice(&wl_5d_short.stdout)?;
    assert_eq!(parsed_wl_5d.data_source, "cache");
    assert_eq!(
        parsed_wl_5d.duration_mode,
        WatchlistDurationMode::IncludeShortClips
    );
    assert_eq!(parsed_wl_5d.sort_by, SortBy::OutlierMultiplier);
    assert_eq!(parsed_wl_5d.video_count, 2);
    assert_eq!(parsed_wl_5d.videos[0].video_id, "wlCLI000002");

    // A3. 30-day window + all groups + all durations + sort views (--md --lang zh)
    let wl_30d_md = run_cli_bin(
        &paths,
        &[
            "watchlist",
            "hot",
            "--days",
            "30",
            "--duration",
            "all",
            "--sort",
            "views",
            "--offline",
            "--md",
            "--lang",
            "zh",
        ],
    )?;
    assert!(wl_30d_md.status.success());
    let wl_md_str = String::from_utf8(wl_30d_md.stdout)?;
    assert!(wl_md_str.contains("wlCLI000004"));
    assert!(wl_md_str.contains("wlCLI000003"));
    assert!(!contains_forbidden_emoji(&wl_md_str));

    // A4. Ungrouped group filter
    let wl_ungrp = run_cli_bin(
        &paths,
        &[
            "watchlist",
            "hot",
            "--days",
            "7",
            "--group",
            "ungrouped",
            "--offline",
            "--json",
        ],
    )?;
    assert!(wl_ungrp.status.success());
    let parsed_ungrp: WatchlistHotReport = serde_json::from_slice(&wl_ungrp.stdout)?;
    assert_eq!(parsed_ungrp.video_count, 1);
    assert_eq!(parsed_ungrp.videos[0].video_id, "wlCLI000005");

    // B1. Exact SQLite cache hit on `scan tech_ai --days 7 --mode fresh`
    let scan_hit = run_cli_bin(
        &paths,
        &[
            "scan", "tech_ai", "--days", "7", "--mode", "fresh", "--json",
        ],
    )?;
    assert!(
        scan_hit.status.success(),
        "scan tech_ai cache hit failed: {}",
        String::from_utf8_lossy(&scan_hit.stderr)
    );
    let parsed_scan: ScanDiscoveryReport = serde_json::from_slice(&scan_hit.stdout)?;
    assert_eq!(parsed_scan.target_kind, "pack");
    assert_eq!(parsed_scan.pack_id, "tech_ai");
    assert_eq!(parsed_scan.mode, RadarMode::FreshBreakout);
    assert_eq!(parsed_scan.days, 7);
    assert!(parsed_scan.from_cache);
    assert_eq!(parsed_scan.quota_units_spent, 0);
    assert_eq!(parsed_scan.video_count, 2);
    assert_eq!(parsed_scan.videos[0].video_id, "wlCLI000001");

    // B2. Ad-hoc query offline fallback (`ios paywall`) in Markdown
    let scan_query_md = run_cli_bin(
        &paths,
        &[
            "scan",
            "ios paywall",
            "--days",
            "30",
            "--mode",
            "outlier",
            "--offline",
            "--md",
        ],
    )?;
    assert!(
        scan_query_md.status.success(),
        "scan query offline failed: {}",
        String::from_utf8_lossy(&scan_query_md.stderr)
    );
    let scan_md_str = String::from_utf8(scan_query_md.stdout)?;
    assert!(scan_md_str.contains("wlCLI000004"));
    assert!(scan_md_str.contains("Vel Mult"));
    assert!(!contains_forbidden_emoji(&scan_md_str));

    // B3. Live 4-stage funnel via SQLite `api_cache`
    {
        use chrono::Utc;
        use outspike_core::niche_presets::fresh_breakout_queries_for_pack;
        use outspike_core::youtube_api::build_api_cache_key;
        use outspike_storage::db::put_api_cache_at;

        let now_str = outspike_core::youtube_api::build_published_after_rfc3339(Utc::now(), 14);
        let fresh_qs = fresh_breakout_queries_for_pack("tech_ai")
            .ok_or_else(|| std::io::Error::other("missing fresh tech_ai queries"))?;
        let put_ts = Utc::now().timestamp();

        for (q_ix, q) in fresh_qs.iter().enumerate() {
            for dur_bucket in ["medium", "long"] {
                let s_key = build_api_cache_key(
                    "search",
                    &[
                        ("part", "id"),
                        ("q", q),
                        ("type", "video"),
                        ("videoDuration", dur_bucket),
                        ("relevanceLanguage", "en"),
                        ("publishedAfter", &now_str),
                        ("maxResults", "50"),
                        ("order", "viewCount"),
                    ],
                );
                let payload = if q_ix == 0 && dur_bucket == "medium" {
                    r#"{"items":[{"id":{"videoId":"cliS5Med001"}}]}"#
                } else if q_ix == 0 && dur_bucket == "long" {
                    r#"{"items":[{"id":{"videoId":"cliS5Lng002"}}]}"#
                } else {
                    r#"{"items":[]}"#
                };
                put_api_cache_at(&conn, &s_key, "search", payload, put_ts)?;
            }
        }

        let six_hours_ago = (Utc::now() - chrono::Duration::hours(6))
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        let twenty_days_ago = (Utc::now() - chrono::Duration::days(20))
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();

        let v_stage2_key = build_api_cache_key(
            "videos",
            &[
                ("part", "snippet,contentDetails,statistics"),
                ("id", "cliS5Med001,cliS5Lng002"),
            ],
        );
        let stage2_json = serde_json::json!({
            "items": [
                {
                    "id": "cliS5Med001",
                    "snippet": {
                        "publishedAt": six_hours_ago,
                        "channelId": "UC_CLI_S5_AI",
                        "title": "AI Coding Agents Benchmark",
                        "description": "Testing AI coding workflows.",
                        "channelTitle": "CLI AI Lab",
                        "defaultAudioLanguage": "en"
                    },
                    "contentDetails": {"duration": "PT14M00S"},
                    "statistics": {"viewCount": "36000", "likeCount": "2100", "commentCount": "140"}
                },
                {
                    "id": "cliS5Lng002",
                    "snippet": {
                        "publishedAt": six_hours_ago,
                        "channelId": "UC_CLI_S5_AI",
                        "title": "Deep Open Source AI Systems Breakdown",
                        "description": "35-minute deep dive into open source AI.",
                        "channelTitle": "CLI AI Lab",
                        "defaultAudioLanguage": "en"
                    },
                    "contentDetails": {"duration": "PT35M20S"},
                    "statistics": {"viewCount": "24000", "likeCount": "1600", "commentCount": "110"}
                }
            ]
        })
        .to_string();
        put_api_cache_at(&conn, &v_stage2_key, "videos", &stage2_json, put_ts)?;

        let ch_key = build_api_cache_key(
            "channels",
            &[
                ("part", "snippet,statistics,contentDetails"),
                ("id", "UC_CLI_S5_AI"),
            ],
        );
        put_api_cache_at(
            &conn,
            &ch_key,
            "channels",
            r#"{"items":[{"id":"UC_CLI_S5_AI","snippet":{"title":"CLI AI Lab","customUrl":"@cliailab"},"statistics":{"subscriberCount":"280000","hiddenSubscriberCount":false,"videoCount":"80"},"contentDetails":{"relatedPlaylists":{"uploads":"UU_CLI_S5_AI"}}}]}"#,
            put_ts,
        )?;

        let pl_key = build_api_cache_key(
            "playlistItems",
            &[
                ("part", "contentDetails"),
                ("playlistId", "UU_CLI_S5_AI"),
                ("maxResults", "15"),
            ],
        );
        put_api_cache_at(
            &conn,
            &pl_key,
            "playlistItems",
            r#"{"items":[{"contentDetails":{"videoId":"cliS5Med001"}},{"contentDetails":{"videoId":"cliS5Lng002"}},{"contentDetails":{"videoId":"cliS5Base01"}},{"contentDetails":{"videoId":"cliS5Base02"}}]}"#,
            put_ts,
        )?;

        let base_v_key = build_api_cache_key(
            "videos",
            &[
                ("part", "snippet,contentDetails,statistics"),
                ("id", "cliS5Base01,cliS5Base02"),
            ],
        );
        let base_json = serde_json::json!({
            "items": [
                {
                    "id": "cliS5Base01",
                    "snippet": {"publishedAt": twenty_days_ago, "channelId": "UC_CLI_S5_AI", "title": "Prior AI Upload 1", "description": "AI", "channelTitle": "CLI AI Lab", "defaultAudioLanguage": "en"},
                    "contentDetails": {"duration": "PT12M00S"},
                    "statistics": {"viewCount": "96000", "likeCount": "4000", "commentCount": "120"}
                },
                {
                    "id": "cliS5Base02",
                    "snippet": {"publishedAt": twenty_days_ago, "channelId": "UC_CLI_S5_AI", "title": "Prior AI Upload 2", "description": "AI", "channelTitle": "CLI AI Lab", "defaultAudioLanguage": "en"},
                    "contentDetails": {"duration": "PT13M00S"},
                    "statistics": {"viewCount": "96000", "likeCount": "3900", "commentCount": "110"}
                }
            ]
        })
        .to_string();
        put_api_cache_at(&conn, &base_v_key, "videos", &base_json, put_ts)?;

        let bin = env!("CARGO_BIN_EXE_outspike-cli");
        let fresh_long_json = Command::new(bin)
            .env("OUTSPIKE_CONFIG_DIR", &paths.config_dir)
            .env("OUTSPIKE_DISABLE_KEYCHAIN", "1")
            .env(
                "OUTSPIKE_YOUTUBE_API_KEY",
                "test-fake-key-for-cached-funnel",
            )
            .args([
                "--proxy",
                "none",
                "scan",
                "tech_ai",
                "--days",
                "14",
                "--mode",
                "fresh",
                "--include-long",
                "--json",
            ])
            .output()?;
        assert!(
            fresh_long_json.status.success(),
            "scan --mode fresh --days 14 --include-long failed: {}",
            String::from_utf8_lossy(&fresh_long_json.stderr)
        );
        let parsed_s5: ScanDiscoveryReport = serde_json::from_slice(&fresh_long_json.stdout)?;
        assert_eq!(parsed_s5.mode, RadarMode::FreshBreakout);
        assert_eq!(parsed_s5.days, 14);
        assert_eq!(
            parsed_s5.search_order,
            outspike_core::models::SearchOrder::ViewCount
        );
        assert!(parsed_s5.include_long);
        assert_eq!(parsed_s5.video_count, 2);
        assert_eq!(parsed_s5.videos[0].video_id, "cliS5Med001");
        assert_eq!(parsed_s5.videos[1].video_id, "cliS5Lng002");
        assert_eq!(parsed_s5.videos[1].duration_sec, 2_120);
        assert!(parsed_s5.videos[0].outlier_multiplier < 1.0);
        assert!(parsed_s5.videos[0].velocity_multiplier > 15.0);

        let fresh_long_md = run_cli_bin(
            &paths,
            &[
                "scan",
                "tech_ai",
                "--days",
                "14",
                "--mode",
                "fresh",
                "--include-long",
                "--md",
            ],
        )?;
        assert!(fresh_long_md.status.success());
        let s5_md = String::from_utf8(fresh_long_md.stdout)?;
        assert!(s5_md.contains("viewCount"));
        assert!(s5_md.contains("incl. >20m"));
        assert!(s5_md.contains("Vel Mult"));
        assert!(s5_md.contains("cliS5Lng002"));
        assert!(!contains_forbidden_emoji(&s5_md));
    }

    // C. `dossier` tests
    let dos_single = run_cli_bin(
        &paths,
        &[
            "dossier",
            "https://youtu.be/vidDOS00001",
            "--offline",
            "--json",
        ],
    )?;
    assert!(
        dos_single.status.success(),
        "single dossier failed: {}",
        String::from_utf8_lossy(&dos_single.stderr)
    );
    let parsed_dos_1: SourceDossier = serde_json::from_slice(&dos_single.stdout)?;
    assert_eq!(parsed_dos_1.schema_version, SOURCE_DOSSIER_SCHEMA_VERSION);
    assert_eq!(parsed_dos_1.scope, DossierScope::Single);
    assert_eq!(parsed_dos_1.video_count, 1);
    assert!(parsed_dos_1.cross_source_synthesis.is_none());
    assert_eq!(parsed_dos_1.sources[0].metrics.views_per_hour, 13_333);
    assert_eq!(parsed_dos_1.sources[0].description_references.len(), 2);
    assert_eq!(parsed_dos_1.sources[0].chapters.len(), 3);
    assert_eq!(parsed_dos_1.sources[0].transcript_sections.len(), 3);
    assert_eq!(parsed_dos_1.sources[0].retention_peaks.len(), 1);
    assert!(
        parsed_dos_1.sources[0].retention_peaks[0]
            .verbatim_quote
            .as_deref()
            .is_some_and(|q| q.contains("Token caching cut monthly spend"))
    );

    let dos_multi_json = run_cli_bin(
        &paths,
        &[
            "dossier",
            "vidDOS00001",
            "vidDOS00002",
            "--offline",
            "--json",
        ],
    )?;
    assert!(dos_multi_json.status.success());
    let parsed_dos_m: SourceDossier = serde_json::from_slice(&dos_multi_json.stdout)?;
    assert_eq!(parsed_dos_m.scope, DossierScope::MultiSource);
    assert_eq!(parsed_dos_m.video_count, 2);
    let syn = parsed_dos_m
        .cross_source_synthesis
        .as_ref()
        .ok_or_else(|| std::io::Error::other("missing cross_source_synthesis"))?;
    assert_eq!(syn.shared_references.len(), 1);
    assert_eq!(syn.shared_references[0].domain, "cursor.com");
    assert_eq!(syn.shared_pain_points.len(), 2);
    assert!(
        syn.shared_pain_point_keywords
            .iter()
            .any(|k| k == "token" || k == "pricing")
    );

    let dos_multi_md = run_cli_bin(
        &paths,
        &[
            "dossier",
            "vidDOS00001",
            "vidDOS00002",
            "--offline",
            "--md",
            "--lang",
            "zh",
        ],
    )?;
    assert!(dos_multi_md.status.success());
    let dos_md_str = String::from_utf8(dos_multi_md.stdout)?;
    assert!(dos_md_str.contains("outspike.source_dossier.v1"));
    assert!(dos_md_str.contains("https://github.com/outspike/cost-audit"));
    assert!(dos_md_str.contains("Token caching cut monthly spend"));
    assert!(!contains_forbidden_emoji(&dos_md_str));

    // D. Exit codes & clean stdout on error paths
    for bad_args in [
        &["watchlist", "hot", "--days", "14"][..],
        &["watchlist", "hot", "--rss-fast", "--offline"][..],
        &["watchlist", "hot", "--rss-fast", "--refresh"][..],
        &["watchlist", "hot", "--duration", "invalid"][..],
        &["watchlist", "hot", "--sort", "bogus"][..],
        &["scan", "tech_ai", "--mode", "bogus"][..],
        &["scan", "tech_ai", "--days", "99"][..],
        &["dossier"][..],
        &[
            "dossier",
            "v1111111111",
            "v2222222222",
            "v3333333333",
            "v4444444444",
            "v5555555555",
            "v6666666666",
        ][..],
    ] {
        let out = run_cli_bin(&paths, bad_args)?;
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected usage exit code 2 for {bad_args:?}"
        );
        assert_eq!(
            out.stdout.len(),
            0,
            "stdout must stay empty on usage error for {bad_args:?}"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("error:"),
            "expected diagnostic error on stderr for {bad_args:?}"
        );
    }

    for runtime_err_args in [
        &["watchlist", "hot", "--group", "NoSuchGroup", "--offline"][..],
        &[
            "scan",
            "never_cached_xyz_999",
            "--days",
            "7",
            "--mode",
            "fresh",
            "--offline",
        ][..],
        &["dossier", "vidMISS0001", "--offline"][..],
    ] {
        let out = run_cli_bin(&paths, runtime_err_args)?;
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected runtime exit code 1 for {runtime_err_args:?}"
        );
        assert_eq!(
            out.stdout.len(),
            0,
            "stdout must stay empty on runtime error for {runtime_err_args:?}"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("error:"),
            "expected diagnostic error on stderr for {runtime_err_args:?}"
        );
    }

    // E. Hidden videos must be excluded from `watchlist hot`, `scan`, and `atoms search`
    hide_video(&conn, "wlCLI000001")?;
    hide_video(&conn, "vidCLI00001")?;

    let wl_hidden = run_cli_bin(
        &paths,
        &[
            "watchlist",
            "hot",
            "--days",
            "5",
            "--group",
            "AI & Dev",
            "--duration",
            "short",
            "--offline",
            "--json",
        ],
    )?;
    assert!(wl_hidden.status.success());
    let parsed_wl_hidden: WatchlistHotReport = serde_json::from_slice(&wl_hidden.stdout)?;
    assert!(
        parsed_wl_hidden
            .videos
            .iter()
            .all(|v| v.video_id != "wlCLI000001")
    );

    let scan_hidden = run_cli_bin(
        &paths,
        &[
            "scan", "tech_ai", "--days", "7", "--mode", "fresh", "--json",
        ],
    )?;
    assert!(scan_hidden.status.success());
    let parsed_scan_hidden: ScanDiscoveryReport = serde_json::from_slice(&scan_hidden.stdout)?;
    assert_eq!(parsed_scan_hidden.video_count, 1);
    assert_eq!(parsed_scan_hidden.videos[0].video_id, "vidDOS00001");

    let atoms_hidden = run_cli_bin(&paths, &["atoms", "search", "--tag", "saas", "--json"])?;
    assert!(atoms_hidden.status.success());
    let parsed_atoms_hidden: AtomSearchReport = serde_json::from_slice(&atoms_hidden.stdout)?;
    assert_eq!(parsed_atoms_hidden.atoms.len(), 0);
    assert_eq!(parsed_atoms_hidden.study_notes.len(), 0);

    // Unhiding restores visibility immediately
    unhide_video(&conn, "vidCLI00001")?;
    let atoms_restored = run_cli_bin(&paths, &["atoms", "search", "--tag", "saas", "--json"])?;
    let parsed_atoms_restored: AtomSearchReport = serde_json::from_slice(&atoms_restored.stdout)?;
    assert_eq!(parsed_atoms_restored.total_matches, 2);

    Ok(())
}
