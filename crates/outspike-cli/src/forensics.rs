//! Forensic video teardown, Creator Lab DNA, comparison brief, StoryBlueprint, and Source Dossier executors.

use super::{
    CliError, GlobalOptions, RuntimeEnv,
    output::{
        write_channel_lab, write_comparison_brief, write_source_dossier, write_story_blueprint,
        write_video_inspect,
    },
    parse_channel_ref_arg, parse_video_id_arg,
};
use chrono::Utc;
use outspike_core::{
    CoreError,
    briefing::{
        ChannelLabReport, CompareVideoInput, InspectDataSources, MAX_COMPARE_VIDEOS,
        MIN_COMPARE_VIDEOS, VideoInspectReport, build_story_blueprint,
        build_topic_comparison_brief, build_video_inspect_report,
    },
    creator_lab::compare_against_self_channel,
    dossier::{MAX_DOSSIER_VIDEOS, MIN_DOSSIER_VIDEOS, SourceDossierInput, build_source_dossier},
    models::{PLATFORM_YOUTUBE, TeardownMaterials},
    retention::{
        VideoForensicsExt, YOUTUBE_WATCH_BASE, build_video_forensics_ext,
        extract_watch_page_signals_from_html, fetch_sponsor_segments,
        fetch_watch_page_html_from_base,
    },
    transcript::fetch_video_transcript_with_watch_html,
    youtube_api::{
        ChannelLookupRef, YouTubeApiClient, build_proxied_agent, fetch_channel_dna_profile,
        inspect_single_video,
    },
};
use outspike_storage::{
    db::{
        DEFAULT_CACHE_TTL_SECS, SqliteApiCache, find_channel_dna_profile_by_handle_or_id,
        get_cached_outlier_by_id, get_self_channel_dna_profile, get_video_forensics_ext,
        get_video_study_note, load_cached_teardown_record, open_db, record_quota_spend_entry_at,
        save_cached_outlier, save_hot_comments, save_transcript, upsert_channel_dna_profile,
        upsert_video_forensics_ext,
    },
    secrets::read_youtube_api_key_with_paths,
};
use std::io::Write;

pub(super) struct InspectOptions {
    pub(super) include_comments: bool,
    pub(super) include_transcript: bool,
    pub(super) include_forensics: bool,
    pub(super) include_sponsorblock: bool,
    /// When `false` (used by `compare` without `--refresh`), reuses whatever materials/forensics are already cached in SQLite without spending network requests.
    pub(super) fetch_missing_enrichment: bool,
}

pub(super) struct CompareParams<'a> {
    pub(super) targets: &'a [String],
    pub(super) as_ai_prompt: bool,
    pub(super) target_niche: Option<&'a str>,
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
        let ttl = if global.refresh {
            0
        } else {
            DEFAULT_CACHE_TTL_SECS
        };
        let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);
        let (fetched, spends) = inspect_single_video(&agent, &api_key, video_id, &mut sqlite_cache)
            .map_err(|e| CliError::Runtime(format!("failed to inspect video '{video_id}': {e}")))?;
        save_cached_outlier(&conn, &fetched)
            .map_err(|e| CliError::Runtime(format!("failed to cache outlier '{video_id}': {e}")))?;
        for spend in &spends {
            if let Err(err) = record_quota_spend_entry_at(&conn, spend, Utc::now()) {
                let _ = writeln!(stderr, "note: quota ledger write warning: {err}");
            }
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
                        let preferred_lang = env.locale.preferred_caption_lang();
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
                                if let Err(err) = save_transcript(&conn, video_id, &transcript) {
                                    let _ =
                                        writeln!(stderr, "note: transcript cache warning: {err}");
                                }
                                "live_zero_quota".clone_into(&mut sources.transcript_source);
                            }
                            Err(err) => {
                                if matches!(err, CoreError::TranscriptUnavailable(_))
                                    && captured_watch_html.is_some()
                                {
                                    let _ = save_transcript(&conn, video_id, &[]);
                                }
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
                                    let ttl = if global.refresh {
                                        0
                                    } else {
                                        DEFAULT_CACHE_TTL_SECS
                                    };
                                    let mut sqlite_cache =
                                        SqliteApiCache::new(&conn).with_ttl_secs(ttl);
                                    match client.comment_threads_list(
                                        video_id,
                                        20,
                                        &mut sqlite_cache,
                                    ) {
                                        Ok((fetched_comments, spend_opt)) => {
                                            comments = fetched_comments;
                                            if let Err(err) =
                                                save_hot_comments(&conn, video_id, &comments)
                                            {
                                                let _ = writeln!(
                                                    stderr,
                                                    "note: hot comments cache warning: {err}"
                                                );
                                            }
                                            if let Some(ref sp) = spend_opt
                                                && let Err(err) = record_quota_spend_entry_at(
                                                    &conn,
                                                    sp,
                                                    Utc::now(),
                                                )
                                            {
                                                let _ = writeln!(
                                                    stderr,
                                                    "note: quota ledger write warning: {err}"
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

pub(super) fn run_dossier<WOut: Write, WErr: Write>(
    global: &GlobalOptions,
    targets: &[String],
    opts: &InspectOptions,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global)?;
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
        let report = resolve_video_inspect_report(&env, global, vid, opts, stderr)?;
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
        let forensics = Some(VideoForensicsExt {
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

    write_source_dossier(&dossier, global.format, env.locale, stdout)
}

pub(super) fn run_inspect<WOut: Write, WErr: Write>(
    global: &GlobalOptions,
    target: &str,
    opts: &InspectOptions,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global)?;
    let video_id = parse_video_id_arg(target)?;
    let report = resolve_video_inspect_report(&env, global, &video_id, opts, stderr)?;
    write_video_inspect(&report, global.format, env.locale, stdout)
}

pub(super) fn run_blueprint<WOut: Write, WErr: Write>(
    global: &GlobalOptions,
    target: &str,
    opts: &InspectOptions,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global)?;
    let video_id = parse_video_id_arg(target)?;
    let report = resolve_video_inspect_report(&env, global, &video_id, opts, stderr)?;
    let blueprint = build_story_blueprint(&report, env.locale);
    write_story_blueprint(&blueprint, global.format, env.locale, stdout)
}

pub(super) fn run_channel<WOut: Write, WErr: Write>(
    global: &GlobalOptions,
    target: &str,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global)?;
    let channel_ref = parse_channel_ref_arg(target)?;
    let lookup_key = match &channel_ref {
        ChannelLookupRef::Handle(h) | ChannelLookupRef::Id(h) => h.as_str(),
    };
    let conn = open_db(&env.paths.sqlite_db_path())
        .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

    let existing_cached = find_channel_dna_profile_by_handle_or_id(&conn, lookup_key)
        .map_err(|e| CliError::Runtime(format!("SQLite channel lookup failed: {e}")))?;

    let (profile, from_cache) = if !global.refresh
        && let Some(found) = existing_cached
    {
        (found, true)
    } else {
        if global.offline {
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
        let ttl = if global.refresh {
            0
        } else {
            DEFAULT_CACHE_TTL_SECS
        };
        let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);
        let (fetched, spends) = fetch_channel_dna_profile(
            &agent,
            &api_key,
            &channel_ref,
            preserve_self,
            &mut sqlite_cache,
        )
        .map_err(|e| CliError::Runtime(format!("failed to analyze channel '{lookup_key}': {e}")))?;
        upsert_channel_dna_profile(&conn, &fetched)
            .map_err(|e| CliError::Runtime(format!("failed to cache channel DNA profile: {e}")))?;
        for spend in &spends {
            if let Err(err) = record_quota_spend_entry_at(&conn, spend, Utc::now()) {
                let _ = writeln!(stderr, "note: quota ledger write warning: {err}");
            }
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
    write_channel_lab(&report, global.format, env.locale, stdout)
}

pub(super) fn run_compare<WOut: Write, WErr: Write>(
    global: &GlobalOptions,
    params: &CompareParams<'_>,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global)?;
    let mut video_ids = Vec::with_capacity(params.targets.len());
    for raw in params.targets {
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

    let opts = InspectOptions {
        include_comments: global.refresh,
        include_transcript: global.refresh,
        include_forensics: global.refresh,
        include_sponsorblock: false,
        fetch_missing_enrichment: global.refresh,
    };

    let mut inputs = Vec::with_capacity(video_ids.len());
    for vid in &video_ids {
        let report = resolve_video_inspect_report(&env, global, vid, &opts, stderr)?;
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
        let forensics = Some(VideoForensicsExt {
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

    write_comparison_brief(
        &brief,
        global.format,
        env.locale,
        params.as_ai_prompt,
        params.target_niche,
        stdout,
    )
}
