//! Zero-GPUI, zero-Tokio headless CLI engine for Outspike (Stage 2 Step 2.3 + Stage 4 Step 4.3).
//!
//! Shares the exact same local SQLite WAL database (`OUTSPIKE_CONFIG_DIR` aware),
//! `settings.json` proxy preferences, and encrypted API key vault as the desktop workbench.
//! Writes clean JSON or Markdown exclusively to `stdout`, routes diagnostics/errors to `stderr`,
//! and returns `std::process::ExitCode` without ever calling `std::process::exit`.

use chrono::{DateTime, Utc};
use outspike_core::{
    briefing::{
        AtomSearchFilters, AtomSearchReport, AtomSearchScope, ChannelLabReport, CompareVideoInput,
        InspectDataSources, MAX_COMPARE_VIDEOS, MIN_COMPARE_VIDEOS, ScanDiscoveryReport,
        VideoInspectReport, WatchlistHotReport, build_comparison_ai_prompt, build_story_blueprint,
        build_topic_comparison_brief, build_video_inspect_report, render_atom_search_markdown,
        render_channel_dna_markdown, render_comparison_brief_markdown,
        render_scan_discovery_markdown, render_story_blueprint_markdown,
        render_video_inspect_markdown, render_watchlist_hot_markdown,
        serialize_comparison_brief_json,
    },
    creator_lab::compare_against_self_channel,
    dossier::{
        MAX_DOSSIER_VIDEOS, MIN_DOSSIER_VIDEOS, SourceDossierInput, build_source_dossier,
        render_source_dossier_markdown, serialize_source_dossier_json,
    },
    i18n::Locale,
    models::{
        NichePack, PLATFORM_YOUTUBE, RadarMode, ScanParams, SortBy, StudyWorkflowStatus,
        TeardownMaterials, UNLIMITED_MAX_SUBS, VideoOutlier, WatchlistDurationMode,
    },
    niche_presets::effective_pack_for_mode,
    retention::{
        YOUTUBE_WATCH_BASE, build_video_forensics_ext, extract_watch_page_signals_from_html,
        fetch_sponsor_segments, fetch_watch_page_html_from_base,
    },
    scoring::{apply_local_filters, sort_outliers},
    transcript::fetch_video_transcript_with_watch_html,
    youtube_api::{
        ApiCacheStore, ChannelLookupRef, NoopApiCache, QuickSearchTarget, YouTubeApiClient,
        build_proxied_agent, fast_scan_watchlist_rss, fetch_channel_dna_profile,
        inspect_single_video, parse_quick_search_target, refresh_watchlist_channels,
        run_four_stage_funnel_with_params,
    },
};
use outspike_storage::{
    db::{
        SqliteApiCache, commit_scan_results, find_channel_dna_profile_by_handle_or_id,
        get_cached_outlier_by_id, get_self_channel_dna_profile, get_video_forensics_ext,
        get_video_study_note, list_all_cached_outliers, list_channel_dna_profiles,
        list_niche_packs, list_watched_channels, load_cached_pack_outliers_at,
        load_cached_teardown_record, open_db, record_quota_spend_at, save_cached_outlier,
        save_hot_comments, save_transcript, search_swipe_atoms, search_video_study_notes,
        sync_watched_channels_resolving_stubs, upsert_channel_dna_profile,
        upsert_video_forensics_ext,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    settings::load_settings_from,
};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

const EXIT_USAGE: u8 = 2;
const DEFAULT_ATOM_SEARCH_LIMIT: usize = 50;
const DEFAULT_DISCOVERY_LIMIT: usize = 50;
const ALLOWED_WATCHLIST_WINDOW_DAYS: [u32; 4] = [1, 5, 7, 30];
const ALLOWED_SCAN_WINDOW_DAYS: [u32; 5] = [1, 5, 7, 14, 30];

/// Output serialization format emitted to `stdout`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputFormat {
    #[default]
    Json,
    Markdown,
}

/// Global flags shared across subcommands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalOptions {
    pub format: OutputFormat,
    pub offline: bool,
    pub refresh: bool,
    pub locale: Option<Locale>,
    pub config_dir: Option<PathBuf>,
    pub proxy_override: Option<String>,
}

/// Parsed CLI command tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliCommand {
    Help,
    Version,
    WatchlistHot {
        days: u32,
        group: Option<String>,
        duration: WatchlistDurationMode,
        sort: SortBy,
        rss_fast: bool,
        limit: usize,
    },
    Scan {
        target: String,
        days: u32,
        mode: RadarMode,
        search_lang: Option<String>,
        include_long: bool,
        limit: usize,
    },
    Dossier {
        targets: Vec<String>,
        include_comments: bool,
        include_transcript: bool,
        include_forensics: bool,
        include_sponsorblock: bool,
    },
    Inspect {
        target: String,
        include_comments: bool,
        include_transcript: bool,
        include_forensics: bool,
        include_sponsorblock: bool,
    },
    Channel {
        target: String,
    },
    Compare {
        targets: Vec<String>,
        as_ai_prompt: bool,
        target_niche: Option<String>,
    },
    Blueprint {
        target: String,
        include_comments: bool,
        include_transcript: bool,
        include_forensics: bool,
        include_sponsorblock: bool,
    },
    AtomsSearch {
        kind: Option<String>,
        tag: Option<String>,
        status: Option<StudyWorkflowStatus>,
        query: Option<String>,
        limit: usize,
    },
}

/// Parsed invocation combining global options and target subcommand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedInvocation {
    pub global: GlobalOptions,
    pub command: CliCommand,
}

#[derive(Debug)]
pub enum CliError {
    Usage(String),
    Runtime(String),
}

impl CliError {
    fn exit_code(&self) -> ExitCode {
        match self {
            Self::Usage(_) => ExitCode::from(EXIT_USAGE),
            Self::Runtime(_) => ExitCode::FAILURE,
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Usage(msg) | Self::Runtime(msg) => msg,
        }
    }
}

/// Entrypoint used by `src/main.rs` reading process arguments and standard I/O streams.
pub fn run_from_env() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    run_cli(&args, &mut stdout, &mut stderr)
}

/// Executes the CLI against explicit argument slices and writable `stdout` / `stderr` sinks.
pub fn run_cli<WOut: Write, WErr: Write>(
    args: &[String],
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> ExitCode {
    let parsed = match parse_args(args) {
        Ok(inv) => inv,
        Err(err) => {
            let _ = writeln!(stderr, "error: {}", err.message());
            let _ = writeln!(stderr, "Run `outspike-cli --help` for usage.");
            return err.exit_code();
        }
    };

    match execute_invocation(&parsed, stdout, stderr) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(stderr, "error: {}", err.message());
            err.exit_code()
        }
    }
}

fn help_text() -> &'static str {
    "outspike-cli -- Headless YouTube outlier intelligence CLI (zero GPUI)\n\
\n\
USAGE:\n\
  outspike-cli <COMMAND> [OPTIONS]\n\
\n\
COMMANDS:\n\
  watchlist hot                         Grouped tracked-channel hot feed (0-quota RSS fast scan,\n\
                                        deep refresh, or offline SQLite cache; VPH / velocity / mult / views)\n\
  scan <query-or-pack>                  Discover low-sub outliers or fresh breakouts by built-in/custom\n\
                                        Niche Pack ID/name or ad-hoc search query\n\
  dossier <video-id-or-url...>          Tool-agnostic Source Dossier fact pack for 1..5 videos\n\
                                        (hard metrics + VPH, description links, chapters, full transcript,\n\
                                        Most Replayed peaks, audience questions & cross-source synthesis)\n\
  inspect <video-url-or-id>             Full outlier baseline, chapters, transcript, Most Replayed peaks,\n\
                                        comment demand mine, PacingTelemetry, and optional SponsorBlock\n\
  channel <handle-or-url-or-ucid>       Creator Lab 50-upload cleaned DNA profile, Top 20% vs Bottom 20%\n\
                                        contrast, repeatable series clusters, and breakout inflection\n\
  compare <id1> <id2> [<id3>..<id5>]    Multi-video horizontal topic comparison brief (2..5 videos)\n\
  blueprint <video-url-or-id>           StoryBlueprint act-by-act psychological intent contract\n\
                                        (with platform=\"youtube\", never locking stiff verbatim copy)\n\
  atoms search                          Local SQLite search across swipe_atoms and video_study_notes\n\
\n\
COMMON OPTIONS:\n\
  --json                                Emit clean UTF-8 JSON to stdout (default)\n\
  --md, --markdown                      Emit clean Markdown to stdout\n\
  --offline                             Read local SQLite cache only (zero network calls)\n\
  --refresh                             Bypass local 24h cache and re-fetch live data\n\
  --lang <en|zh>                        Override Markdown / blueprint language (default: settings.json)\n\
  --config-dir <path>                   Override OUTSPIKE_CONFIG_DIR / default config directory\n\
  --proxy <url|none>                    Override settings.json proxy URL (\"none\" forces direct)\n\
  -h, --help                            Show this help text\n\
  -V, --version                         Show version\n\
\n\
SUBCOMMAND OPTIONS:\n\
  watchlist hot:\n\
    --days <1|5|7|30>                   Recency window in days (default: 7)\n\
    --group <name>                      Filter tracked channels by Watchlist group name (or \"ungrouped\")\n\
    --duration <long|short|all>         long (>=3m), short (>=1m excl. #shorts), or all (default: long)\n\
    --sort <vph|vel_mult|velocity|mult|views> Sort by VPH, velocity mult, daily velocity, mult, or views\n\
    --rss-fast                          Run 0-quota official channel RSS probe + batched live videos.list\n\
    --limit <n>                         Max videos to output (default: 50)\n\
  scan <query-or-pack>:\n\
    --days <1|5|7|14|30>                Publish window in days (default: 7 for fresh, 30 for outlier)\n\
    --mode <outlier|fresh>              Low-sub outlier mode or fresh breakout mode (default: outlier)\n\
    --include-long                      Include >20m deep long-form videos in YouTube search\n\
    --search-lang <code>                Override YouTube search language (e.g. en, zh, all)\n\
    --limit <n>                         Max videos to output (default: 50)\n\
  dossier / inspect / blueprint:\n\
    --no-comments                       Skip fetching hot comments in live mode\n\
    --no-transcript                     Skip fetching timeline transcript in live mode\n\
    --no-forensics                      Skip watch-page Most Replayed / Storyboard fetch\n\
    --no-sponsorblock                   Skip optional SponsorBlock lookup\n\
  compare:\n\
    --prompt                            Emit ready-to-paste AI Differentiation Topic Prompt (Markdown)\n\
    --niche <text>                      Optional target niche/channel inserted into --prompt\n\
  atoms search:\n\
    --kind <kind>                       all | note | hook | title_formula | thumbnail_frame | peak_clip\n\
    --status <status>                   to_study | adaptable | produced\n\
    --tag <tag>                         Case-insensitive exact tag filter\n\
    --query <text>                      Case-insensitive substring search across notes and atoms\n\
    --limit <n>                         Max items per category (default: 50)\n"
}

fn next_flag_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, CliError> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| CliError::Usage(format!("missing value for {flag}")))
}

fn try_consume_global_flag(
    args: &[String],
    idx: &mut usize,
    global: &mut GlobalOptions,
) -> Result<bool, CliError> {
    let token = args[*idx].as_str();
    match token {
        "--json" => {
            global.format = OutputFormat::Json;
            Ok(true)
        }
        "--md" | "--markdown" => {
            global.format = OutputFormat::Markdown;
            Ok(true)
        }
        "--offline" => {
            global.offline = true;
            Ok(true)
        }
        "--refresh" => {
            global.refresh = true;
            Ok(true)
        }
        "--lang" => {
            let val = next_flag_value(args, idx, "--lang")?;
            let norm = val.trim().to_ascii_lowercase();
            let loc = match norm.as_str() {
                "en" | "en-us" | "en-gb" => Locale::En,
                "zh" | "zh-cn" | "zh_cn" | "cn" => Locale::ZhCn,
                _ => {
                    return Err(CliError::Usage(format!(
                        "unsupported --lang '{val}'; expected 'en' or 'zh'"
                    )));
                }
            };
            global.locale = Some(loc);
            Ok(true)
        }
        "--config-dir" => {
            let val = next_flag_value(args, idx, "--config-dir")?;
            if val.trim().is_empty() {
                return Err(CliError::Usage("--config-dir cannot be empty".to_owned()));
            }
            global.config_dir = Some(PathBuf::from(val));
            Ok(true)
        }
        "--proxy" => {
            let val = next_flag_value(args, idx, "--proxy")?;
            global.proxy_override = Some(val);
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn parse_status_flag(raw: &str) -> Result<StudyWorkflowStatus, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "to_study" | "tostudy" => Ok(StudyWorkflowStatus::ToStudy),
        "adaptable" => Ok(StudyWorkflowStatus::Adaptable),
        "produced" => Ok(StudyWorkflowStatus::Produced),
        _ => Err(CliError::Usage(format!(
            "unsupported --status '{raw}'; expected one of: to_study, adaptable, produced"
        ))),
    }
}

fn parse_window_days_flag(
    raw: &str,
    allowed: &[u32],
    expected_label: &str,
) -> Result<u32, CliError> {
    let parsed = raw.trim().parse::<u32>().map_err(|_| {
        CliError::Usage(format!(
            "invalid --days '{raw}'; expected one of: {expected_label}"
        ))
    })?;
    if allowed.contains(&parsed) {
        Ok(parsed)
    } else {
        Err(CliError::Usage(format!(
            "unsupported --days '{parsed}'; expected one of: {expected_label}"
        )))
    }
}

fn parse_watchlist_duration_flag(raw: &str) -> Result<WatchlistDurationMode, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "long" | "longform" => Ok(WatchlistDurationMode::LongformOnly),
        "short" | "clips" => Ok(WatchlistDurationMode::IncludeShortClips),
        "all" => Ok(WatchlistDurationMode::All),
        _ => Err(CliError::Usage(format!(
            "unsupported --duration '{raw}'; expected one of: long, short, all"
        ))),
    }
}

fn parse_watchlist_sort_flag(raw: &str) -> Result<SortBy, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "vph" => Ok(SortBy::ViewsPerHour),
        "vel_mult" | "velocity_mult" | "velmult" => Ok(SortBy::VelocityMultiplier),
        "velocity" | "daily" => Ok(SortBy::ViewsPerDay),
        "mult" | "multiplier" => Ok(SortBy::OutlierMultiplier),
        "views" => Ok(SortBy::TotalViews),
        _ => Err(CliError::Usage(format!(
            "unsupported --sort '{raw}'; expected one of: vph, vel_mult, velocity, mult, views"
        ))),
    }
}

fn parse_radar_mode_flag(raw: &str) -> Result<RadarMode, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "outlier" => Ok(RadarMode::Outlier),
        "fresh" | "fresh_breakout" => Ok(RadarMode::FreshBreakout),
        _ => Err(CliError::Usage(format!(
            "unsupported --mode '{raw}'; expected one of: outlier, fresh"
        ))),
    }
}

fn parse_positive_limit(raw: &str) -> Result<usize, CliError> {
    let parsed_limit = raw
        .trim()
        .parse::<usize>()
        .map_err(|_| CliError::Usage(format!("invalid --limit '{raw}'; expected integer")))?;
    if parsed_limit == 0 {
        return Err(CliError::Usage("--limit must be >= 1".to_owned()));
    }
    Ok(parsed_limit)
}

/// Parses CLI arguments into a strongly-typed [`ParsedInvocation`].
pub fn parse_args(args: &[String]) -> Result<ParsedInvocation, CliError> {
    if args.is_empty() {
        return Ok(ParsedInvocation {
            global: GlobalOptions::default(),
            command: CliCommand::Help,
        });
    }

    let mut global = GlobalOptions::default();
    let mut idx = 0usize;

    // Consume leading global flags or top-level help/version
    while idx < args.len() {
        let tok = args[idx].as_str();
        if matches!(tok, "-h" | "--help" | "help") {
            return Ok(ParsedInvocation {
                global,
                command: CliCommand::Help,
            });
        }
        if matches!(tok, "-V" | "--version") {
            return Ok(ParsedInvocation {
                global,
                command: CliCommand::Version,
            });
        }
        if try_consume_global_flag(args, &mut idx, &mut global)? {
            idx += 1;
            continue;
        }
        break;
    }

    let Some(subcmd) = args.get(idx).map(String::as_str) else {
        return Ok(ParsedInvocation {
            global,
            command: CliCommand::Help,
        });
    };
    idx += 1;

    let command = match subcmd {
        "watchlist" => {
            let Some(action) = args.get(idx).map(String::as_str) else {
                return Err(CliError::Usage(
                    "`watchlist` requires a subcommand (expected `watchlist hot`)".to_owned(),
                ));
            };
            if matches!(action, "-h" | "--help") {
                return Ok(ParsedInvocation {
                    global,
                    command: CliCommand::Help,
                });
            }
            if action != "hot" {
                return Err(CliError::Usage(format!(
                    "unsupported `watchlist` subcommand '{action}'; expected `hot`"
                )));
            }
            idx += 1;

            let mut days: u32 = 7;
            let mut group: Option<String> = None;
            let mut duration = WatchlistDurationMode::LongformOnly;
            let mut sort = SortBy::ViewsPerHour;
            let mut rss_fast = false;
            let mut limit = DEFAULT_DISCOVERY_LIMIT;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if matches!(tok, "-h" | "--help") {
                    return Ok(ParsedInvocation {
                        global,
                        command: CliCommand::Help,
                    });
                }
                if try_consume_global_flag(args, &mut idx, &mut global)? {
                    idx += 1;
                    continue;
                }
                match tok {
                    "--days" => {
                        let val = next_flag_value(args, &mut idx, "--days")?;
                        days = parse_window_days_flag(
                            &val,
                            &ALLOWED_WATCHLIST_WINDOW_DAYS,
                            "1, 5, 7, 30",
                        )?;
                    }
                    "--group" => {
                        let val = next_flag_value(args, &mut idx, "--group")?;
                        if val.trim().is_empty() {
                            return Err(CliError::Usage("--group cannot be empty".to_owned()));
                        }
                        group = Some(val.trim().to_owned());
                    }
                    "--duration" => {
                        let val = next_flag_value(args, &mut idx, "--duration")?;
                        duration = parse_watchlist_duration_flag(&val)?;
                    }
                    "--sort" => {
                        let val = next_flag_value(args, &mut idx, "--sort")?;
                        sort = parse_watchlist_sort_flag(&val)?;
                    }
                    "--rss-fast" => {
                        rss_fast = true;
                    }
                    "--limit" => {
                        let val = next_flag_value(args, &mut idx, "--limit")?;
                        limit = parse_positive_limit(&val)?;
                    }
                    other if other.starts_with('-') => {
                        return Err(CliError::Usage(format!(
                            "unknown flag '{other}' for `watchlist hot`"
                        )));
                    }
                    positional => {
                        return Err(CliError::Usage(format!(
                            "unexpected positional argument '{positional}' for `watchlist hot`"
                        )));
                    }
                }
                idx += 1;
            }

            if rss_fast && global.offline {
                return Err(CliError::Usage(
                    "--rss-fast and --offline cannot be combined".to_owned(),
                ));
            }
            if rss_fast && global.refresh {
                return Err(CliError::Usage(
                    "--rss-fast and --refresh cannot be combined".to_owned(),
                ));
            }

            CliCommand::WatchlistHot {
                days,
                group,
                duration,
                sort,
                rss_fast,
                limit,
            }
        }
        "scan" => {
            let mut target: Option<String> = None;
            let mut days_override: Option<u32> = None;
            let mut mode = RadarMode::Outlier;
            let mut search_lang: Option<String> = None;
            let mut include_long = false;
            let mut limit = DEFAULT_DISCOVERY_LIMIT;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if matches!(tok, "-h" | "--help") {
                    return Ok(ParsedInvocation {
                        global,
                        command: CliCommand::Help,
                    });
                }
                if try_consume_global_flag(args, &mut idx, &mut global)? {
                    idx += 1;
                    continue;
                }
                match tok {
                    "--days" => {
                        let val = next_flag_value(args, &mut idx, "--days")?;
                        days_override = Some(parse_window_days_flag(
                            &val,
                            &ALLOWED_SCAN_WINDOW_DAYS,
                            "1, 5, 7, 14, 30",
                        )?);
                    }
                    "--mode" => {
                        let val = next_flag_value(args, &mut idx, "--mode")?;
                        mode = parse_radar_mode_flag(&val)?;
                    }
                    "--include-long" => {
                        include_long = true;
                    }
                    "--search-lang" => {
                        let val = next_flag_value(args, &mut idx, "--search-lang")?;
                        if val.trim().is_empty() {
                            return Err(CliError::Usage(
                                "--search-lang cannot be empty".to_owned(),
                            ));
                        }
                        search_lang = Some(val.trim().to_ascii_lowercase());
                    }
                    "--limit" => {
                        let val = next_flag_value(args, &mut idx, "--limit")?;
                        limit = parse_positive_limit(&val)?;
                    }
                    other if other.starts_with('-') => {
                        return Err(CliError::Usage(format!(
                            "unknown flag '{other}' for `scan`"
                        )));
                    }
                    positional => {
                        if target.is_some() {
                            return Err(CliError::Usage(format!(
                                "unexpected extra argument '{positional}' for `scan` (quote multi-word queries)"
                            )));
                        }
                        if positional.trim().is_empty() {
                            return Err(CliError::Usage(
                                "`scan` <query-or-pack> cannot be empty".to_owned(),
                            ));
                        }
                        target = Some(positional.trim().to_owned());
                    }
                }
                idx += 1;
            }

            let target = target.ok_or_else(|| {
                CliError::Usage("`scan` requires a <query-or-pack> argument".to_owned())
            })?;
            let days = days_override.unwrap_or(match mode {
                RadarMode::FreshBreakout => 7,
                RadarMode::Outlier => 30,
            });

            CliCommand::Scan {
                target,
                days,
                mode,
                search_lang,
                include_long,
                limit,
            }
        }
        "dossier" => {
            let mut targets: Vec<String> = Vec::new();
            let mut include_comments = true;
            let mut include_transcript = true;
            let mut include_forensics = true;
            let mut include_sponsorblock = true;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if matches!(tok, "-h" | "--help") {
                    return Ok(ParsedInvocation {
                        global,
                        command: CliCommand::Help,
                    });
                }
                if try_consume_global_flag(args, &mut idx, &mut global)? {
                    idx += 1;
                    continue;
                }
                match tok {
                    "--no-comments" => include_comments = false,
                    "--no-transcript" => include_transcript = false,
                    "--no-forensics" => include_forensics = false,
                    "--no-sponsorblock" => include_sponsorblock = false,
                    other if other.starts_with('-') => {
                        return Err(CliError::Usage(format!(
                            "unknown flag '{other}' for `dossier`"
                        )));
                    }
                    positional => targets.push(positional.to_owned()),
                }
                idx += 1;
            }

            if targets.len() < MIN_DOSSIER_VIDEOS || targets.len() > MAX_DOSSIER_VIDEOS {
                return Err(CliError::Usage(format!(
                    "`dossier` requires {MIN_DOSSIER_VIDEOS} to {MAX_DOSSIER_VIDEOS} video URLs or IDs (received {})",
                    targets.len()
                )));
            }

            CliCommand::Dossier {
                targets,
                include_comments,
                include_transcript,
                include_forensics,
                include_sponsorblock,
            }
        }
        "inspect" | "blueprint" => {
            let is_blueprint = subcmd == "blueprint";
            let mut target: Option<String> = None;
            let mut include_comments = true;
            let mut include_transcript = true;
            let mut include_forensics = true;
            let mut include_sponsorblock = true;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if matches!(tok, "-h" | "--help") {
                    return Ok(ParsedInvocation {
                        global,
                        command: CliCommand::Help,
                    });
                }
                if try_consume_global_flag(args, &mut idx, &mut global)? {
                    idx += 1;
                    continue;
                }
                match tok {
                    "--no-comments" => include_comments = false,
                    "--no-transcript" => include_transcript = false,
                    "--no-forensics" => include_forensics = false,
                    "--no-sponsorblock" => include_sponsorblock = false,
                    other if other.starts_with('-') => {
                        return Err(CliError::Usage(format!(
                            "unknown flag '{other}' for `{subcmd}`"
                        )));
                    }
                    positional => {
                        if target.is_some() {
                            return Err(CliError::Usage(format!(
                                "unexpected extra argument '{positional}' for `{subcmd}`"
                            )));
                        }
                        target = Some(positional.to_owned());
                    }
                }
                idx += 1;
            }

            let target = target.ok_or_else(|| {
                CliError::Usage(format!("`{subcmd}` requires a <video-url-or-id> argument"))
            })?;
            if is_blueprint {
                CliCommand::Blueprint {
                    target,
                    include_comments,
                    include_transcript,
                    include_forensics,
                    include_sponsorblock,
                }
            } else {
                CliCommand::Inspect {
                    target,
                    include_comments,
                    include_transcript,
                    include_forensics,
                    include_sponsorblock,
                }
            }
        }
        "channel" => {
            let mut target: Option<String> = None;
            while idx < args.len() {
                let tok = args[idx].as_str();
                if matches!(tok, "-h" | "--help") {
                    return Ok(ParsedInvocation {
                        global,
                        command: CliCommand::Help,
                    });
                }
                if try_consume_global_flag(args, &mut idx, &mut global)? {
                    idx += 1;
                    continue;
                }
                if tok.starts_with('-') {
                    return Err(CliError::Usage(format!(
                        "unknown flag '{tok}' for `channel`"
                    )));
                }
                if target.is_some() {
                    return Err(CliError::Usage(format!(
                        "unexpected extra argument '{tok}' for `channel`"
                    )));
                }
                target = Some(tok.to_owned());
                idx += 1;
            }
            let target = target.ok_or_else(|| {
                CliError::Usage("`channel` requires a <handle-or-url-or-ucid> argument".to_owned())
            })?;
            CliCommand::Channel { target }
        }
        "compare" => {
            let mut targets: Vec<String> = Vec::new();
            let mut as_ai_prompt = false;
            let mut target_niche: Option<String> = None;
            while idx < args.len() {
                let tok = args[idx].as_str();
                if matches!(tok, "-h" | "--help") {
                    return Ok(ParsedInvocation {
                        global,
                        command: CliCommand::Help,
                    });
                }
                if try_consume_global_flag(args, &mut idx, &mut global)? {
                    idx += 1;
                    continue;
                }
                match tok {
                    "--prompt" => {
                        as_ai_prompt = true;
                        global.format = OutputFormat::Markdown;
                    }
                    "--niche" => {
                        let val = next_flag_value(args, &mut idx, "--niche")?;
                        target_niche = Some(val);
                    }
                    other if other.starts_with('-') => {
                        return Err(CliError::Usage(format!(
                            "unknown flag '{other}' for `compare`"
                        )));
                    }
                    positional => targets.push(positional.to_owned()),
                }
                idx += 1;
            }
            if targets.len() < MIN_COMPARE_VIDEOS || targets.len() > MAX_COMPARE_VIDEOS {
                return Err(CliError::Usage(format!(
                    "`compare` requires {MIN_COMPARE_VIDEOS} to {MAX_COMPARE_VIDEOS} video URLs or IDs (received {})",
                    targets.len()
                )));
            }
            CliCommand::Compare {
                targets,
                as_ai_prompt,
                target_niche,
            }
        }
        "atoms" => {
            let Some(action) = args.get(idx).map(String::as_str) else {
                return Err(CliError::Usage(
                    "`atoms` requires a subcommand (expected `atoms search`)".to_owned(),
                ));
            };
            if matches!(action, "-h" | "--help") {
                return Ok(ParsedInvocation {
                    global,
                    command: CliCommand::Help,
                });
            }
            if action != "search" {
                return Err(CliError::Usage(format!(
                    "unsupported `atoms` subcommand '{action}'; expected `search`"
                )));
            }
            idx += 1;

            let mut kind: Option<String> = None;
            let mut tag: Option<String> = None;
            let mut status: Option<StudyWorkflowStatus> = None;
            let mut query: Option<String> = None;
            let mut limit = DEFAULT_ATOM_SEARCH_LIMIT;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if matches!(tok, "-h" | "--help") {
                    return Ok(ParsedInvocation {
                        global,
                        command: CliCommand::Help,
                    });
                }
                if try_consume_global_flag(args, &mut idx, &mut global)? {
                    idx += 1;
                    continue;
                }
                match tok {
                    "--kind" => {
                        let val = next_flag_value(args, &mut idx, "--kind")?;
                        // Validate eagerly so bad --kind returns exit code 2
                        let _ = AtomSearchScope::parse(&val)
                            .map_err(|e| CliError::Usage(e.to_string()))?;
                        kind = Some(val);
                    }
                    "--tag" => {
                        let val = next_flag_value(args, &mut idx, "--tag")?;
                        tag = Some(val);
                    }
                    "--status" => {
                        let val = next_flag_value(args, &mut idx, "--status")?;
                        status = Some(parse_status_flag(&val)?);
                    }
                    "--query" | "-q" => {
                        let val = next_flag_value(args, &mut idx, tok)?;
                        query = Some(val);
                    }
                    "--limit" => {
                        let val = next_flag_value(args, &mut idx, "--limit")?;
                        let parsed_limit = val.trim().parse::<usize>().map_err(|_| {
                            CliError::Usage(format!("invalid --limit '{val}'; expected integer"))
                        })?;
                        if parsed_limit == 0 {
                            return Err(CliError::Usage("--limit must be >= 1".to_owned()));
                        }
                        limit = parsed_limit;
                    }
                    other if other.starts_with('-') => {
                        return Err(CliError::Usage(format!(
                            "unknown flag '{other}' for `atoms search`"
                        )));
                    }
                    positional => {
                        if query.is_none() {
                            query = Some(positional.to_owned());
                        } else {
                            return Err(CliError::Usage(format!(
                                "unexpected extra argument '{positional}' for `atoms search`"
                            )));
                        }
                    }
                }
                idx += 1;
            }

            CliCommand::AtomsSearch {
                kind,
                tag,
                status,
                query,
                limit,
            }
        }
        unknown => {
            return Err(CliError::Usage(format!(
                "unknown command '{unknown}'; expected one of: watchlist, scan, dossier, inspect, channel, compare, blueprint, atoms"
            )));
        }
    };

    if global.offline && global.refresh {
        return Err(CliError::Usage(
            "--offline and --refresh cannot be combined".to_owned(),
        ));
    }

    Ok(ParsedInvocation { global, command })
}

// ── Input Target Normalizers ──

fn is_valid_video_id(candidate: &str) -> bool {
    candidate.len() == 11
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Resolves a YouTube video URL (`watch?v=`, `youtu.be/`, `/shorts/`, `/live/`, `/embed/`) or bare 11-char ID.
pub fn parse_video_id_arg(raw: &str) -> Result<String, CliError> {
    let trimmed = raw.trim();
    if let Some(QuickSearchTarget::VideoId(vid)) = parse_quick_search_target(trimmed) {
        return Ok(vid);
    }
    if is_valid_video_id(trimmed) {
        return Ok(trimmed.to_owned());
    }
    Err(CliError::Usage(format!(
        "invalid YouTube video URL or 11-character ID: '{raw}'"
    )))
}

/// Resolves a YouTube channel URL, `@handle`, bare handle, or `UC...` channel ID.
pub fn parse_channel_ref_arg(raw: &str) -> Result<ChannelLookupRef, CliError> {
    let trimmed = raw.trim();
    match parse_quick_search_target(trimmed) {
        Some(QuickSearchTarget::ChannelHandle(h)) => Ok(ChannelLookupRef::Handle(h)),
        Some(QuickSearchTarget::ChannelId(cid)) => Ok(ChannelLookupRef::Id(cid)),
        _ => {
            let bare = trimmed.trim_start_matches('@');
            if (2..=64).contains(&bare.len())
                && bare
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            {
                return Ok(ChannelLookupRef::Handle(format!("@{bare}")));
            }
            Err(CliError::Usage(format!(
                "invalid YouTube channel handle, URL, or UC... ID: '{raw}'"
            )))
        }
    }
}

// ── Shared Runtime Context & Execution ──

struct RuntimeEnv {
    paths: AppPaths,
    proxy_setting: String,
    locale: Locale,
}

impl RuntimeEnv {
    fn resolve(global: &GlobalOptions) -> Result<Self, CliError> {
        let paths = match &global.config_dir {
            Some(dir) => AppPaths::resolve_with_override(Some(OsStr::new(dir))),
            None => AppPaths::resolve(),
        };
        let settings = load_settings_from(&paths.settings_file_path())
            .map_err(|e| CliError::Runtime(format!("failed to load settings.json: {e}")))?;
        let proxy_setting = global
            .proxy_override
            .clone()
            .unwrap_or_else(|| settings.proxy_url.clone());
        let locale = global.locale.unwrap_or(settings.locale);
        Ok(Self {
            paths,
            proxy_setting,
            locale,
        })
    }
}

struct InspectOptions {
    include_comments: bool,
    include_transcript: bool,
    include_forensics: bool,
    include_sponsorblock: bool,
    /// When `false` (used by `compare` without `--refresh`), reuses whatever materials/forensics are already cached in SQLite without spending network requests.
    fetch_missing_enrichment: bool,
}

fn resolve_video_inspect_report<WErr: Write>(
    env: &RuntimeEnv,
    global: &GlobalOptions,
    video_id: &str,
    opts: &InspectOptions,
    stderr: &mut WErr,
) -> Result<VideoInspectReport, CliError> {
    let conn = open_db(&env.paths.sqlite_db_path())
        .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

    let mut sources = InspectDataSources {
        video_source: "cache".to_owned(),
        comments_source: "none".to_owned(),
        transcript_source: "none".to_owned(),
        forensics_source: "none".to_owned(),
        sponsorblock_included: false,
    };

    // 1. Base VideoOutlier (cache-first unless --refresh)
    let cached_outlier = if global.refresh {
        None
    } else {
        get_cached_outlier_by_id(&conn, video_id)
            .map_err(|e| CliError::Runtime(format!("SQLite lookup failed: {e}")))?
    };

    let outlier = if let Some(found) = cached_outlier {
        (*found).clone()
    } else {
        if global.offline {
            return Err(CliError::Runtime(format!(
                "video '{video_id}' is not in local SQLite cache (running in --offline mode). Re-run without --offline to fetch."
            )));
        }
        let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
            CliError::Runtime(format!(
                "YouTube API Key required to fetch '{video_id}': {e} (configure in Outspike Settings or set OUTSPIKE_YOUTUBE_API_KEY)"
            ))
        })?;
        let agent = build_proxied_agent(&env.proxy_setting)
            .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
        let mut sqlite_cache = SqliteApiCache::new(&conn);
        let mut noop_cache = NoopApiCache;
        let cache_ref: &mut dyn ApiCacheStore = if global.refresh {
            &mut noop_cache
        } else {
            &mut sqlite_cache
        };
        let (fetched, spends) = inspect_single_video(&agent, &api_key, video_id, cache_ref)
            .map_err(|e| CliError::Runtime(format!("failed to inspect video '{video_id}': {e}")))?;
        save_cached_outlier(&conn, &fetched)
            .map_err(|e| CliError::Runtime(format!("failed to cache outlier '{video_id}': {e}")))?;
        for spend in &spends {
            let dt = DateTime::from_timestamp(spend.created_at_unix, 0).unwrap_or_else(Utc::now);
            let _ = record_quota_spend_at(&conn, &spend.endpoint, spend.units, dt);
        }
        "live_api".clone_into(&mut sources.video_source);
        (*fetched).clone()
    };

    // 2. Teardown materials (Top 20 hot comments + timeline transcript)
    let cached_mats = load_cached_teardown_record(&conn, video_id)
        .map_err(|e| CliError::Runtime(format!("SQLite teardown lookup failed: {e}")))?;

    let mut comments = cached_mats
        .as_ref()
        .and_then(|r| r.comments.clone())
        .unwrap_or_default();
    let has_cached_comments = cached_mats.as_ref().is_some_and(|r| r.comments.is_some());
    if has_cached_comments {
        "cache".clone_into(&mut sources.comments_source);
    }

    let mut transcript = cached_mats
        .as_ref()
        .and_then(|r| r.transcript.clone())
        .unwrap_or_default();
    let has_cached_transcript = cached_mats.as_ref().is_some_and(|r| r.transcript.is_some());
    if has_cached_transcript {
        "cache".clone_into(&mut sources.transcript_source);
    }

    let mut captured_watch_html: Option<String> = None;

    if !global.offline && opts.fetch_missing_enrichment {
        let need_transcript = opts.include_transcript && (global.refresh || !has_cached_transcript);
        let need_comments = opts.include_comments && (global.refresh || !has_cached_comments);

        if need_transcript || need_comments {
            match build_proxied_agent(&env.proxy_setting) {
                Ok(agent) => {
                    if need_transcript {
                        let preferred_lang = match env.locale {
                            Locale::En => "en",
                            Locale::ZhCn => "zh",
                        };
                        let fetched = fetch_video_transcript_with_watch_html(
                            &agent,
                            video_id,
                            preferred_lang,
                            &env.proxy_setting,
                            true,
                        );
                        captured_watch_html = fetched.watch_html;
                        match fetched.transcript {
                            Ok(segments) => {
                                transcript = segments;
                                let _ = save_transcript(&conn, video_id, &transcript);
                                "live_zero_quota".clone_into(&mut sources.transcript_source);
                            }
                            Err(err) => {
                                let _ = writeln!(
                                    stderr,
                                    "note: transcript unavailable for {video_id}: {err}"
                                );
                                "unavailable".clone_into(&mut sources.transcript_source);
                            }
                        }
                    }

                    if need_comments {
                        match read_youtube_api_key_with_paths(&env.paths) {
                            Ok(api_key) => {
                                if let Ok(client) = YouTubeApiClient::new(&agent, &api_key) {
                                    let mut sqlite_cache = SqliteApiCache::new(&conn);
                                    let mut noop_cache = NoopApiCache;
                                    let cache_ref: &mut dyn ApiCacheStore = if global.refresh {
                                        &mut noop_cache
                                    } else {
                                        &mut sqlite_cache
                                    };
                                    match client.comment_threads_list(video_id, 20, cache_ref) {
                                        Ok((fetched_comments, spend_opt)) => {
                                            comments = fetched_comments;
                                            let _ = save_hot_comments(&conn, video_id, &comments);
                                            if let Some(sp) = spend_opt {
                                                let dt =
                                                    DateTime::from_timestamp(sp.created_at_unix, 0)
                                                        .unwrap_or_else(Utc::now);
                                                let _ = record_quota_spend_at(
                                                    &conn,
                                                    &sp.endpoint,
                                                    sp.units,
                                                    dt,
                                                );
                                            }
                                            "live_api".clone_into(&mut sources.comments_source);
                                        }
                                        Err(err) => {
                                            let _ = writeln!(
                                                stderr,
                                                "note: hot comments unavailable for {video_id}: {err}"
                                            );
                                            "unavailable".clone_into(&mut sources.comments_source);
                                        }
                                    }
                                }
                            }
                            Err(_) => {
                                let _ = writeln!(
                                    stderr,
                                    "note: skipping live hot comments for {video_id} (no YouTube API key configured)"
                                );
                            }
                        }
                    }
                }
                Err(err) => {
                    let _ = writeln!(stderr, "note: proxy client init failed: {err}");
                }
            }
        }
    }

    // 3. Single-video extended forensics (Most Replayed, Storyboard, optional SponsorBlock, PacingTelemetry)
    let mut forensics = if global.refresh {
        None
    } else {
        get_video_forensics_ext(&conn, video_id)
            .map_err(|e| CliError::Runtime(format!("SQLite forensics lookup failed: {e}")))?
    };

    if forensics.is_some() {
        "cache".clone_into(&mut sources.forensics_source);
        sources.sponsorblock_included = forensics
            .as_ref()
            .is_some_and(|f| !f.sponsor_segments.is_empty());
    } else if !global.offline && opts.fetch_missing_enrichment && opts.include_forensics {
        match build_proxied_agent(&env.proxy_setting) {
            Ok(agent) => {
                let watch_signals = match captured_watch_html.take() {
                    Some(html) => Some(extract_watch_page_signals_from_html(
                        &html,
                        Some(outlier.duration_sec),
                    )),
                    None => {
                        match fetch_watch_page_html_from_base(&agent, YOUTUBE_WATCH_BASE, video_id)
                        {
                            Ok(html) => Some(extract_watch_page_signals_from_html(
                                &html,
                                Some(outlier.duration_sec),
                            )),
                            Err(err) => {
                                let _ = writeln!(
                                    stderr,
                                    "note: watch-page retention fetch degraded for {video_id}: {err}"
                                );
                                None
                            }
                        }
                    }
                };
                let sponsor_segments = if opts.include_sponsorblock {
                    fetch_sponsor_segments(&agent, video_id)
                } else {
                    Vec::new()
                };
                let built = build_video_forensics_ext(
                    &outlier,
                    &comments,
                    &transcript,
                    watch_signals,
                    sponsor_segments,
                    Utc::now().timestamp(),
                );
                let _ = upsert_video_forensics_ext(&conn, &built);
                sources.forensics_source = if built.heatmap.is_some() {
                    "live_watch_page".to_owned()
                } else {
                    "live_offline_fallback".to_owned()
                };
                sources.sponsorblock_included = !built.sponsor_segments.is_empty();
                forensics = Some(built);
            }
            Err(err) => {
                let _ = writeln!(stderr, "note: forensics proxy init failed: {err}");
            }
        }
    }

    let study_note = get_video_study_note(&conn, video_id)
        .map_err(|e| CliError::Runtime(format!("SQLite study note lookup failed: {e}")))?;

    let mats = TeardownMaterials {
        video_id: video_id.to_owned(),
        comments,
        transcript,
        fetched_at_unix: cached_mats.map_or_else(|| Utc::now().timestamp(), |m| m.fetched_at_unix),
    };

    Ok(build_video_inspect_report(
        outlier,
        Some(&mats),
        forensics.as_ref(),
        study_note,
        sources,
        Utc::now().timestamp(),
    ))
}

fn execute_invocation<WOut: Write, WErr: Write>(
    inv: &ParsedInvocation,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    match &inv.command {
        CliCommand::Help => {
            write!(stdout, "{}", help_text())
                .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
            Ok(())
        }
        CliCommand::Version => {
            writeln!(stdout, "outspike-cli {}", env!("CARGO_PKG_VERSION"))
                .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
            Ok(())
        }
        CliCommand::WatchlistHot {
            days,
            group,
            duration,
            sort,
            rss_fast,
            limit,
        } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let conn = open_db(&env.paths.sqlite_db_path())
                .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

            let all_watched = list_watched_channels(&conn).map_err(|e| {
                CliError::Runtime(format!("failed to load Watchlist channels: {e}"))
            })?;
            if all_watched.is_empty() {
                return Err(CliError::Runtime(
                    "no tracked Watchlist channels found in local SQLite. Add channels in Outspike first."
                        .to_owned(),
                ));
            }

            let targets: Vec<_> = match group.as_deref() {
                None => all_watched,
                Some(raw_group) => {
                    let g = raw_group.trim();
                    all_watched
                        .into_iter()
                        .filter(|ch| {
                            ch.normalized_group().eq_ignore_ascii_case(g)
                                || (g.eq_ignore_ascii_case("ungrouped")
                                    && ch.normalized_group().is_empty())
                        })
                        .collect()
                }
            };
            if targets.is_empty() {
                return Err(CliError::Runtime(format!(
                    "no tracked Watchlist channels matched group '{}'",
                    group.as_deref().unwrap_or("")
                )));
            }

            let target_ids: HashSet<&str> = targets.iter().map(|c| c.channel_id.as_str()).collect();

            // Gather locally cached videos for these tracked channels (`saved_outliers` first, then Creator Lab fallback).
            let mut by_video_id: HashMap<String, Arc<VideoOutlier>> = HashMap::new();
            for item in list_all_cached_outliers(&conn)
                .map_err(|e| CliError::Runtime(format!("failed to read cached outliers: {e}")))?
            {
                if target_ids.contains(item.channel_id.as_str()) {
                    by_video_id.entry(item.video_id.clone()).or_insert(item);
                }
            }
            if let Ok(profiles) = list_channel_dna_profiles(&conn) {
                for prof in profiles {
                    if !target_ids.contains(prof.channel_id.as_str()) {
                        continue;
                    }
                    for upload in prof.recent_uploads {
                        by_video_id
                            .entry(upload.video_id.clone())
                            .or_insert_with(|| Arc::new(upload));
                    }
                }
            }

            let mut quota_units_spent = 0_u32;
            let mut rss_probed_channels = 0_usize;
            let mut rss_failed_channels: Vec<String> = Vec::new();

            let use_rss_live =
                *rss_fast || (!inv.global.offline && !inv.global.refresh && by_video_id.is_empty());

            let data_source: String = if use_rss_live {
                let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
                    CliError::Runtime(format!(
                        "YouTube API Key required for live Watchlist RSS scan: {e} (configure in Outspike Settings or set OUTSPIKE_YOUTUBE_API_KEY)"
                    ))
                })?;
                let agent = build_proxied_agent(&env.proxy_setting)
                    .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
                let mut live_cache = SqliteApiCache::new(&conn).with_ttl_secs(0);
                let (result, spends) = fast_scan_watchlist_rss(
                    &agent,
                    &api_key,
                    &targets,
                    *duration,
                    Some(*days),
                    &mut live_cache,
                )
                .map_err(|e| CliError::Runtime(format!("Watchlist RSS fast scan failed: {e}")))?;

                let _ = sync_watched_channels_resolving_stubs(
                    &conn,
                    &targets,
                    &result.updated_channels,
                );
                commit_scan_results(
                    &conn,
                    "watchlist_rss_fast_radar",
                    &result.recent_outliers,
                    &spends,
                )
                .map_err(|e| CliError::Runtime(format!("failed to persist RSS results: {e}")))?;

                quota_units_spent = spends.iter().map(|s| s.units).sum();
                rss_probed_channels = result.rss_probed_channels;
                rss_failed_channels = result
                    .rss_failed_channels
                    .into_iter()
                    .map(|f| format!("{} ({}): {}", f.channel_title, f.channel_id, f.error))
                    .collect();
                if !rss_failed_channels.is_empty() {
                    let _ = writeln!(
                        stderr,
                        "note: skipped {} RSS channel(s) due to 429/timeout: {}",
                        rss_failed_channels.len(),
                        rss_failed_channels.join(", ")
                    );
                }
                for item in result.recent_outliers {
                    by_video_id.insert(item.video_id.clone(), item);
                }
                "rss_fast".to_owned()
            } else if inv.global.refresh {
                let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
                    CliError::Runtime(format!(
                        "YouTube API Key required for Watchlist --refresh: {e} (configure in Outspike Settings or set OUTSPIKE_YOUTUBE_API_KEY)"
                    ))
                })?;
                let agent = build_proxied_agent(&env.proxy_setting)
                    .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
                let mut live_cache = SqliteApiCache::new(&conn).with_ttl_secs(0);
                let (result, spends) = refresh_watchlist_channels(
                    &agent,
                    &api_key,
                    &targets,
                    50,
                    *duration,
                    &mut live_cache,
                )
                .map_err(|e| CliError::Runtime(format!("Watchlist deep refresh failed: {e}")))?;

                let _ = sync_watched_channels_resolving_stubs(
                    &conn,
                    &targets,
                    &result.updated_channels,
                );
                commit_scan_results(
                    &conn,
                    "watchlist_weekly_radar",
                    &result.recent_outliers,
                    &spends,
                )
                .map_err(|e| {
                    CliError::Runtime(format!("failed to persist Watchlist refresh: {e}"))
                })?;

                quota_units_spent = spends.iter().map(|s| s.units).sum();
                for item in result.recent_outliers {
                    by_video_id.insert(item.video_id.clone(), item);
                }
                "deep_refresh".to_owned()
            } else if inv.global.offline {
                "cache_offline".to_owned()
            } else {
                "cache".to_owned()
            };

            let max_hours = f64::from(*days) * 24.0;
            let mut filtered: Vec<Arc<VideoOutlier>> = by_video_id
                .into_values()
                .filter(|v| duration.matches_video(v.duration_sec, &v.title))
                .filter(|v| v.effective_age_hours() <= max_hours)
                .collect();
            sort_outliers(&mut filtered, *sort);
            filtered.truncate(*limit);

            let videos: Vec<VideoOutlier> = filtered.into_iter().map(|a| (*a).clone()).collect();
            let report = WatchlistHotReport {
                platform: PLATFORM_YOUTUBE.to_owned(),
                data_source,
                days: *days,
                group: group.clone(),
                duration_mode: *duration,
                sort_by: *sort,
                tracked_channel_count: targets.len(),
                video_count: videos.len(),
                quota_units_spent,
                rss_probed_channels,
                rss_failed_channels,
                videos,
                generated_at_unix: Utc::now().timestamp(),
            };
            write_formatted(&report, inv.global.format, stdout, |r| {
                render_watchlist_hot_markdown(r, env.locale)
            })
        }
        CliCommand::Scan {
            target,
            days,
            mode,
            search_lang,
            include_long,
            limit,
        } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let conn = open_db(&env.paths.sqlite_db_path())
                .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

            let packs = list_niche_packs(&conn)
                .map_err(|e| CliError::Runtime(format!("failed to load Niche Packs: {e}")))?;
            let matched_pack = packs.into_iter().find(|p| {
                p.id.eq_ignore_ascii_case(target)
                    || p.name_en.eq_ignore_ascii_case(target)
                    || p.name_zh.eq_ignore_ascii_case(target)
            });

            let (pack, target_kind) = if let Some(found) = matched_pack {
                (found, "pack".to_owned())
            } else {
                let norm_lang = search_lang.as_deref().unwrap_or("en").to_ascii_lowercase();
                let adhoc = NichePack {
                    id: format!("custom:{}", target.to_ascii_lowercase()),
                    name_en: target.clone(),
                    name_zh: target.clone(),
                    icon: "Search".to_owned(),
                    queries: vec![target.clone()],
                    disabled_queries: Vec::new(),
                    default_lang: norm_lang,
                    default_max_subs: if *mode == RadarMode::FreshBreakout {
                        UNLIMITED_MAX_SUBS
                    } else {
                        50_000
                    },
                    is_builtin: false,
                    sort_order: 999,
                };
                (adhoc, "query".to_owned())
            };

            let mut filters = mode.default_filter_spec();
            filters.max_age_days = *days;
            filters.include_long = *include_long;
            let effective_lang = search_lang
                .as_deref()
                .map_or_else(|| pack.default_lang.to_ascii_lowercase(), str::to_owned);
            let params = ScanParams::for_pack_with_mode(&pack, *mode, &filters, &effective_lang);
            let cache_pack_key = params.pack_scan_cache_key(&pack, *mode, &effective_lang);
            let base_cache_key = if effective_lang.eq_ignore_ascii_case("en") {
                pack.id.clone()
            } else {
                format!("{}:{effective_lang}", pack.id)
            };
            let cache_ttl_secs = params.pack_scan_cache_ttl_secs();
            let now_unix = Utc::now().timestamp();

            let exact_cached = if inv.global.refresh {
                None
            } else {
                let ttl = if inv.global.offline {
                    i64::MAX
                } else {
                    cache_ttl_secs
                };
                load_cached_pack_outliers_at(&conn, &cache_pack_key, now_unix, ttl).map_err(
                    |e| CliError::Runtime(format!("SQLite pack cache lookup failed: {e}")),
                )?
            };

            let (mut result_arcs, from_cache, data_source, quota_units_spent) = if let Some(
                cached,
            ) = exact_cached
            {
                let filtered = apply_local_filters(&cached, &filters);
                let src = if inv.global.offline {
                    "cache_offline"
                } else {
                    "cache"
                };
                (filtered, true, src.to_owned(), 0_u32)
            } else if inv.global.offline {
                // Offline fallback: inspect base pack snapshot or saved_outliers matching this pack/query.
                let mut fallback_pool: Vec<Arc<VideoOutlier>> =
                    load_cached_pack_outliers_at(&conn, &base_cache_key, now_unix, i64::MAX)
                        .map_err(|e| {
                            CliError::Runtime(format!("SQLite base cache lookup failed: {e}"))
                        })?
                        .unwrap_or_default();

                if fallback_pool.is_empty() {
                    let needle = target.to_ascii_lowercase();
                    let all_cached = list_all_cached_outliers(&conn).map_err(|e| {
                        CliError::Runtime(format!("SQLite cached outliers lookup failed: {e}"))
                    })?;
                    fallback_pool = all_cached
                        .into_iter()
                        .filter(|v| {
                            if target_kind == "pack" {
                                v.pack_id.eq_ignore_ascii_case(&pack.id)
                            } else {
                                v.pack_id.eq_ignore_ascii_case(&pack.id)
                                    || v.matched_query.to_ascii_lowercase().contains(&needle)
                                    || v.title.to_ascii_lowercase().contains(&needle)
                                    || v.channel_title.to_ascii_lowercase().contains(&needle)
                            }
                        })
                        .collect();
                }

                if fallback_pool.is_empty() {
                    return Err(CliError::Runtime(format!(
                        "no cached scan results found for '{target}' in local SQLite (running in --offline mode). Re-run without --offline to fetch."
                    )));
                }

                let filtered = apply_local_filters(&fallback_pool, &filters);
                (filtered, true, "cache_offline".to_owned(), 0_u32)
            } else {
                let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
                        CliError::Runtime(format!(
                            "YouTube API Key required to scan '{target}': {e} (configure in Outspike Settings or set OUTSPIKE_YOUTUBE_API_KEY)"
                        ))
                    })?;
                let agent = build_proxied_agent(&env.proxy_setting)
                    .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
                let effective_pack = effective_pack_for_mode(&pack, *mode);
                let ttl = if inv.global.refresh {
                    0
                } else {
                    cache_ttl_secs
                };
                let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);
                let (scanned, spends) = run_four_stage_funnel_with_params(
                    &agent,
                    &api_key,
                    &effective_pack,
                    &params,
                    &mut sqlite_cache,
                )
                .map_err(|e| CliError::Runtime(format!("scan failed for '{target}': {e}")))?;

                commit_scan_results(&conn, &cache_pack_key, &scanned, &spends).map_err(|e| {
                    CliError::Runtime(format!("failed to persist scan results: {e}"))
                })?;
                let spent_units: u32 = spends.iter().map(|s| s.units).sum();
                let mut sorted = scanned;
                sort_outliers(&mut sorted, filters.sort_by);
                let src = if inv.global.refresh {
                    "live_refresh"
                } else {
                    "live_api"
                };
                (sorted, false, src.to_owned(), spent_units)
            };

            result_arcs.truncate(*limit);
            let videos: Vec<VideoOutlier> = result_arcs.into_iter().map(|a| (*a).clone()).collect();
            let report = ScanDiscoveryReport {
                platform: PLATFORM_YOUTUBE.to_owned(),
                target_input: target.clone(),
                target_kind,
                pack_id: pack.id.clone(),
                pack_name: pack.display_name(env.locale).to_owned(),
                mode: *mode,
                days: *days,
                search_order: params.search_order,
                include_long: params.include_long,
                sort_by: filters.sort_by,
                from_cache,
                data_source,
                quota_units_spent,
                video_count: videos.len(),
                videos,
                generated_at_unix: now_unix,
            };
            write_formatted(&report, inv.global.format, stdout, |r| {
                render_scan_discovery_markdown(r, env.locale)
            })
        }
        CliCommand::Dossier {
            targets,
            include_comments,
            include_transcript,
            include_forensics,
            include_sponsorblock,
        } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let mut video_ids = Vec::with_capacity(targets.len());
            for raw in targets {
                let vid = parse_video_id_arg(raw)?;
                if !video_ids.contains(&vid) {
                    video_ids.push(vid);
                }
            }
            if video_ids.len() < MIN_DOSSIER_VIDEOS || video_ids.len() > MAX_DOSSIER_VIDEOS {
                return Err(CliError::Usage(format!(
                    "`dossier` requires {MIN_DOSSIER_VIDEOS} to {MAX_DOSSIER_VIDEOS} distinct video IDs (got {})",
                    video_ids.len()
                )));
            }

            let mut inputs = Vec::with_capacity(video_ids.len());
            for vid in &video_ids {
                let report = resolve_video_inspect_report(
                    &env,
                    &inv.global,
                    vid,
                    &InspectOptions {
                        include_comments: *include_comments,
                        include_transcript: *include_transcript,
                        include_forensics: *include_forensics,
                        include_sponsorblock: *include_sponsorblock,
                        fetch_missing_enrichment: !inv.global.offline,
                    },
                    stderr,
                )?;
                let mats = if report.hot_comments.is_empty() && report.transcript.is_empty() {
                    None
                } else {
                    Some(TeardownMaterials {
                        video_id: report.video.video_id.clone(),
                        comments: report.hot_comments,
                        transcript: report.transcript,
                        fetched_at_unix: report.generated_at_unix,
                    })
                };
                let forensics = Some(outspike_core::retention::VideoForensicsExt {
                    video_id: report.video.video_id.clone(),
                    chapters: report.chapters,
                    comment_insights: report.comment_insights,
                    heatmap: report.heatmap,
                    storyboard: report.storyboard,
                    sponsor_segments: report.sponsor_segments,
                    pacing: report.pacing,
                    production_hints: report.production_hints,
                    fetched_at_unix: report.generated_at_unix,
                });
                inputs.push(SourceDossierInput {
                    outlier: report.video,
                    materials: mats,
                    forensics,
                    study_note: report.study_note,
                });
            }

            let dossier = build_source_dossier(&inputs, Utc::now().timestamp())
                .map_err(|e| CliError::Runtime(e.to_string()))?;

            match inv.global.format {
                OutputFormat::Json => {
                    let json = serialize_source_dossier_json(&dossier)
                        .map_err(|e| CliError::Runtime(e.to_string()))?;
                    write!(stdout, "{json}")
                        .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
                    Ok(())
                }
                OutputFormat::Markdown => {
                    let md = render_source_dossier_markdown(&dossier, env.locale);
                    write!(stdout, "{md}")
                        .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
                    Ok(())
                }
            }
        }
        CliCommand::Inspect {
            target,
            include_comments,
            include_transcript,
            include_forensics,
            include_sponsorblock,
        } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let video_id = parse_video_id_arg(target)?;
            let report = resolve_video_inspect_report(
                &env,
                &inv.global,
                &video_id,
                &InspectOptions {
                    include_comments: *include_comments,
                    include_transcript: *include_transcript,
                    include_forensics: *include_forensics,
                    include_sponsorblock: *include_sponsorblock,
                    fetch_missing_enrichment: true,
                },
                stderr,
            )?;
            write_formatted(&report, inv.global.format, stdout, |r| {
                render_video_inspect_markdown(r, env.locale)
            })
        }
        CliCommand::Blueprint {
            target,
            include_comments,
            include_transcript,
            include_forensics,
            include_sponsorblock,
        } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let video_id = parse_video_id_arg(target)?;
            let report = resolve_video_inspect_report(
                &env,
                &inv.global,
                &video_id,
                &InspectOptions {
                    include_comments: *include_comments,
                    include_transcript: *include_transcript,
                    include_forensics: *include_forensics,
                    include_sponsorblock: *include_sponsorblock,
                    fetch_missing_enrichment: true,
                },
                stderr,
            )?;
            let blueprint = build_story_blueprint(&report, env.locale);
            write_formatted(&blueprint, inv.global.format, stdout, |bp| {
                render_story_blueprint_markdown(bp, env.locale)
            })
        }
        CliCommand::Channel { target } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let channel_ref = parse_channel_ref_arg(target)?;
            let lookup_key = match &channel_ref {
                ChannelLookupRef::Handle(h) | ChannelLookupRef::Id(h) => h.as_str(),
            };
            let conn = open_db(&env.paths.sqlite_db_path())
                .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

            let existing_cached = find_channel_dna_profile_by_handle_or_id(&conn, lookup_key)
                .map_err(|e| CliError::Runtime(format!("SQLite channel lookup failed: {e}")))?;

            let (profile, from_cache) = if !inv.global.refresh
                && let Some(found) = existing_cached
            {
                (found, true)
            } else {
                if inv.global.offline {
                    return Err(CliError::Runtime(format!(
                        "channel '{lookup_key}' is not cached in local SQLite (running in --offline mode). Re-run without --offline to fetch."
                    )));
                }
                let preserve_self = existing_cached.as_ref().is_some_and(|p| p.is_self_channel);
                let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
                    CliError::Runtime(format!(
                        "YouTube API Key required to fetch channel '{lookup_key}': {e}"
                    ))
                })?;
                let agent = build_proxied_agent(&env.proxy_setting)
                    .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
                let mut sqlite_cache = SqliteApiCache::new(&conn);
                let mut noop_cache = NoopApiCache;
                let cache_ref: &mut dyn ApiCacheStore = if inv.global.refresh {
                    &mut noop_cache
                } else {
                    &mut sqlite_cache
                };
                let (fetched, spends) = fetch_channel_dna_profile(
                    &agent,
                    &api_key,
                    &channel_ref,
                    preserve_self,
                    cache_ref,
                )
                .map_err(|e| {
                    CliError::Runtime(format!("failed to analyze channel '{lookup_key}': {e}"))
                })?;
                upsert_channel_dna_profile(&conn, &fetched).map_err(|e| {
                    CliError::Runtime(format!("failed to cache channel DNA profile: {e}"))
                })?;
                for spend in &spends {
                    let dt =
                        DateTime::from_timestamp(spend.created_at_unix, 0).unwrap_or_else(Utc::now);
                    let _ = record_quota_spend_at(&conn, &spend.endpoint, spend.units, dt);
                }
                (fetched, false)
            };

            let self_comparison = get_self_channel_dna_profile(&conn)
                .ok()
                .flatten()
                .filter(|self_prof| self_prof.channel_id != profile.channel_id)
                .map(|self_prof| compare_against_self_channel(&profile, &self_prof));

            let report = ChannelLabReport {
                platform: PLATFORM_YOUTUBE.to_owned(),
                from_cache,
                profile,
                self_comparison,
                generated_at_unix: Utc::now().timestamp(),
            };
            write_formatted(&report, inv.global.format, stdout, |r| {
                render_channel_dna_markdown(r, env.locale)
            })
        }
        CliCommand::Compare {
            targets,
            as_ai_prompt,
            target_niche,
        } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let mut video_ids = Vec::with_capacity(targets.len());
            for raw in targets {
                let vid = parse_video_id_arg(raw)?;
                if !video_ids.contains(&vid) {
                    video_ids.push(vid);
                }
            }
            if video_ids.len() < MIN_COMPARE_VIDEOS || video_ids.len() > MAX_COMPARE_VIDEOS {
                return Err(CliError::Usage(format!(
                    "`compare` requires {MIN_COMPARE_VIDEOS} to {MAX_COMPARE_VIDEOS} distinct video IDs (got {})",
                    video_ids.len()
                )));
            }

            let mut inputs = Vec::with_capacity(video_ids.len());
            for vid in &video_ids {
                let report = resolve_video_inspect_report(
                    &env,
                    &inv.global,
                    vid,
                    &InspectOptions {
                        include_comments: inv.global.refresh,
                        include_transcript: inv.global.refresh,
                        include_forensics: inv.global.refresh,
                        include_sponsorblock: false,
                        fetch_missing_enrichment: inv.global.refresh,
                    },
                    stderr,
                )?;
                let mats = if report.hot_comments.is_empty() && report.transcript.is_empty() {
                    None
                } else {
                    Some(TeardownMaterials {
                        video_id: report.video.video_id.clone(),
                        comments: report.hot_comments,
                        transcript: report.transcript,
                        fetched_at_unix: report.generated_at_unix,
                    })
                };
                let forensics = Some(outspike_core::retention::VideoForensicsExt {
                    video_id: report.video.video_id.clone(),
                    chapters: report.chapters,
                    comment_insights: report.comment_insights,
                    heatmap: report.heatmap,
                    storyboard: report.storyboard,
                    sponsor_segments: report.sponsor_segments,
                    pacing: report.pacing,
                    production_hints: report.production_hints,
                    fetched_at_unix: report.generated_at_unix,
                });
                inputs.push(CompareVideoInput {
                    outlier: report.video,
                    materials: mats,
                    forensics,
                    study_note: report.study_note,
                });
            }

            let brief = build_topic_comparison_brief(&inputs, env.locale, Utc::now().timestamp())
                .map_err(|e| CliError::Runtime(e.to_string()))?;

            if *as_ai_prompt {
                let prompt =
                    build_comparison_ai_prompt(&brief, target_niche.as_deref(), env.locale);
                write!(stdout, "{prompt}")
                    .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
                return Ok(());
            }

            match inv.global.format {
                OutputFormat::Json => {
                    let json = serialize_comparison_brief_json(&brief)
                        .map_err(|e| CliError::Runtime(e.to_string()))?;
                    write!(stdout, "{json}")
                        .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
                    Ok(())
                }
                OutputFormat::Markdown => {
                    let md = render_comparison_brief_markdown(&brief, env.locale);
                    write!(stdout, "{md}")
                        .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
                    Ok(())
                }
            }
        }
        CliCommand::AtomsSearch {
            kind,
            tag,
            status,
            query,
            limit,
        } => {
            let env = RuntimeEnv::resolve(&inv.global)?;
            let conn = open_db(&env.paths.sqlite_db_path())
                .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

            let scope = match kind.as_deref() {
                Some(raw) => {
                    AtomSearchScope::parse(raw).map_err(|e| CliError::Usage(e.to_string()))?
                }
                None => AtomSearchScope::All,
            };

            let (atoms, study_notes) = match scope {
                AtomSearchScope::All => {
                    let notes = search_video_study_notes(
                        &conn,
                        *status,
                        tag.as_deref(),
                        query.as_deref(),
                        *limit,
                    )
                    .map_err(|e| CliError::Runtime(format!("study note search failed: {e}")))?;
                    // If user filtered explicitly by workflow --status without --kind, focus on study notes.
                    let atoms = if status.is_some() {
                        Vec::new()
                    } else {
                        search_swipe_atoms(&conn, None, tag.as_deref(), query.as_deref(), *limit)
                            .map_err(|e| {
                                CliError::Runtime(format!("swipe_atoms search failed: {e}"))
                            })?
                    };
                    (atoms, notes)
                }
                AtomSearchScope::NotesOnly => {
                    let notes = search_video_study_notes(
                        &conn,
                        *status,
                        tag.as_deref(),
                        query.as_deref(),
                        *limit,
                    )
                    .map_err(|e| CliError::Runtime(format!("study note search failed: {e}")))?;
                    (Vec::new(), notes)
                }
                AtomSearchScope::AtomKind(atom_kind) => {
                    let atoms = search_swipe_atoms(
                        &conn,
                        Some(atom_kind),
                        tag.as_deref(),
                        query.as_deref(),
                        *limit,
                    )
                    .map_err(|e| CliError::Runtime(format!("swipe_atoms search failed: {e}")))?;
                    (atoms, Vec::new())
                }
            };

            let report = AtomSearchReport {
                platform: PLATFORM_YOUTUBE.to_owned(),
                filters: AtomSearchFilters {
                    kind: kind.clone(),
                    tag: tag.clone(),
                    status: *status,
                    query: query.clone(),
                    limit: *limit,
                },
                total_matches: atoms.len() + study_notes.len(),
                atoms,
                study_notes,
                generated_at_unix: Utc::now().timestamp(),
            };

            write_formatted(&report, inv.global.format, stdout, |r| {
                render_atom_search_markdown(r, env.locale)
            })
        }
    }
}

fn write_formatted<T, WOut, F>(
    payload: &T,
    format: OutputFormat,
    stdout: &mut WOut,
    render_md: F,
) -> Result<(), CliError>
where
    T: serde::Serialize,
    WOut: Write,
    F: FnOnce(&T) -> String,
{
    match format {
        OutputFormat::Json => {
            let mut body = serde_json::to_string_pretty(payload)
                .map_err(|e| CliError::Runtime(format!("JSON serialization failed: {e}")))?;
            body.push('\n');
            write!(stdout, "{body}")
                .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
            Ok(())
        }
        OutputFormat::Markdown => {
            let md = render_md(payload);
            write!(stdout, "{md}")
                .map_err(|e| CliError::Runtime(format!("stdout write failed: {e}")))?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
