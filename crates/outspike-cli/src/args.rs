//! CLI flag parsing, subcommand grammar validation, and YouTube target normalizers.

use super::{CliCommand, CliError, GlobalOptions, OutputFormat, ParsedInvocation};
use outspike_core::{
    briefing::{AtomSearchScope, MAX_COMPARE_VIDEOS, MIN_COMPARE_VIDEOS},
    dossier::{MAX_DOSSIER_VIDEOS, MIN_DOSSIER_VIDEOS},
    i18n::Locale,
    models::{RadarMode, SortBy, StudyWorkflowStatus, WatchlistDurationMode},
    youtube_api::{ChannelLookupRef, QuickSearchTarget, parse_quick_search_target},
};
use std::path::PathBuf;

const DEFAULT_ATOM_SEARCH_LIMIT: usize = 50;
const DEFAULT_DISCOVERY_LIMIT: usize = 50;
const ALLOWED_WATCHLIST_WINDOW_DAYS: [u32; 4] = [1, 5, 7, 30];
const ALLOWED_SCAN_WINDOW_DAYS: [u32; 8] = [1, 5, 7, 14, 30, 90, 180, 365];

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
            let Some(loc) = Locale::parse_cli_lang(&val) else {
                return Err(CliError::Usage(format!(
                    "unsupported --lang '{val}'; expected one of: en, zh-CN (zh), zh-TW, ja, ko"
                )));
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
            let mut end_of_flags = false;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if !end_of_flags {
                    if tok == "--" {
                        end_of_flags = true;
                        idx += 1;
                        continue;
                    }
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
                                "1, 5, 7, 14, 30, 90, 180, 365",
                            )?);
                            idx += 1;
                            continue;
                        }
                        "--mode" => {
                            let val = next_flag_value(args, &mut idx, "--mode")?;
                            mode = parse_radar_mode_flag(&val)?;
                            idx += 1;
                            continue;
                        }
                        "--include-long" => {
                            include_long = true;
                            idx += 1;
                            continue;
                        }
                        "--search-lang" => {
                            let val = next_flag_value(args, &mut idx, "--search-lang")?;
                            if val.trim().is_empty() {
                                return Err(CliError::Usage(
                                    "--search-lang cannot be empty".to_owned(),
                                ));
                            }
                            search_lang = Some(val.trim().to_ascii_lowercase());
                            idx += 1;
                            continue;
                        }
                        "--limit" => {
                            let val = next_flag_value(args, &mut idx, "--limit")?;
                            limit = parse_positive_limit(&val)?;
                            idx += 1;
                            continue;
                        }
                        other if other.starts_with('-') => {
                            return Err(CliError::Usage(format!(
                                "unknown flag '{other}' for `scan`"
                            )));
                        }
                        _ => {}
                    }
                }

                if target.is_some() {
                    return Err(CliError::Usage(format!(
                        "unexpected extra argument '{tok}' for `scan` (quote multi-word queries)"
                    )));
                }
                if tok.trim().is_empty() {
                    return Err(CliError::Usage(
                        "`scan` <query-or-pack> cannot be empty".to_owned(),
                    ));
                }
                target = Some(tok.trim().to_owned());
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
            let mut end_of_flags = false;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if !end_of_flags {
                    if tok == "--" {
                        end_of_flags = true;
                        idx += 1;
                        continue;
                    }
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
                        "--no-comments" => {
                            include_comments = false;
                            idx += 1;
                            continue;
                        }
                        "--no-transcript" => {
                            include_transcript = false;
                            idx += 1;
                            continue;
                        }
                        "--no-forensics" => {
                            include_forensics = false;
                            idx += 1;
                            continue;
                        }
                        "--no-sponsorblock" => {
                            include_sponsorblock = false;
                            idx += 1;
                            continue;
                        }
                        other if other.starts_with('-') && !is_bare_hyphen_video_id(other) => {
                            return Err(CliError::Usage(format!(
                                "unknown flag '{other}' for `dossier`"
                            )));
                        }
                        _ => {}
                    }
                }
                targets.push(tok.to_owned());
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
            let mut end_of_flags = false;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if !end_of_flags {
                    if tok == "--" {
                        end_of_flags = true;
                        idx += 1;
                        continue;
                    }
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
                        "--no-comments" => {
                            include_comments = false;
                            idx += 1;
                            continue;
                        }
                        "--no-transcript" => {
                            include_transcript = false;
                            idx += 1;
                            continue;
                        }
                        "--no-forensics" => {
                            include_forensics = false;
                            idx += 1;
                            continue;
                        }
                        "--no-sponsorblock" => {
                            include_sponsorblock = false;
                            idx += 1;
                            continue;
                        }
                        other if other.starts_with('-') && !is_bare_hyphen_video_id(other) => {
                            return Err(CliError::Usage(format!(
                                "unknown flag '{other}' for `{subcmd}`"
                            )));
                        }
                        _ => {}
                    }
                }
                if target.is_some() {
                    return Err(CliError::Usage(format!(
                        "unexpected extra argument '{tok}' for `{subcmd}`"
                    )));
                }
                target = Some(tok.to_owned());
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
            let mut end_of_flags = false;
            while idx < args.len() {
                let tok = args[idx].as_str();
                if !end_of_flags {
                    if tok == "--" {
                        end_of_flags = true;
                        idx += 1;
                        continue;
                    }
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
            let mut explicit_json = args.iter().take(idx).any(|a| a == "--json");
            let mut target_niche: Option<String> = None;
            let mut end_of_flags = false;
            while idx < args.len() {
                let tok = args[idx].as_str();
                if !end_of_flags {
                    if tok == "--" {
                        end_of_flags = true;
                        idx += 1;
                        continue;
                    }
                    if matches!(tok, "-h" | "--help") {
                        return Ok(ParsedInvocation {
                            global,
                            command: CliCommand::Help,
                        });
                    }
                    if tok == "--json" {
                        explicit_json = true;
                    }
                    if try_consume_global_flag(args, &mut idx, &mut global)? {
                        idx += 1;
                        continue;
                    }
                    match tok {
                        "--prompt" => {
                            as_ai_prompt = true;
                            global.format = OutputFormat::Markdown;
                            idx += 1;
                            continue;
                        }
                        "--niche" => {
                            let val = next_flag_value(args, &mut idx, "--niche")?;
                            target_niche = Some(val);
                            idx += 1;
                            continue;
                        }
                        other if other.starts_with('-') && !is_bare_hyphen_video_id(other) => {
                            return Err(CliError::Usage(format!(
                                "unknown flag '{other}' for `compare`"
                            )));
                        }
                        _ => {}
                    }
                }
                targets.push(tok.to_owned());
                idx += 1;
            }
            if as_ai_prompt && explicit_json {
                return Err(CliError::Usage(
                    "--prompt and --json cannot be combined on `compare` (AI prompt output is Markdown)"
                        .to_owned(),
                ));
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
            let mut end_of_flags = false;

            while idx < args.len() {
                let tok = args[idx].as_str();
                if !end_of_flags {
                    if tok == "--" {
                        end_of_flags = true;
                        idx += 1;
                        continue;
                    }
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
                            let _ = AtomSearchScope::parse(&val)
                                .map_err(|e| CliError::Usage(e.to_string()))?;
                            kind = Some(val);
                            idx += 1;
                            continue;
                        }
                        "--tag" => {
                            let val = next_flag_value(args, &mut idx, "--tag")?;
                            tag = Some(val);
                            idx += 1;
                            continue;
                        }
                        "--status" => {
                            let val = next_flag_value(args, &mut idx, "--status")?;
                            status = Some(parse_status_flag(&val)?);
                            idx += 1;
                            continue;
                        }
                        "--query" | "-q" => {
                            let val = next_flag_value(args, &mut idx, tok)?;
                            query = Some(val);
                            idx += 1;
                            continue;
                        }
                        "--limit" => {
                            let val = next_flag_value(args, &mut idx, "--limit")?;
                            let parsed_limit = val.trim().parse::<usize>().map_err(|_| {
                                CliError::Usage(format!(
                                    "invalid --limit '{val}'; expected integer"
                                ))
                            })?;
                            if parsed_limit == 0 {
                                return Err(CliError::Usage("--limit must be >= 1".to_owned()));
                            }
                            limit = parsed_limit;
                            idx += 1;
                            continue;
                        }
                        other if other.starts_with('-') => {
                            return Err(CliError::Usage(format!(
                                "unknown flag '{other}' for `atoms search`"
                            )));
                        }
                        _ => {}
                    }
                }
                if query.is_none() {
                    query = Some(tok.to_owned());
                } else {
                    return Err(CliError::Usage(format!(
                        "unexpected extra argument '{tok}' for `atoms search`"
                    )));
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

fn is_bare_hyphen_video_id(token: &str) -> bool {
    !token.starts_with("--") && is_valid_video_id(token)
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
