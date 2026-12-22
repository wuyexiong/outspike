//! Zero-GPUI, zero-Tokio headless CLI engine for Outspike (Stage 2 / Step 2.3).
//!
//! Shares the exact same local SQLite WAL database (`OUTSPIKE_CONFIG_DIR` aware),
//! `settings.json` proxy preferences, and encrypted API key vault as the desktop workbench.
//! Writes clean JSON or Markdown exclusively to `stdout`, routes diagnostics/errors to `stderr`,
//! and returns `std::process::ExitCode` without ever calling `std::process::exit`.

use chrono::{DateTime, Utc};
use outspike_core::{
    briefing::{
        AtomSearchFilters, AtomSearchReport, AtomSearchScope, ChannelLabReport, CompareVideoInput,
        InspectDataSources, MAX_COMPARE_VIDEOS, MIN_COMPARE_VIDEOS, VideoInspectReport,
        build_comparison_ai_prompt, build_story_blueprint, build_topic_comparison_brief,
        build_video_inspect_report, render_atom_search_markdown, render_channel_dna_markdown,
        render_comparison_brief_markdown, render_story_blueprint_markdown,
        render_video_inspect_markdown, serialize_comparison_brief_json,
    },
    creator_lab::compare_against_self_channel,
    i18n::Locale,
    models::{PLATFORM_YOUTUBE, StudyWorkflowStatus, TeardownMaterials},
    retention::{
        YOUTUBE_WATCH_BASE, build_video_forensics_ext, extract_watch_page_signals_from_html,
        fetch_sponsor_segments, fetch_watch_page_html_from_base,
    },
    transcript::fetch_video_transcript_with_watch_html,
    youtube_api::{
        ApiCacheStore, ChannelLookupRef, NoopApiCache, QuickSearchTarget, YouTubeApiClient,
        build_proxied_agent, fetch_channel_dna_profile, inspect_single_video,
        parse_quick_search_target,
    },
};
use outspike_storage::{
    db::{
        SqliteApiCache, find_channel_dna_profile_by_handle_or_id, get_cached_outlier_by_id,
        get_self_channel_dna_profile, get_video_forensics_ext, get_video_study_note,
        load_cached_teardown_record, open_db, record_quota_spend_at, save_cached_outlier,
        save_hot_comments, save_transcript, search_swipe_atoms, search_video_study_notes,
        upsert_channel_dna_profile, upsert_video_forensics_ext,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    settings::load_settings_from,
};
use std::{
    ffi::OsStr,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

const EXIT_USAGE: u8 = 2;
const DEFAULT_ATOM_SEARCH_LIMIT: usize = 50;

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
  inspect / blueprint:\n\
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
                "unknown command '{unknown}'; expected one of: inspect, channel, compare, blueprint, atoms"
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
}
