//! End-to-end headless CLI integration tests covering all 8 subcommands
//! (`watchlist hot`, `scan`, `dossier`, `inspect`, `channel`, `compare`, `blueprint`, `atoms search`),
//! JSON & Markdown stdout purity, stderr error routing, `ExitCode` contracts,
//! and `OUTSPIKE_CONFIG_DIR` isolation.

use outspike_core::{
    briefing::{
        AtomSearchReport, ChannelLabReport, STORY_BLUEPRINT_SCHEMA_VERSION, ScanDiscoveryReport,
        StoryBlueprint, TopicComparisonBrief, VideoInspectReport, WatchlistHotReport,
    },
    creator_lab::{ChannelDnaInput, analyze_channel_dna},
    dossier::{DossierScope, SOURCE_DOSSIER_SCHEMA_VERSION, SourceDossier},
    i18n::Locale,
    models::{
        ContentStyle, HotComment, RadarMode, ScanParams, SortBy, SourceMode, StudyWorkflowStatus,
        SwipeAtom, SwipeAtomKind, TranscriptSegment, VideoOutlier, VideoStudyNote, WatchedChannel,
        WatchlistDurationMode,
    },
    niche_presets::{contains_forbidden_emoji, find_builtin_pack},
    retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, SponsorSegment, VideoForensicsExt,
        build_video_forensics_ext, detect_retention_peaks,
    },
    scoring::format_duration,
};
use outspike_storage::{
    db::{
        commit_scan_results, open_db, save_cached_outlier, save_hot_comments, save_transcript,
        upsert_channel_dna_profile, upsert_swipe_atom, upsert_video_forensics_ext,
        upsert_video_study_note, upsert_watched_channel,
    },
    paths::AppPaths,
    settings::{AppSettings, save_settings_to},
};
use std::{process::Command, sync::Arc};
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn make_video(id: &str, title: &str, views: u64, subs: u64, mult: f64, dur: u32) -> VideoOutlier {
    VideoOutlier {
        video_id: id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={id}"),
        title: title.to_owned(),
        description: "00:00 Hook & Result\n01:20 Core Problem\n05:10 Live Walkthrough\n09:40 Mistake to Avoid\n12:00 Takeaway".to_owned(),
        channel_id: format!("UC_{id}_0000000000000"),
        channel_title: format!("Creator {id}"),
        channel_handle: format!("@creator_{id}"),
        channel_url: format!("https://www.youtube.com/@creator_{id}"),
        published_at: "2026-12-01".to_owned(),
        age_days: 20.0,
        age_hours: 480.0,
        duration_sec: dur,
        duration_fmt: format_duration(dur),
        views,
        likes: views / 18,
        comments: 310,
        views_per_day: views / 20,
        views_per_hour: views / 480,
        thumbnail_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: "indie_saas".to_owned(),
        lane_label: "Indie SaaS".to_owned(),
        matched_query: "boring app makes month".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs,
        channel_video_count: 24,
        median_views: (views as f64 / mult.max(1.0)).round() as u64,
        recent_longform_count: 15,
        outlier_multiplier: mult,
        velocity_multiplier: mult,
        views_to_subs: views as f64 / subs.max(1) as f64,
        is_consistent_winner: false,
        effective_outlier_score: mult,
        teardown_priority_score: mult * 1.15,
        recent_uploads: Vec::new(),
        is_bookmarked: false,
    }
}

fn seed_isolated_cli_workspace() -> TestResult<(TempDir, AppPaths)> {
    let temp = TempDir::new()?;
    let paths = AppPaths::from_isolated_root(temp.path());
    paths.ensure_dirs()?;
    save_settings_to(
        &paths.settings_file_path(),
        &AppSettings {
            locale: Locale::En,
            proxy_url: "none".to_owned(),
            ..AppSettings::default()
        },
    )?;

    let conn = open_db(&paths.sqlite_db_path())?;

    let v1 = make_video(
        "vidCLI00001",
        "How This Boring SaaS App Makes $48K/Month (Zero Ads)",
        480_000,
        7_200,
        52.4,
        820,
    );
    let v2 = make_video(
        "vidCLI00002",
        "Stop Overbuilding SaaS: 3 Boring Tools Making $22K/Month",
        215_000,
        4_500,
        29.8,
        680,
    );
    save_cached_outlier(&conn, &v1)?;
    save_cached_outlier(&conn, &v2)?;

    let comments_1 = vec![
        HotComment {
            comment_id: "c_cli_1".to_owned(),
            author: "maker_alex".to_owned(),
            text:
                "Can you make a follow up video breaking down the exact onboarding flow at 05:15?"
                    .to_owned(),
            like_count: 290,
            reply_count: 11,
            published_at: "2026-12-03".to_owned(),
        },
        HotComment {
            comment_id: "c_cli_2".to_owned(),
            author: "ops_sam".to_owned(),
            text: "You forgot to mention hosting margins and churn rate, what about support load?"
                .to_owned(),
            like_count: 140,
            reply_count: 8,
            published_at: "2026-12-04".to_owned(),
        },
    ];
    let transcript_1 = vec![
        TranscriptSegment::new(
            0.0,
            14.0,
            "This boring $9 invoice app made $48,000 last month with zero paid ads.",
        ),
        TranscriptSegment::new(
            15.0,
            18.0,
            "I tracked 12 micro-SaaS founders and found one distribution wedge nobody talks about.",
        ),
        TranscriptSegment::new(
            312.0,
            15.0,
            "Look at this pricing screenshot: annual upgrades jumped 38% after cutting 3 tiers.",
        ),
        TranscriptSegment::new(
            585.0,
            14.0,
            "The biggest mistake solo builders make is shipping 15 features before validating search intent.",
        ),
    ];
    save_hot_comments(&conn, &v1.video_id, &comments_1)?;
    save_transcript(&conn, &v1.video_id, &transcript_1)?;

    let step = f64::from(v1.duration_sec) / 20.0;
    let buckets: Vec<HeatmapBucket> = (0..20)
        .map(|i| HeatmapBucket {
            start_sec: f64::from(i) * step,
            duration_sec: step,
            intensity: if i == 8 {
                0.98
            } else if i == 14 {
                0.81
            } else {
                0.25
            },
        })
        .collect();
    let heatmap = HeatmapCurve {
        source: HeatmapSource::MacroMarkersListEntity,
        peak_windows: detect_retention_peaks(&buckets),
        buckets,
    };
    let mut ext_1: VideoForensicsExt = build_video_forensics_ext(
        &v1,
        &comments_1,
        &transcript_1,
        None,
        vec![SponsorSegment {
            uuid: "sb_cli_1".to_owned(),
            category: "sponsor".to_owned(),
            start_sec: 190.0,
            end_sec: 245.0,
            votes: 5,
            video_duration_sec: Some(f64::from(v1.duration_sec)),
        }],
        1_766_000_000,
    );
    ext_1.heatmap = Some(heatmap);
    upsert_video_forensics_ext(&conn, &ext_1)?;

    // Seed Channel DNA profile (12 matured long-form uploads so Top 20% vs Bottom 20% populates)
    let mut raw_uploads = Vec::new();
    for idx in 0..12_u32 {
        let vid_id = format!("vidDNA{idx:05}");
        let views = if idx < 3 {
            180_000 + u64::from(idx) * 20_000
        } else {
            12_000 + u64::from(idx) * 2_000
        };
        let mut up = make_video(
            &vid_id,
            &format!("Teardown #{idx}: Why Boring SaaS #{idx} Wins"),
            views,
            9_500,
            if idx < 3 { 12.0 } else { 1.1 },
            600 + idx * 30,
        );
        "UC_BENCHMARK_00000000001".clone_into(&mut up.channel_id);
        "Benchmark Builder".clone_into(&mut up.channel_title);
        "@benchmarkbuilder".clone_into(&mut up.channel_handle);
        "https://www.youtube.com/@benchmarkbuilder".clone_into(&mut up.channel_url);
        up.published_at = format!("2026-10-{:02}", (idx + 1).min(28));
        up.age_days = 45.0 + f64::from(idx) * 5.0;
        raw_uploads.push(up);
    }
    let dna = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_BENCHMARK_00000000001".to_owned(),
            channel_handle: "@benchmarkbuilder".to_owned(),
            channel_title: "Benchmark Builder".to_owned(),
            channel_url: "https://www.youtube.com/@benchmarkbuilder".to_owned(),
            channel_published_at: Some("2026-02-01".to_owned()),
            subs: 9_500,
            video_count: 14,
            is_self_channel: false,
            raw_uploads,
        },
        chrono::Utc::now(),
    );
    upsert_channel_dna_profile(&conn, &dna)?;

    // Seed Study Note + Swipe Atom
    upsert_video_study_note(
        &conn,
        &VideoStudyNote {
            video_id: v1.video_id.clone(),
            workflow_status: StudyWorkflowStatus::Adaptable,
            takeaway_note: "Replicate the 05:12 Stripe pricing tier cut reveal".to_owned(),
            tags: vec!["pricing".to_owned(), "saas".to_owned()],
            updated_at_unix: 1_766_000_500,
        },
    )?;
    upsert_swipe_atom(
        &conn,
        &SwipeAtom {
            id: "atom_cli_hook_1".to_owned(),
            platform: "youtube".to_owned(),
            atom_kind: SwipeAtomKind::Hook,
            source_video_id: Some(v1.video_id),
            source_channel: Some("@creator_vidCLI00001".to_owned()),
            niche_pack_id: Some("indie_saas".to_owned()),
            start_sec: Some(0.0),
            end_sec: Some(15.0),
            title_or_template: "Boring $9 App Zero-Ads Contrast Hook".to_owned(),
            content_body: "This boring $9 invoice app made $48,000 last month with zero paid ads."
                .to_owned(),
            takeaway_note: "Lead with concrete revenue contrast".to_owned(),
            tags: vec!["saas".to_owned(), "hook".to_owned()],
            outlier_multiplier: Some(52.4),
            created_at_unix: 1_766_000_600,
        },
    )?;

    Ok((temp, paths))
}

fn run_cli_bin(paths: &AppPaths, args: &[&str]) -> TestResult<std::process::Output> {
    let bin = env!("CARGO_BIN_EXE_outspike-cli");
    let output = Command::new(bin)
        .args(args)
        .env("OUTSPIKE_CONFIG_DIR", &paths.config_dir)
        .env("OUTSPIKE_DISABLE_KEYCHAIN", "1")
        .output()?;
    Ok(output)
}

#[test]
fn cli_binary_runs_all_five_subcommands_cleanly_in_offline_mode() -> TestResult {
    let (_temp, paths) = seed_isolated_cli_workspace()?;

    // 1. inspect --json & --md (via full YouTube watch URL)
    let out_inspect = run_cli_bin(
        &paths,
        &[
            "inspect",
            "https://www.youtube.com/watch?v=vidCLI00001",
            "--offline",
            "--json",
        ],
    )?;
    assert!(
        out_inspect.status.success(),
        "inspect failed: {}",
        String::from_utf8_lossy(&out_inspect.stderr)
    );
    let inspect_stdout = String::from_utf8(out_inspect.stdout)?;
    let parsed_inspect: VideoInspectReport = serde_json::from_str(&inspect_stdout)?;
    assert_eq!(parsed_inspect.platform, "youtube");
    assert_eq!(parsed_inspect.video.video_id, "vidCLI00001");
    assert_eq!(parsed_inspect.chapters.len(), 5);
    assert_eq!(parsed_inspect.golden_hook_transcript.len(), 2);
    assert!(parsed_inspect.heatmap.is_some());
    assert!(parsed_inspect.pacing.is_some());
    assert!(parsed_inspect.sponsor_summary.is_some());

    let out_inspect_md = run_cli_bin(&paths, &["inspect", "vidCLI00001", "--offline", "--md"])?;
    assert!(out_inspect_md.status.success());
    let inspect_md = String::from_utf8(out_inspect_md.stdout)?;
    assert!(inspect_md.contains("Most Replayed"));
    assert!(!contains_forbidden_emoji(&inspect_md));

    // 2. channel --json & --md (via @handle URL)
    let out_channel = run_cli_bin(
        &paths,
        &[
            "channel",
            "https://www.youtube.com/@benchmarkbuilder",
            "--offline",
            "--json",
        ],
    )?;
    assert!(
        out_channel.status.success(),
        "channel failed: {}",
        String::from_utf8_lossy(&out_channel.stderr)
    );
    let parsed_channel: ChannelLabReport = serde_json::from_slice(&out_channel.stdout)?;
    assert_eq!(parsed_channel.platform, "youtube");
    assert!(parsed_channel.from_cache);
    assert_eq!(
        parsed_channel.profile.channel_id,
        "UC_BENCHMARK_00000000001"
    );
    assert!(parsed_channel.profile.contrast.top_20.is_some());

    let out_channel_md = run_cli_bin(
        &paths,
        &[
            "channel",
            "@benchmarkbuilder",
            "--offline",
            "--md",
            "--lang",
            "zh",
        ],
    )?;
    assert!(out_channel_md.status.success());
    let channel_md = String::from_utf8(out_channel_md.stdout)?;
    assert!(channel_md.contains("Top 20%"));
    assert!(!contains_forbidden_emoji(&channel_md));

    // 3. compare --json, --md & --prompt
    let out_compare = run_cli_bin(
        &paths,
        &[
            "compare",
            "vidCLI00001",
            "vidCLI00002",
            "--offline",
            "--json",
        ],
    )?;
    assert!(
        out_compare.status.success(),
        "compare failed: {}",
        String::from_utf8_lossy(&out_compare.stderr)
    );
    let parsed_compare: TopicComparisonBrief = serde_json::from_slice(&out_compare.stdout)?;
    assert_eq!(parsed_compare.platform, "youtube");
    assert_eq!(parsed_compare.video_count, 2);
    assert_eq!(parsed_compare.summary.videos_with_transcript, 1);

    let out_compare_prompt = run_cli_bin(
        &paths,
        &[
            "compare",
            "vidCLI00001",
            "vidCLI00002",
            "--offline",
            "--prompt",
            "--niche",
            "Solo Dev SaaS",
        ],
    )?;
    assert!(out_compare_prompt.status.success());
    let prompt_md = String::from_utf8(out_compare_prompt.stdout)?;
    assert!(prompt_md.contains("Solo Dev SaaS"));
    assert!(!contains_forbidden_emoji(&prompt_md));

    // 4. blueprint --json & --md
    let out_bp = run_cli_bin(
        &paths,
        &[
            "blueprint",
            "https://youtu.be/vidCLI00001",
            "--offline",
            "--json",
        ],
    )?;
    assert!(
        out_bp.status.success(),
        "blueprint failed: {}",
        String::from_utf8_lossy(&out_bp.stderr)
    );
    let parsed_bp: StoryBlueprint = serde_json::from_slice(&out_bp.stdout)?;
    assert_eq!(parsed_bp.platform, "youtube");
    assert_eq!(parsed_bp.schema_version, STORY_BLUEPRINT_SCHEMA_VERSION);
    assert_eq!(parsed_bp.acts.len(), 5);
    assert!(
        parsed_bp
            .acts
            .iter()
            .any(|a| a.retention_peak_intensity_pct.is_some())
    );

    let out_bp_md = run_cli_bin(&paths, &["blueprint", "vidCLI00001", "--offline", "--md"])?;
    assert!(out_bp_md.status.success());
    let bp_md = String::from_utf8(out_bp_md.stdout)?;
    assert!(bp_md.contains("StoryBlueprint"));
    assert!(!contains_forbidden_emoji(&bp_md));

    // 5. atoms search (--kind, --tag, --status, --query)
    let out_atoms = run_cli_bin(&paths, &["atoms", "search", "--tag", "saas", "--json"])?;
    assert!(out_atoms.status.success());
    let parsed_atoms: AtomSearchReport = serde_json::from_slice(&out_atoms.stdout)?;
    assert_eq!(parsed_atoms.platform, "youtube");
    assert_eq!(parsed_atoms.atoms.len(), 1);
    assert_eq!(parsed_atoms.study_notes.len(), 1);
    assert_eq!(parsed_atoms.total_matches, 2);

    let out_atoms_status = run_cli_bin(
        &paths,
        &[
            "atoms",
            "search",
            "--status",
            "adaptable",
            "--query",
            "Stripe",
            "--md",
        ],
    )?;
    assert!(out_atoms_status.status.success());
    let atoms_md = String::from_utf8(out_atoms_status.stdout)?;
    assert!(atoms_md.contains("vidCLI00001"));
    assert!(!contains_forbidden_emoji(&atoms_md));
    Ok(())
}

#[test]
fn cli_routes_errors_strictly_to_stderr_with_empty_stdout_and_clean_exit_codes() -> TestResult {
    let (_temp, paths) = seed_isolated_cli_workspace()?;

    // 1. Offline cache miss -> exit 1, empty stdout, actionable stderr
    let miss = run_cli_bin(&paths, &["inspect", "vidMISS0001", "--offline"])?;
    assert_eq!(miss.status.code(), Some(1));
    assert!(miss.stdout.is_empty(), "stdout must stay clean on error");
    let miss_err = String::from_utf8(miss.stderr)?;
    assert!(miss_err.contains("vidMISS0001"));

    // 2. Invalid compare count (only 1 video) -> exit 2, empty stdout
    let bad_cmp = run_cli_bin(&paths, &["compare", "vidCLI00001"])?;
    assert_eq!(bad_cmp.status.code(), Some(2));
    assert!(
        bad_cmp.stdout.is_empty(),
        "stdout must stay clean on usage error"
    );
    assert!(String::from_utf8(bad_cmp.stderr)?.contains("compare"));

    // 3. Invalid --kind on atoms search -> exit 2
    let bad_kind = run_cli_bin(&paths, &["atoms", "search", "--kind", "invalid_kind"])?;
    assert_eq!(bad_kind.status.code(), Some(2));
    assert_eq!(bad_kind.stdout.len(), 0);

    // 4. --help and --version exit 0 with clean stdout
    let help = run_cli_bin(&paths, &["--help"])?;
    assert!(help.status.success());
    let help_str = String::from_utf8(help.stdout)?;
    assert!(help_str.contains("inspect") && help_str.contains("blueprint"));
    assert!(!contains_forbidden_emoji(&help_str));

    let ver = run_cli_bin(&paths, &["--version"])?;
    assert!(ver.status.success());
    assert!(String::from_utf8(ver.stdout)?.starts_with("outspike-cli "));
    Ok(())
}

#[test]
fn cli_watchlist_hot_scan_and_dossier_work_across_cache_and_offline_modes() -> TestResult {
    let (_temp, paths) = seed_isolated_cli_workspace()?;
    let conn = open_db(&paths.sqlite_db_path())?;

    // 1. Seed grouped Watchlist channels + multi-window / multi-duration videos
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

    // Add shared link & comments to vidCLI00001 + vidCLI00002 for multi-source dossier testing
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

    // ── A. `watchlist hot` tests ──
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

    // A2. 5-day window + short clips (>=60s excl. #shorts) + sort mult (cache-first without --offline -> 0 quota!)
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
    assert_eq!(parsed_wl_5d.videos[0].video_id, "wlCLI000002"); // 12.0x > 6.4x, #shorts excluded

    // A3. 30-day window + all groups + all durations (includes #shorts) + sort views (--md --lang zh)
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
    assert!(wl_md_str.contains("wlCLI000004")); // 650K views
    assert!(wl_md_str.contains("wlCLI000003")); // #shorts included under --duration all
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

    // ── B. `scan` tests ──
    // B1. Exact SQLite cache hit on `scan tech_ai --days 7 --mode fresh` (no API key needed!)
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
    assert_eq!(parsed_scan.videos[0].video_id, "wlCLI000001"); // higher VPH first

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

    // B3. Step 5.1 `scan --mode fresh --days 14 --include-long` executes full 4-stage funnel via
    // SQLite `api_cache` (`order=viewCount`, 1..=3 word fresh seeds, `medium` + `long` >20m videos,
    // and emits `velocity_multiplier` in both JSON and Markdown!)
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
        assert_eq!(parsed_s5.videos[1].duration_sec, 2_120); // 35m20s > 20m!
        // <7d video has 0.38x cumulative multiplier (<1.5x) yet survives and has ~30x velocity_multiplier!
        assert!(parsed_s5.videos[0].outlier_multiplier < 1.0);
        assert!(parsed_s5.videos[0].velocity_multiplier > 15.0);

        // Subsequent `--md` call hits the exact `:long` + `:o_viewCount` pack cache with 0 API key!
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

    // ── C. `dossier` tests (single + multi-source JSON & Markdown) ──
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

    // ── D. Exit codes & clean stdout on error paths ──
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
        assert!(
            out.stdout.is_empty(),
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
        assert!(
            out.stdout.is_empty(),
            "stdout must stay empty on runtime error for {runtime_err_args:?}"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("error:"),
            "expected diagnostic error on stderr for {runtime_err_args:?}"
        );
    }

    // Help text advertises all new commands cleanly with zero emoji
    let help = run_cli_bin(&paths, &["--help"])?;
    assert!(help.status.success());
    let help_str = String::from_utf8(help.stdout)?;
    assert!(help_str.contains("watchlist hot"));
    assert!(help_str.contains("scan <query-or-pack>"));
    assert!(help_str.contains("dossier <video-id-or-url...>"));
    assert!(!contains_forbidden_emoji(&help_str));
    Ok(())
}
