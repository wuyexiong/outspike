use chrono::Utc;
use outspike_core::{
    CoreError,
    forensics::{extract_comment_insights, parse_description_chapters},
    models::{HotComment, QuotaStatus, TranscriptSegment, VideoOutlier},
    retention::{
        VideoForensicsExt, bind_retention_peaks, build_video_forensics_ext,
        compute_pacing_telemetry, extract_production_hints, extract_watch_page_signals_from_html,
        fetch_sponsor_segments, fetch_video_forensics_ext,
    },
    transcript::fetch_video_transcript_with_watch_html,
    youtube_api::{YouTubeApiClient, build_proxied_agent},
};
use outspike_storage::{
    StorageError,
    db::{
        CachedTeardownRecord, DEFAULT_CACHE_TTL_SECS, SqliteApiCache, get_video_forensics_ext,
        load_cached_teardown_record, open_db, read_today_pt_quota, record_quota_spend_entry_at,
        save_hot_comments, save_transcript, upsert_video_forensics_ext,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub(super) enum HotCommentsJobOutcome {
    Loaded {
        comments: Vec<HotComment>,
        quota: QuotaStatus,
        from_cache: bool,
    },
    DisabledByCreator,
    MissingApiKey,
}

pub(super) enum ForensicsJobOutcome {
    Loaded {
        forensics: Box<VideoForensicsExt>,
        from_cache: bool,
    },
    Degraded {
        offline_forensics: Box<VideoForensicsExt>,
        reason: String,
    },
}

pub(super) enum TranscriptJobOutcome {
    Loaded {
        segments: Vec<TranscriptSegment>,
        from_cache: bool,
        forensics: Option<ForensicsJobOutcome>,
    },
    Unavailable {
        reason: String,
        forensics: Option<ForensicsJobOutcome>,
    },
}

pub(super) fn reconcile_forensics_with_materials(
    ext: &mut VideoForensicsExt,
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
) {
    if ext.chapters.is_empty() {
        ext.chapters = parse_description_chapters(&video.description, Some(video.duration_sec));
    }
    if !comments.is_empty() {
        ext.comment_insights = extract_comment_insights(comments, Some(video.duration_sec));
    }
    if !transcript.is_empty() {
        ext.pacing = compute_pacing_telemetry(transcript);
    }
    if ext.production_hints.is_empty() {
        ext.production_hints = extract_production_hints(video, &ext.chapters, transcript);
    }
    if let Some(ref mut curve) = ext.heatmap {
        bind_retention_peaks(curve, transcript, &ext.chapters, &ext.comment_insights);
    }
}

pub(super) fn read_cached_teardown_and_forensics_blocking(
    paths: &AppPaths,
    video_id: &str,
) -> anyhow::Result<(Option<CachedTeardownRecord>, Option<VideoForensicsExt>)> {
    let db_path = paths.sqlite_db_path();
    if !db_path.exists() {
        return Ok((None, None));
    }
    let conn = open_db(&db_path)?;
    let rec = load_cached_teardown_record(&conn, video_id)?;
    let forensics = get_video_forensics_ext(&conn, video_id)?;
    Ok((rec, forensics))
}

pub(super) fn execute_hot_comments_job(
    paths: &AppPaths,
    video_id: &str,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<HotCommentsJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh
        && let Some(rec) = load_cached_teardown_record(&conn, video_id)?
        && let Some(cached_comments) = rec.comments
    {
        let quota = read_today_pt_quota(&conn)?;
        return Ok(HotCommentsJobOutcome::Loaded {
            comments: cached_comments,
            quota,
            from_cache: true,
        });
    }

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(HotCommentsJobOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let client = YouTubeApiClient::new(&agent, &api_key)?;
    let ttl = if force_refresh {
        0
    } else {
        DEFAULT_CACHE_TTL_SECS
    };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);
    let api_res = client.comment_threads_list(video_id, 20, &mut sqlite_cache);

    match api_res {
        Ok((comments, spend)) => {
            if let Some(entry) = spend {
                record_quota_spend_entry_at(&conn, &entry, Utc::now())?;
            }
            save_hot_comments(&conn, video_id, &comments)?;
            let quota = read_today_pt_quota(&conn)?;
            Ok(HotCommentsJobOutcome::Loaded {
                comments,
                quota,
                from_cache: false,
            })
        }
        Err(CoreError::YoutubeApi { ref reason, .. })
            if reason.eq_ignore_ascii_case("commentsDisabled") =>
        {
            Ok(HotCommentsJobOutcome::DisabledByCreator)
        }
        Err(err) => Err(err.into()),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Background transcript/forensics worker captures isolated paths, video snapshot, proxy, and cache-clear epoch without borrowing AppStore."
)]
pub(super) fn execute_transcript_job(
    paths: &AppPaths,
    video: &VideoOutlier,
    comments: &[HotComment],
    preferred_lang: &str,
    proxy_uri: &str,
    force_refresh: bool,
    also_extract_forensics: bool,
    clear_epoch_ref: &Arc<AtomicU64>,
    expected_clear_epoch: u64,
) -> anyhow::Result<TranscriptJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh
        && let Some(rec) = load_cached_teardown_record(&conn, &video.video_id)?
        && let Some(cached_transcript) = rec.transcript
    {
        let cached_forensics = if also_extract_forensics {
            get_video_forensics_ext(&conn, &video.video_id)?.map(|mut ext| {
                reconcile_forensics_with_materials(&mut ext, video, comments, &cached_transcript);
                ForensicsJobOutcome::Loaded {
                    forensics: Box::new(ext),
                    from_cache: true,
                }
            })
        } else {
            None
        };
        if cached_transcript.is_empty() {
            return Ok(TranscriptJobOutcome::Unavailable {
                reason: "No public captions (SQLite cached · click Retry Extract to re-check)"
                    .to_owned(),
                forensics: cached_forensics,
            });
        }
        return Ok(TranscriptJobOutcome::Loaded {
            segments: cached_transcript,
            from_cache: true,
            forensics: cached_forensics,
        });
    }

    let agent = build_proxied_agent(proxy_uri)?;
    let bundle = fetch_video_transcript_with_watch_html(
        &agent,
        &video.video_id,
        preferred_lang,
        proxy_uri,
        true,
    );

    let can_persist = || clear_epoch_ref.load(Ordering::Acquire) == expected_clear_epoch;

    let resolved_segments = match &bundle.transcript {
        Ok(segs) if !segs.is_empty() => {
            if can_persist() {
                save_transcript(&conn, &video.video_id, segs)?;
            }
            segs.as_slice()
        }
        Ok(_) | Err(CoreError::TranscriptUnavailable(_)) if bundle.watch_html.is_some() => {
            // Negative-cache confirmed captionless uploads when YouTube watch page was reachable
            // so switching back to this video never loops on repeated network requests.
            if can_persist() {
                save_transcript(&conn, &video.video_id, &[])?;
            }
            &[]
        }
        _ => &[],
    };

    let forensics_outcome = if also_extract_forensics {
        if let Some(ref html) = bundle.watch_html {
            let signals = extract_watch_page_signals_from_html(html, Some(video.duration_sec));
            let sponsor_segments = fetch_sponsor_segments(&agent, &video.video_id);
            let ext = build_video_forensics_ext(
                video,
                comments,
                resolved_segments,
                Some(signals),
                sponsor_segments,
                Utc::now().timestamp(),
            );
            if can_persist() {
                upsert_video_forensics_ext(&conn, &ext)?;
            }
            Some(ForensicsJobOutcome::Loaded {
                forensics: Box::new(ext),
                from_cache: false,
            })
        } else {
            let offline = build_video_forensics_ext(
                video,
                comments,
                resolved_segments,
                None,
                Vec::new(),
                Utc::now().timestamp(),
            );
            Some(ForensicsJobOutcome::Degraded {
                offline_forensics: Box::new(offline),
                reason: bundle
                    .watch_page_error
                    .unwrap_or_else(|| "Watch page unavailable".to_owned()),
            })
        }
    } else {
        None
    };

    match bundle.transcript {
        Ok(segments) if !segments.is_empty() => Ok(TranscriptJobOutcome::Loaded {
            segments,
            from_cache: false,
            forensics: forensics_outcome,
        }),
        Ok(_) => Ok(TranscriptJobOutcome::Unavailable {
            reason: "Video caption track contained zero spoken lines.".to_owned(),
            forensics: forensics_outcome,
        }),
        Err(CoreError::TranscriptUnavailable(msg)) => Ok(TranscriptJobOutcome::Unavailable {
            reason: msg,
            forensics: forensics_outcome,
        }),
        Err(err) => Ok(TranscriptJobOutcome::Unavailable {
            reason: err.to_string(),
            forensics: forensics_outcome,
        }),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Background forensics worker captures isolated paths, video/materials snapshots, proxy, and cache-clear epoch without borrowing AppStore."
)]
pub(super) fn execute_forensics_job(
    paths: &AppPaths,
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
    proxy_uri: &str,
    force_refresh: bool,
    clear_epoch_ref: &Arc<AtomicU64>,
    expected_clear_epoch: u64,
) -> anyhow::Result<ForensicsJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh && let Some(mut cached) = get_video_forensics_ext(&conn, &video.video_id)? {
        reconcile_forensics_with_materials(&mut cached, video, comments, transcript);
        return Ok(ForensicsJobOutcome::Loaded {
            forensics: Box::new(cached),
            from_cache: true,
        });
    }

    let agent = build_proxied_agent(proxy_uri)?;
    let report = fetch_video_forensics_ext(&agent, video, comments, transcript);
    if report.watch_page_fetched {
        if clear_epoch_ref.load(Ordering::Acquire) == expected_clear_epoch {
            upsert_video_forensics_ext(&conn, &report.forensics)?;
        }
        Ok(ForensicsJobOutcome::Loaded {
            forensics: Box::new(report.forensics),
            from_cache: false,
        })
    } else {
        Ok(ForensicsJobOutcome::Degraded {
            offline_forensics: Box::new(report.forensics),
            reason: report
                .watch_page_error
                .unwrap_or_else(|| "Watch page unavailable".to_owned()),
        })
    }
}
