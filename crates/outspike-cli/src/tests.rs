use super::{CliCommand, CliError, OutputFormat, parse_args};
use outspike_core::{
    i18n::Locale,
    models::{RadarMode, SortBy, StudyWorkflowStatus, WatchlistDurationMode},
};

fn vec_s(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parse_args_handles_all_five_subcommands_and_global_flags() {
    let p1 = parse_args(&vec_s(&[
        "inspect",
        "https://youtu.be/dQw4w9WgXcQ",
        "--md",
        "--offline",
        "--no-sponsorblock",
    ]))
    .unwrap_or_else(|e| panic!("unexpected parse failure: {}", e.message()));
    assert_eq!(p1.global.format, OutputFormat::Markdown);
    assert!(p1.global.offline);
    assert!(matches!(
        p1.command,
        CliCommand::Inspect {
            include_sponsorblock: false,
            ..
        }
    ));

    let p2 = parse_args(&vec_s(&["--json", "channel", "@veritasium", "--refresh"]))
        .unwrap_or_else(|e| panic!("unexpected parse failure: {}", e.message()));
    assert_eq!(p2.global.format, OutputFormat::Json);
    assert!(p2.global.refresh);
    assert!(matches!(p2.command, CliCommand::Channel { .. }));

    let p3 = parse_args(&vec_s(&[
        "compare",
        "vid11111111",
        "vid22222222",
        "vid33333333",
        "--prompt",
        "--niche",
        "Rust Tools",
    ]))
    .unwrap_or_else(|e| panic!("unexpected parse failure: {}", e.message()));
    assert_eq!(p3.global.format, OutputFormat::Markdown);
    assert!(matches!(
        p3.command,
        CliCommand::Compare {
            as_ai_prompt: true,
            ..
        }
    ));

    let p4 = parse_args(&vec_s(&["blueprint", "vid11111111", "--lang", "zh"]))
        .unwrap_or_else(|e| panic!("unexpected parse failure: {}", e.message()));
    assert_eq!(p4.global.locale, Some(Locale::ZhCn));
    assert!(matches!(p4.command, CliCommand::Blueprint { .. }));

    for (raw_lang, expected_loc) in [
        ("zh-TW", Locale::ZhTw),
        ("zh-Hant-HK", Locale::ZhTw),
        ("ja", Locale::Ja),
        ("ko-KR", Locale::Ko),
        ("en-US", Locale::En),
    ] {
        let parsed = parse_args(&vec_s(&["blueprint", "vid11111111", "--lang", raw_lang]))
            .unwrap_or_else(|e| panic!("unexpected --lang {raw_lang} failure: {}", e.message()));
        assert_eq!(parsed.global.locale, Some(expected_loc));
    }

    let p5 = parse_args(&vec_s(&[
        "atoms",
        "search",
        "--kind",
        "hook",
        "--tag",
        "saas",
        "--status",
        "adaptable",
        "--query",
        "stripe",
        "--limit",
        "15",
    ]))
    .unwrap_or_else(|e| panic!("unexpected parse failure: {}", e.message()));
    assert!(matches!(
        p5.command,
        CliCommand::AtomsSearch {
            limit: 15,
            status: Some(StudyWorkflowStatus::Adaptable),
            ..
        }
    ));

    // Conflicting --offline + --refresh rejected cleanly with exit code 2
    let conflict = parse_args(&vec_s(&[
        "inspect",
        "vid11111111",
        "--offline",
        "--refresh",
    ]));
    assert!(matches!(conflict, Err(CliError::Usage(_))));
}

#[test]
fn parse_args_handles_watchlist_hot_scan_and_dossier_subcommands() {
    let wl = parse_args(&vec_s(&[
        "watchlist",
        "hot",
        "--days",
        "5",
        "--group",
        "AI & Dev",
        "--duration",
        "short",
        "--sort",
        "velocity",
        "--rss-fast",
        "--md",
    ]))
    .unwrap_or_else(|e| panic!("watchlist hot parse failed: {}", e.message()));
    assert_eq!(wl.global.format, OutputFormat::Markdown);
    assert!(matches!(
        wl.command,
        CliCommand::WatchlistHot {
            days: 5,
            group: Some(ref g),
            duration: WatchlistDurationMode::IncludeShortClips,
            sort: SortBy::ViewsPerDay,
            rss_fast: true,
            ..
        } if g == "AI & Dev"
    ));

    let sc = parse_args(&vec_s(&[
        "scan",
        "tech_ai",
        "--days",
        "14",
        "--mode",
        "fresh",
        "--include-long",
        "--offline",
        "--json",
    ]))
    .unwrap_or_else(|e| panic!("scan parse failed: {}", e.message()));
    assert!(sc.global.offline);
    assert!(matches!(
        sc.command,
        CliCommand::Scan {
            ref target,
            days: 14,
            mode: RadarMode::FreshBreakout,
            include_long: true,
            ..
        } if target == "tech_ai"
    ));

    let wl_vel_mult = parse_args(&vec_s(&["watchlist", "hot", "--sort", "vel_mult"]))
        .unwrap_or_else(|e| panic!("watchlist vel_mult sort parse failed: {}", e.message()));
    assert!(matches!(
        wl_vel_mult.command,
        CliCommand::WatchlistHot {
            sort: SortBy::VelocityMultiplier,
            ..
        }
    ));

    let dos = parse_args(&vec_s(&[
        "dossier",
        "https://youtu.be/vid11111111",
        "vid22222222",
        "--no-sponsorblock",
        "--md",
    ]))
    .unwrap_or_else(|e| panic!("dossier parse failed: {}", e.message()));
    assert_eq!(dos.global.format, OutputFormat::Markdown);
    assert!(matches!(
        dos.command,
        CliCommand::Dossier {
            ref targets,
            include_sponsorblock: false,
            ..
        } if targets.len() == 2
    ));

    // Reject invalid days, invalid duration/sort/mode, and conflicting flags
    assert!(matches!(
        parse_args(&vec_s(&["watchlist", "hot", "--days", "14"])),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse_args(&vec_s(&["watchlist", "hot", "--rss-fast", "--offline"])),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse_args(&vec_s(&["--offline", "watchlist", "hot", "--rss-fast"])),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse_args(&vec_s(&["watchlist", "hot", "--rss-fast", "--refresh"])),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse_args(&vec_s(&["scan", "tech_ai", "--mode", "bogus"])),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse_args(&vec_s(&["dossier"])),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse_args(&vec_s(&[
            "dossier",
            "v1111111111",
            "v2222222222",
            "v3333333333",
            "v4444444444",
            "v5555555555",
            "v6666666666",
        ])),
        Err(CliError::Usage(_))
    ));
}
