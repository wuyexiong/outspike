//! Clean `stdout` emitters for CLI help/version text, UTF-8 JSON envelopes, and Markdown reports.

use super::{CliError, OutputFormat};
use outspike_core::{
    briefing::{
        AtomSearchReport, ChannelLabReport, ScanDiscoveryReport, StoryBlueprint,
        TopicComparisonBrief, VideoInspectReport, WatchlistHotReport, build_comparison_ai_prompt,
        render_atom_search_markdown, render_channel_dna_markdown, render_comparison_brief_markdown,
        render_scan_discovery_markdown, render_story_blueprint_markdown,
        render_video_inspect_markdown, render_watchlist_hot_markdown,
        serialize_comparison_brief_json,
    },
    dossier::{SourceDossier, render_source_dossier_markdown, serialize_source_dossier_json},
    i18n::Locale,
};
use std::io::Write;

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
  --lang <en|zh-CN|zh-TW|ja|ko>         Override Markdown / blueprint language (default: settings.json)\n\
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

fn write_raw<WOut: Write>(stdout: &mut WOut, content: &str) -> Result<(), CliError> {
    match stdout
        .write_all(content.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(CliError::Runtime(format!("stdout write failed: {err}"))),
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
            write_raw(stdout, &body)
        }
        OutputFormat::Markdown => {
            let md = render_md(payload);
            write_raw(stdout, &md)
        }
    }
}

pub(super) fn write_help<WOut: Write>(stdout: &mut WOut) -> Result<(), CliError> {
    write_raw(stdout, help_text())
}

pub(super) fn write_version<WOut: Write>(stdout: &mut WOut) -> Result<(), CliError> {
    let line = format!("outspike-cli {}\n", env!("CARGO_PKG_VERSION"));
    write_raw(stdout, &line)
}

pub(super) fn write_watchlist_hot<WOut: Write>(
    report: &WatchlistHotReport,
    format: OutputFormat,
    locale: Locale,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    write_formatted(report, format, stdout, |r| {
        render_watchlist_hot_markdown(r, locale)
    })
}

pub(super) fn write_scan_discovery<WOut: Write>(
    report: &ScanDiscoveryReport,
    format: OutputFormat,
    locale: Locale,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    write_formatted(report, format, stdout, |r| {
        render_scan_discovery_markdown(r, locale)
    })
}

pub(super) fn write_source_dossier<WOut: Write>(
    dossier: &SourceDossier,
    format: OutputFormat,
    locale: Locale,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    match format {
        OutputFormat::Json => {
            let json = serialize_source_dossier_json(dossier)
                .map_err(|e| CliError::Runtime(e.to_string()))?;
            write_raw(stdout, &json)
        }
        OutputFormat::Markdown => {
            let md = render_source_dossier_markdown(dossier, locale);
            write_raw(stdout, &md)
        }
    }
}

pub(super) fn write_video_inspect<WOut: Write>(
    report: &VideoInspectReport,
    format: OutputFormat,
    locale: Locale,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    write_formatted(report, format, stdout, |r| {
        render_video_inspect_markdown(r, locale)
    })
}

pub(super) fn write_story_blueprint<WOut: Write>(
    blueprint: &StoryBlueprint,
    format: OutputFormat,
    locale: Locale,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    write_formatted(blueprint, format, stdout, |bp| {
        render_story_blueprint_markdown(bp, locale)
    })
}

pub(super) fn write_channel_lab<WOut: Write>(
    report: &ChannelLabReport,
    format: OutputFormat,
    locale: Locale,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    write_formatted(report, format, stdout, |r| {
        render_channel_dna_markdown(r, locale)
    })
}

pub(super) fn write_comparison_brief<WOut: Write>(
    brief: &TopicComparisonBrief,
    format: OutputFormat,
    locale: Locale,
    as_ai_prompt: bool,
    target_niche: Option<&str>,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    if as_ai_prompt {
        let prompt = build_comparison_ai_prompt(brief, target_niche, locale);
        return write_raw(stdout, &prompt);
    }

    match format {
        OutputFormat::Json => {
            let json = serialize_comparison_brief_json(brief)
                .map_err(|e| CliError::Runtime(e.to_string()))?;
            write_raw(stdout, &json)
        }
        OutputFormat::Markdown => {
            let md = render_comparison_brief_markdown(brief, locale);
            write_raw(stdout, &md)
        }
    }
}

pub(super) fn write_atom_search<WOut: Write>(
    report: &AtomSearchReport,
    format: OutputFormat,
    locale: Locale,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    write_formatted(report, format, stdout, |r| {
        render_atom_search_markdown(r, locale)
    })
}
