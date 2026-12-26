use super::{TestResult, run_cli_bin, seed_isolated_cli_workspace};
use outspike_cli::run_cli;
use outspike_core::{
    briefing::{
        AtomSearchReport, ChannelLabReport, STORY_BLUEPRINT_SCHEMA_VERSION, StoryBlueprint,
        TopicComparisonBrief, VideoInspectReport,
    },
    niche_presets::contains_forbidden_emoji,
};
use std::{
    io::{self, Write},
    process::ExitCode,
};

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
    assert_eq!(miss.stdout.len(), 0, "stdout must stay clean on error");
    let miss_err = String::from_utf8(miss.stderr)?;
    assert!(miss_err.contains("vidMISS0001"));

    // 2. Invalid compare count (only 1 video) -> exit 2, empty stdout
    let bad_cmp = run_cli_bin(&paths, &["compare", "vidCLI00001"])?;
    assert_eq!(bad_cmp.status.code(), Some(2));
    assert_eq!(
        bad_cmp.stdout.len(),
        0,
        "stdout must stay clean on usage error"
    );
    assert!(String::from_utf8(bad_cmp.stderr)?.contains("compare"));

    // 3. Invalid --kind on atoms search -> exit 2
    let bad_kind = run_cli_bin(&paths, &["atoms", "search", "--kind", "invalid_kind"])?;
    assert_eq!(bad_kind.status.code(), Some(2));
    assert_eq!(bad_kind.stdout.len(), 0);

    // 4. --help advertises all 5 supported locales and --version exits 0 with clean stdout
    let help = run_cli_bin(&paths, &["--help"])?;
    assert!(help.status.success());
    let help_str = String::from_utf8(help.stdout)?;
    assert!(help_str.contains("inspect") && help_str.contains("blueprint"));
    assert!(help_str.contains("zh-TW") && help_str.contains("ja") && help_str.contains("ko"));
    assert!(!contains_forbidden_emoji(&help_str));

    let ver = run_cli_bin(&paths, &["--version"])?;
    assert!(ver.status.success());
    assert!(String::from_utf8(ver.stdout)?.starts_with("outspike-cli "));
    Ok(())
}

struct BrokenPipeSink;

impl Write for BrokenPipeSink {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "downstream pipe closed",
        ))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "downstream pipe closed",
        ))
    }
}

#[test]
fn cli_handles_downstream_broken_pipe_gracefully_with_zero_stderr() -> TestResult {
    let (_temp, paths) = seed_isolated_cli_workspace()?;
    let config_arg = paths.config_dir.to_string_lossy().into_owned();

    let mut stdout = BrokenPipeSink;
    let mut stderr = Vec::new();
    let args = vec![
        "--config-dir".to_owned(),
        config_arg,
        "inspect".to_owned(),
        "vidCLI00001".to_owned(),
        "--offline".to_owned(),
        "--md".to_owned(),
    ];
    let code = run_cli(&args, &mut stdout, &mut stderr);
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr.len(), 0);
    Ok(())
}
