use super::scan_jobs::{execute_forensics_job, execute_transcript_job};
use super::{
    AppStore, CommentsLoadState, ForensicsLoadState, MAX_SESSION_INSPECTION_CACHE,
    SessionInspectionSnapshot, StoreEvent, TranscriptLoadState,
};
use chrono::Utc;
use gpui_kit::{Context, SharedString};
use outspike_core::{
    CoreError,
    forensics::{extract_comment_insights, parse_description_chapters},
    i18n::tr::radar,
    models::{HotComment, QuotaStatus, TeardownMaterials, TranscriptSegment, VideoOutlier},
    retention::{
        VideoForensicsExt, bind_retention_peaks, compute_pacing_telemetry, extract_production_hints,
    },
    youtube_api::{YouTubeApiClient, build_proxied_agent},
};
use outspike_storage::{
    StorageError,
    db::{
        CachedTeardownRecord, DEFAULT_CACHE_TTL_SECS, SqliteApiCache, get_video_forensics_ext,
        load_cached_teardown_record, open_db, read_today_pt_quota, record_quota_spend_entry_at,
        save_hot_comments, upsert_video_forensics_ext,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    thumb_cache::fetch_or_cache_thumbnail,
};
use std::sync::Arc;

enum HotCommentsJobOutcome {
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

impl AppStore {
    pub(super) fn cache_active_inspection_snapshot(&mut self) {
        let Some(video_id) = self.selected_video.as_ref().map(|v| v.video_id.clone()) else {
            return;
        };
        let has_settled_comments = matches!(
            self.comments_state,
            CommentsLoadState::Loaded { .. } | CommentsLoadState::DisabledByCreator
        );
        let has_settled_transcript = matches!(
            self.transcript_state,
            TranscriptLoadState::Loaded { .. } | TranscriptLoadState::Unavailable { .. }
        );
        let has_settled_forensics =
            matches!(self.forensics_state, ForensicsLoadState::Loaded { .. });
        if !has_settled_comments && !has_settled_transcript && !has_settled_forensics {
            return;
        }

        // Only snapshot settled states (never freeze transient Loading/Extracting states).
        let comments_state = match &self.comments_state {
            CommentsLoadState::Loaded { .. } => CommentsLoadState::Loaded { from_cache: true },
            CommentsLoadState::DisabledByCreator => CommentsLoadState::DisabledByCreator,
            _ => CommentsLoadState::NotLoaded,
        };
        let transcript_state = match &self.transcript_state {
            TranscriptLoadState::Loaded { .. } => TranscriptLoadState::Loaded { from_cache: true },
            TranscriptLoadState::Unavailable { reason } => TranscriptLoadState::Unavailable {
                reason: reason.clone(),
            },
            _ => TranscriptLoadState::NotLoaded,
        };
        let forensics_state = match &self.forensics_state {
            ForensicsLoadState::Loaded { has_heatmap, .. } => ForensicsLoadState::Loaded {
                from_cache: true,
                has_heatmap: *has_heatmap,
            },
            _ => ForensicsLoadState::NotLoaded,
        };

        let materials = self
            .active_materials
            .as_ref()
            .filter(|m| m.video_id == video_id)
            .cloned();
        let forensics = self
            .active_forensics
            .as_ref()
            .filter(|f| f.video_id == video_id)
            .cloned();

        self.session_inspection_cache.insert(
            video_id.clone(),
            SessionInspectionSnapshot {
                materials,
                forensics,
                comments_state,
                transcript_state,
                forensics_state,
            },
        );
        self.session_inspection_lru.retain(|k| k != &video_id);
        self.session_inspection_lru.push_back(video_id);
        while self.session_inspection_lru.len() > MAX_SESSION_INSPECTION_CACHE {
            if let Some(evicted) = self.session_inspection_lru.pop_front() {
                self.session_inspection_cache.remove(&evicted);
            }
        }
    }

    /// Center pane card click: select outlier -> wake Right Forensic Teardown Inspector.
    pub fn select_video(&mut self, outlier: Option<Arc<VideoOutlier>>, cx: &mut Context<Self>) {
        let same_video = match (&self.selected_video, &outlier) {
            (Some(a), Some(b)) => a.video_id == b.video_id,
            (None, None) => true,
            _ => false,
        };
        if same_video {
            return;
        }
        self.apply_selected_video(outlier, cx);
        cx.notify();
    }

    pub(super) fn apply_selected_video(
        &mut self,
        outlier: Option<Arc<VideoOutlier>>,
        cx: &mut Context<Self>,
    ) {
        // Persist any settled materials/forensics for the outgoing video before switching.
        self.cache_active_inspection_snapshot();

        self.selected_video.clone_from(&outlier);
        self.active_materials = None;
        self.active_forensics = None;
        self.comments_state = CommentsLoadState::NotLoaded;
        self.transcript_state = TranscriptLoadState::NotLoaded;
        self.forensics_state = ForensicsLoadState::NotLoaded;
        self.materials_generation = self.materials_generation.wrapping_add(1);
        self.materials_revision = self.materials_revision.wrapping_add(1);
        let generation = self.materials_generation;

        let cached_session = outlier
            .as_ref()
            .and_then(|v| self.session_inspection_cache.get(&v.video_id).cloned());
        if let Some(ref snap) = cached_session {
            self.active_materials.clone_from(&snap.materials);
            self.active_forensics.clone_from(&snap.forensics);
            self.comments_state = snap.comments_state.clone();
            self.transcript_state = snap.transcript_state.clone();
            self.forensics_state = snap.forensics_state.clone();
            if let Some(v) = outlier.as_ref() {
                self.session_inspection_lru.retain(|k| k != &v.video_id);
                self.session_inspection_lru.push_back(v.video_id.clone());
            }
        }

        cx.emit(StoreEvent::VideoSelected(outlier.clone()));

        let Some(video) = outlier else {
            return;
        };

        let paths = self.paths.clone();
        let video_id = video.video_id.clone();
        let thumb_url = video.thumbnail_url.clone();
        let needs_thumb = video.local_thumb_path.is_none() && self.auto_network_fetch;
        let proxy_uri = self.proxy_uri.to_string();
        let auto_fetch_network = self.auto_network_fetch;
        let clear_epoch = self.current_cache_clear_epoch();

        // Instant 0ms synchronous return when this video's transcript or forensics is already warm
        // in the session cache (eliminating frame flashes and redundant SQLite/network lookups).
        if let Some(snap) = cached_session
            && (!matches!(snap.transcript_state, TranscriptLoadState::NotLoaded)
                || !matches!(snap.forensics_state, ForensicsLoadState::NotLoaded))
        {
            if snap.materials.is_some() {
                cx.emit(StoreEvent::MaterialsLoaded {
                    video_id: video_id.clone().into(),
                });
            }
            if snap.forensics.is_some() {
                cx.emit(StoreEvent::ForensicsLoaded {
                    video_id: video_id.clone().into(),
                });
            }
            if needs_thumb && !thumb_url.trim().is_empty() {
                let target_vid = video_id;
                cx.spawn(async move |this, cx| {
                    let vid_for_fetch = target_vid.clone();
                    let hydrated_thumb = cx
                        .background_executor()
                        .spawn(async move {
                            build_proxied_agent(&proxy_uri).ok().and_then(|agent| {
                                fetch_or_cache_thumbnail(
                                    &agent,
                                    &paths.thumb_cache_dir(),
                                    &vid_for_fetch,
                                    &thumb_url,
                                )
                                .ok()
                            })
                        })
                        .await;
                    if let Some(local_path) = hydrated_thumb {
                        let _ = this.update(cx, |store, cx| {
                            if store.current_cache_clear_epoch() == clear_epoch {
                                store.attach_hydrated_thumbnail(&target_vid, local_path, cx);
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }
            return;
        }

        let target_vid = video_id.clone();
        cx.spawn(async move |this, cx| {
            let (cached_rec, cached_forensics, hydrated_thumb) = cx
                .background_executor()
                .spawn(async move {
                    let (rec, forensics) =
                        read_cached_teardown_and_forensics_blocking(&paths, &video_id)
                            .unwrap_or((None, None));
                    let thumb = if needs_thumb && !thumb_url.trim().is_empty() {
                        build_proxied_agent(&proxy_uri).ok().and_then(|agent| {
                            fetch_or_cache_thumbnail(
                                &agent,
                                &paths.thumb_cache_dir(),
                                &video_id,
                                &thumb_url,
                            )
                            .ok()
                        })
                    } else {
                        None
                    };
                    (rec, forensics, thumb)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.current_cache_clear_epoch() != clear_epoch {
                    return;
                }
                if let Some(local_path) = hydrated_thumb {
                    store.attach_hydrated_thumbnail(&target_vid, local_path, cx);
                    cx.notify();
                }
                if store.materials_generation != generation {
                    return;
                }
                let Some(current_video) = store.selected_video.clone() else {
                    return;
                };
                let current_vid = current_video.video_id.clone();

                let mut comments = Vec::new();
                let mut transcript = Vec::new();
                let mut fetched_at_unix = Utc::now().timestamp();
                let mut has_cached_transcript_record = false;
                let mut has_non_empty_transcript = false;

                if let Some(rec) = cached_rec {
                    fetched_at_unix = rec.fetched_at_unix;
                    if let Some(cached_comments) = rec.comments {
                        comments = cached_comments;
                        store.comments_state = CommentsLoadState::Loaded { from_cache: true };
                    }
                    if let Some(cached_transcript) = rec.transcript {
                        has_cached_transcript_record = true;
                        if cached_transcript.is_empty() {
                            // Negative cache hit: watch page previously confirmed no public captions.
                            store.transcript_state = TranscriptLoadState::Unavailable {
                                reason: SharedString::new_static(radar::no_public_captions_cached(
                                    store.locale,
                                )),
                            };
                        } else {
                            transcript = cached_transcript;
                            has_non_empty_transcript = true;
                            store.transcript_state =
                                TranscriptLoadState::Loaded { from_cache: true };
                        }
                    }
                }

                if matches!(store.comments_state, CommentsLoadState::Loaded { .. })
                    || has_non_empty_transcript
                {
                    store.active_materials = Some(Arc::new(TeardownMaterials {
                        video_id: current_vid.clone(),
                        comments: comments.clone(),
                        transcript: transcript.clone(),
                        fetched_at_unix,
                    }));
                    store.materials_revision = store.materials_revision.wrapping_add(1);
                    cx.emit(StoreEvent::MaterialsLoaded {
                        video_id: current_vid.clone().into(),
                    });
                }

                let has_cached_forensics = cached_forensics.is_some();
                if let Some(mut ext) = cached_forensics {
                    reconcile_forensics_with_materials(
                        &mut ext,
                        &current_video,
                        &comments,
                        &transcript,
                    );
                    let has_heatmap = ext.heatmap.is_some();
                    store.active_forensics = Some(Arc::new(ext));
                    store.forensics_state = ForensicsLoadState::Loaded {
                        from_cache: true,
                        has_heatmap,
                    };
                    if !has_cached_transcript_record {
                        // Watch page was already fetched earlier (saving forensics) without finding captions;
                        // avoid infinite re-fetch loops on revisit (user can still click Retry Extract).
                        store.transcript_state = TranscriptLoadState::Unavailable {
                            reason: SharedString::new_static(radar::no_public_captions_prev_fetch(
                                store.locale,
                            )),
                        };
                    }
                    store.materials_revision = store.materials_revision.wrapping_add(1);
                    cx.emit(StoreEvent::ForensicsLoaded {
                        video_id: current_vid.clone().into(),
                    });
                }

                store.cache_active_inspection_snapshot();

                // Zero-quota background watch-page extraction ONLY on first visit when neither
                // transcript record nor forensics has been fetched/cached yet.
                if !has_cached_transcript_record && !has_cached_forensics && auto_fetch_network {
                    store.fetch_transcript_for_selected(false, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn attach_hydrated_thumbnail(
        &mut self,
        video_id: &str,
        local_path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let mut updated_selected: Option<Arc<VideoOutlier>> = None;
        if let Some(existing) = self
            .known_outliers
            .iter()
            .find(|v| v.video_id == video_id)
            .or_else(|| {
                self.bookmarked_outliers
                    .iter()
                    .find(|v| v.video_id == video_id)
            })
        {
            let mut cloned = (**existing).clone();
            cloned.local_thumb_path = Some(local_path.clone());
            let arc = Arc::new(cloned);
            let _ = self.replace_video_across_pools(&arc);
            updated_selected = Some(arc);
        }
        for slot in &mut self.bookmarked_outliers {
            if slot.video_id == video_id {
                let mut cloned = (**slot).clone();
                cloned.local_thumb_path = Some(local_path.clone());
                *slot = Arc::new(cloned);
            }
        }
        for prof in self.channel_dna_profiles.values_mut() {
            if prof.recent_uploads.iter().any(|u| u.video_id == video_id) {
                for upload in &mut Arc::make_mut(prof).recent_uploads {
                    if upload.video_id == video_id {
                        upload.local_thumb_path = Some(local_path.clone());
                    }
                }
            }
        }
        if let Some(ref sel) = self.selected_video
            && sel.video_id == video_id
        {
            let arc = updated_selected.unwrap_or_else(|| {
                let mut cloned = (**sel).clone();
                cloned.local_thumb_path = Some(local_path);
                Arc::new(cloned)
            });
            self.selected_video = Some(Arc::clone(&arc));
            cx.emit(StoreEvent::VideoSelected(Some(arc)));
        }
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
    }

    /// Reads cached Top 20 hot comments from SQLite `teardown_materials`, or fetches via
    /// `commentThreads.list` (1 quota unit) on `background_executor`, updates `quota_ledger`,
    /// and emits `StoreEvent::QuotaUpdated` so the TopBar quota capsule updates live.
    pub fn fetch_hot_comments_for_selected(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            return;
        };
        if matches!(self.comments_state, CommentsLoadState::Loading) {
            return;
        }
        if !force_refresh && matches!(self.comments_state, CommentsLoadState::Loaded { .. }) {
            return;
        }

        let paths = self.paths.clone();
        let generation = self.materials_generation;
        let cred_epoch = self.credentials_epoch;
        let clear_epoch = self.current_cache_clear_epoch();
        let video_id = video.video_id.clone();
        let proxy_uri = self.proxy_uri.to_string();

        self.comments_state = CommentsLoadState::Loading;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_hot_comments_job(&paths, &video_id, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.current_cache_clear_epoch() != clear_epoch
                    || store.materials_generation != generation
                {
                    return;
                }
                let Some(current_vid) = store.selected_video.as_ref().map(|v| v.video_id.clone())
                else {
                    return;
                };

                match outcome {
                    Ok(HotCommentsJobOutcome::Loaded {
                        comments,
                        quota,
                        from_cache,
                    }) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = true;
                        }
                        store.quota = quota.clone();
                        store.comments_state = CommentsLoadState::Loaded { from_cache };

                        let existing_transcript = store
                            .active_materials
                            .as_ref()
                            .map_or_else(Vec::new, |m| m.transcript.clone());
                        store.active_materials = Some(Arc::new(TeardownMaterials {
                            video_id: current_vid.clone(),
                            comments: comments.clone(),
                            transcript: existing_transcript.clone(),
                            fetched_at_unix: Utc::now().timestamp(),
                        }));

                        // Re-bind cached retention peaks against newly arrived comment timestamps
                        if let Some(ref current_video) = store.selected_video
                            && let Some(ref existing_ext) = store.active_forensics
                            && existing_ext.video_id == current_vid
                        {
                            let mut updated_ext = (**existing_ext).clone();
                            reconcile_forensics_with_materials(
                                &mut updated_ext,
                                current_video,
                                &comments,
                                &existing_transcript,
                            );
                            let should_persist =
                                matches!(store.forensics_state, ForensicsLoadState::Loaded { .. });
                            let ext_for_disk = updated_ext.clone();
                            store.active_forensics = Some(Arc::new(updated_ext));
                            if should_persist {
                                let paths_bg = store.paths.clone();
                                cx.background_executor()
                                    .spawn(async move {
                                        if let Ok(conn) = open_db(&paths_bg.sqlite_db_path()) {
                                            let _ =
                                                upsert_video_forensics_ext(&conn, &ext_for_disk);
                                        }
                                    })
                                    .detach();
                            }
                        }

                        store.materials_revision = store.materials_revision.wrapping_add(1);
                        store.cache_active_inspection_snapshot();
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::MaterialsLoaded {
                            video_id: current_vid.into(),
                        });
                    }
                    Ok(HotCommentsJobOutcome::DisabledByCreator) => {
                        store.comments_state = CommentsLoadState::DisabledByCreator;
                        store.cache_active_inspection_snapshot();
                    }
                    Ok(HotCommentsJobOutcome::MissingApiKey) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = false;
                        }
                        store.comments_state = CommentsLoadState::MissingApiKey;
                    }
                    Err(err) => {
                        let msg = store.resolve_background_job_error(&err, cred_epoch);
                        store.comments_state = CommentsLoadState::Failed(msg);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_forensics_job_outcome(
        &mut self,
        video_id: &str,
        outcome: ForensicsJobOutcome,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            ForensicsJobOutcome::Loaded {
                forensics,
                from_cache,
            } => {
                let has_heatmap = forensics.heatmap.is_some();
                self.forensics_state = ForensicsLoadState::Loaded {
                    from_cache,
                    has_heatmap,
                };
                self.active_forensics = Some(Arc::new(*forensics));
            }
            ForensicsJobOutcome::Degraded {
                offline_forensics,
                reason,
            } => {
                self.forensics_state = ForensicsLoadState::Degraded {
                    reason: reason.into(),
                };
                self.active_forensics = Some(Arc::new(*offline_forensics));
            }
        }
        self.materials_revision = self.materials_revision.wrapping_add(1);
        self.cache_active_inspection_snapshot();
        cx.emit(StoreEvent::ForensicsLoaded {
            video_id: video_id.to_owned().into(),
        });
    }

    /// Zero-quota background timeline transcript extraction (`00:00 - 00:45` Golden Hook auto-isolated)
    /// with SQLite `teardown_materials` caching and single-request watch-page `Most Replayed` /
    /// Storyboard extraction into `video_forensics_ext`.
    pub fn fetch_transcript_for_selected(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            return;
        };
        if matches!(self.transcript_state, TranscriptLoadState::Extracting) {
            return;
        }
        if !force_refresh && matches!(self.transcript_state, TranscriptLoadState::Loaded { .. }) {
            return;
        }

        let paths = self.paths.clone();
        let generation = self.materials_generation;
        let proxy_uri = self.proxy_uri.to_string();
        let preferred_lang = self.search_lang.to_string();
        let existing_comments = self
            .active_materials
            .as_ref()
            .filter(|m| m.video_id == video.video_id)
            .map_or_else(Vec::new, |m| m.comments.clone());
        let also_extract_forensics = force_refresh
            || matches!(
                self.forensics_state,
                ForensicsLoadState::NotLoaded | ForensicsLoadState::Degraded { .. }
            );

        self.transcript_state = TranscriptLoadState::Extracting;
        if also_extract_forensics {
            self.forensics_state = ForensicsLoadState::Loading;
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_transcript_job(
                        &paths,
                        &video,
                        &existing_comments,
                        &preferred_lang,
                        &proxy_uri,
                        force_refresh,
                        also_extract_forensics,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.materials_generation != generation {
                    return;
                }
                let Some(current_vid) = store.selected_video.as_ref().map(|v| v.video_id.clone())
                else {
                    return;
                };

                match outcome {
                    Ok(TranscriptJobOutcome::Loaded {
                        segments,
                        from_cache,
                        forensics,
                    }) => {
                        store.transcript_state = TranscriptLoadState::Loaded { from_cache };
                        let existing_comments = store
                            .active_materials
                            .as_ref()
                            .map_or_else(Vec::new, |m| m.comments.clone());
                        store.active_materials = Some(Arc::new(TeardownMaterials {
                            video_id: current_vid.clone(),
                            comments: existing_comments,
                            transcript: segments,
                            fetched_at_unix: Utc::now().timestamp(),
                        }));
                        store.materials_revision = store.materials_revision.wrapping_add(1);
                        cx.emit(StoreEvent::MaterialsLoaded {
                            video_id: current_vid.clone().into(),
                        });
                        if let Some(f_out) = forensics {
                            store.apply_forensics_job_outcome(&current_vid, f_out, cx);
                        }
                        store.cache_active_inspection_snapshot();
                    }
                    Ok(TranscriptJobOutcome::Unavailable { reason, forensics }) => {
                        // Friendly silent degradation (no error toast; Prompt Studio still works cleanly)
                        store.transcript_state = TranscriptLoadState::Unavailable {
                            reason: reason.into(),
                        };
                        if let Some(f_out) = forensics {
                            store.apply_forensics_job_outcome(&current_vid, f_out, cx);
                        } else if matches!(store.forensics_state, ForensicsLoadState::Loading) {
                            store.forensics_state = ForensicsLoadState::NotLoaded;
                        }
                        store.cache_active_inspection_snapshot();
                    }
                    Err(err) => {
                        store.transcript_state = TranscriptLoadState::Unavailable {
                            reason: format!("{err:#}").into(),
                        };
                        if matches!(store.forensics_state, ForensicsLoadState::Loading) {
                            store.forensics_state = ForensicsLoadState::Degraded {
                                reason: format!("{err:#}").into(),
                            };
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Lazy single-video fetcher for `Most Replayed` heatmap, Storyboard spec, optional `SponsorBlock`,
    /// offline `PacingTelemetry`, and production hints (0 YouTube Data API quota, persisted in
    /// SQLite `video_forensics_ext`). Strictly single-video on demand -- never called during list scans.
    pub fn fetch_forensics_for_selected(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            return;
        };
        if matches!(self.forensics_state, ForensicsLoadState::Loading) {
            return;
        }
        if !force_refresh && matches!(self.forensics_state, ForensicsLoadState::Loaded { .. }) {
            return;
        }

        let paths = self.paths.clone();
        let generation = self.materials_generation;
        let proxy_uri = self.proxy_uri.to_string();
        let (comments, transcript) = self
            .active_materials
            .as_ref()
            .filter(|m| m.video_id == video.video_id)
            .map_or_else(
                || (Vec::new(), Vec::new()),
                |m| (m.comments.clone(), m.transcript.clone()),
            );

        self.forensics_state = ForensicsLoadState::Loading;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_forensics_job(
                        &paths,
                        &video,
                        &comments,
                        &transcript,
                        &proxy_uri,
                        force_refresh,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.materials_generation != generation {
                    return;
                }
                let Some(current_vid) = store.selected_video.as_ref().map(|v| v.video_id.clone())
                else {
                    return;
                };

                match outcome {
                    Ok(job_outcome) => {
                        store.apply_forensics_job_outcome(&current_vid, job_outcome, cx);
                    }
                    Err(err) => {
                        store.forensics_state = ForensicsLoadState::Degraded {
                            reason: format!("{err:#}").into(),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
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

fn read_cached_teardown_and_forensics_blocking(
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

fn execute_hot_comments_job(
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
