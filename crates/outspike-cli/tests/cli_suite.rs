//! End-to-end headless CLI integration tests covering all 5 subcommands
//! (`inspect`, `channel`, `compare`, `blueprint`, `atoms search`), JSON & Markdown stdout purity,
//! stderr error routing, `ExitCode` contracts, and `OUTSPIKE_CONFIG_DIR` isolation.

use outspike_core::{
    briefing::{
        AtomSearchReport, ChannelLabReport, STORY_BLUEPRINT_SCHEMA_VERSION, StoryBlueprint,
        TopicComparisonBrief, VideoInspectReport,
    },
    creator_lab::{ChannelDnaInput, analyze_channel_dna},
    i18n::Locale,
    models::{
        ContentStyle, HotComment, SourceMode, StudyWorkflowStatus, SwipeAtom, SwipeAtomKind,
        TranscriptSegment, VideoOutlier, VideoStudyNote,
    },
    niche_presets::contains_forbidden_emoji,
    retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, SponsorSegment, VideoForensicsExt,
        build_video_forensics_ext, detect_retention_peaks,
    },
    scoring::format_duration,
};
use outspike_storage::{
    db::{
        open_db, save_cached_outlier, save_hot_comments, save_transcript,
        upsert_channel_dna_profile, upsert_swipe_atom, upsert_video_forensics_ext,
        upsert_video_study_note,
    },
    paths::AppPaths,
    settings::{AppSettings, save_settings_to},
};
use std::process::Command;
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
