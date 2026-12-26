//! Zero-GPUI, zero-Tokio headless CLI engine for Outspike (Stage 2 Step 2.3 + Stage 4 Step 4.3).
//!
//! Shares the exact same local SQLite WAL database (`OUTSPIKE_CONFIG_DIR` aware),
//! `settings.json` proxy preferences, and encrypted API key vault as the desktop workbench.
//! Writes clean JSON or Markdown exclusively to `stdout`, routes diagnostics/errors to `stderr`,
//! and returns `std::process::ExitCode` without ever calling `std::process::exit`.

mod args;
mod discovery;
mod forensics;
mod output;
#[cfg(test)]
mod tests;

pub use args::{parse_args, parse_channel_ref_arg, parse_video_id_arg};

use discovery::{
    AtomsSearchParams, ScanCommandParams, WatchlistHotParams, run_atoms_search, run_scan,
    run_watchlist_hot,
};
use forensics::{
    CompareParams, InspectOptions, run_blueprint, run_channel, run_compare, run_dossier,
    run_inspect,
};
use output::{write_help, write_version};
use outspike_core::{
    i18n::Locale,
    models::{RadarMode, SortBy, StudyWorkflowStatus, WatchlistDurationMode},
};
use outspike_storage::{paths::AppPaths, settings::load_settings_from};
use std::{
    ffi::OsStr,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

const EXIT_USAGE: u8 = 2;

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

fn execute_invocation<WOut: Write, WErr: Write>(
    inv: &ParsedInvocation,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    match &inv.command {
        CliCommand::Help => write_help(stdout),
        CliCommand::Version => write_version(stdout),
        CliCommand::WatchlistHot {
            days,
            group,
            duration,
            sort,
            rss_fast,
            limit,
        } => run_watchlist_hot(
            &inv.global,
            &WatchlistHotParams {
                days: *days,
                group: group.as_deref(),
                duration: *duration,
                sort: *sort,
                rss_fast: *rss_fast,
                limit: *limit,
            },
            stdout,
            stderr,
        ),
        CliCommand::Scan {
            target,
            days,
            mode,
            search_lang,
            include_long,
            limit,
        } => run_scan(
            &inv.global,
            &ScanCommandParams {
                target,
                days: *days,
                mode: *mode,
                search_lang: search_lang.as_deref(),
                include_long: *include_long,
                limit: *limit,
            },
            stdout,
        ),
        CliCommand::Dossier {
            targets,
            include_comments,
            include_transcript,
            include_forensics,
            include_sponsorblock,
        } => run_dossier(
            &inv.global,
            targets,
            &InspectOptions {
                include_comments: *include_comments,
                include_transcript: *include_transcript,
                include_forensics: *include_forensics,
                include_sponsorblock: *include_sponsorblock,
                fetch_missing_enrichment: !inv.global.offline,
            },
            stdout,
            stderr,
        ),
        CliCommand::Inspect {
            target,
            include_comments,
            include_transcript,
            include_forensics,
            include_sponsorblock,
        } => run_inspect(
            &inv.global,
            target,
            &InspectOptions {
                include_comments: *include_comments,
                include_transcript: *include_transcript,
                include_forensics: *include_forensics,
                include_sponsorblock: *include_sponsorblock,
                fetch_missing_enrichment: true,
            },
            stdout,
            stderr,
        ),
        CliCommand::Blueprint {
            target,
            include_comments,
            include_transcript,
            include_forensics,
            include_sponsorblock,
        } => run_blueprint(
            &inv.global,
            target,
            &InspectOptions {
                include_comments: *include_comments,
                include_transcript: *include_transcript,
                include_forensics: *include_forensics,
                include_sponsorblock: *include_sponsorblock,
                fetch_missing_enrichment: true,
            },
            stdout,
            stderr,
        ),
        CliCommand::Channel { target } => run_channel(&inv.global, target, stdout, stderr),
        CliCommand::Compare {
            targets,
            as_ai_prompt,
            target_niche,
        } => run_compare(
            &inv.global,
            &CompareParams {
                targets,
                as_ai_prompt: *as_ai_prompt,
                target_niche: target_niche.as_deref(),
            },
            stdout,
            stderr,
        ),
        CliCommand::AtomsSearch {
            kind,
            tag,
            status,
            query,
            limit,
        } => run_atoms_search(
            &inv.global,
            &AtomsSearchParams {
                kind: kind.as_deref(),
                tag: tag.as_deref(),
                status: *status,
                query: query.as_deref(),
                limit: *limit,
            },
            stdout,
        ),
    }
}
