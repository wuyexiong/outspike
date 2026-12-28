use super::{AppStore, NavTarget, PackScope, StoreEvent};
use chrono::{Local, Utc};
use gpui_kit::{ClipboardItem, Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    briefing::{
        CompareVideoInput, InspectDataSources, MAX_COMPARE_VIDEOS, MIN_COMPARE_VIDEOS,
        TopicComparisonBrief, build_comparison_ai_prompt, build_story_blueprint,
        build_topic_comparison_brief, build_video_inspect_report, render_comparison_brief_markdown,
        render_story_blueprint_markdown, serialize_comparison_brief_json,
    },
    dossier::{
        MAX_DOSSIER_VIDEOS, MIN_DOSSIER_VIDEOS, SourceDossier, SourceDossierInput,
        build_source_dossier, render_source_dossier_markdown, serialize_source_dossier_json,
    },
    export::{ExportFormat, build_export_filename, build_scoped_export_filename},
    i18n::{
        Locale,
        tr::{inspector, radar},
    },
    models::{TeardownMaterials, VideoOutlier, VideoStudyNote},
    retention::VideoForensicsExt,
};
use outspike_storage::{
    StorageError,
    db::{CachedTeardownRecord, get_video_forensics_ext, load_cached_teardown_record, open_db},
    exporter::{
        write_outlier_export_file, write_outlier_export_to_path, write_text_export_file,
        write_text_export_to_path,
    },
    paths::AppPaths,
};
use std::{collections::HashMap, sync::Arc};

impl AppStore {
    /// Exports the currently filtered & sorted `visible_outliers` list to `~/Downloads` (or isolated downloads folder)
    /// as clean UTF-8 `JSON` or `CSV` on `background_executor` and pops a Toast containing the destination path.
    pub fn export_visible_outliers(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.visible_outliers.is_empty() {
            let msg =
                SharedString::new_static(radar::toast_no_visible_outliers_to_export(self.locale));
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg,
            });
            return;
        }

        let snapshot: Vec<Arc<VideoOutlier>> = self.visible_outliers.iter().cloned().collect();
        let count = snapshot.len();
        let scope = match &self.active_nav {
            NavTarget::OutlierScout => match &self.outlier_scope {
                PackScope::Pack(pid) if self.active_custom_query.is_none() => pid.to_string(),
                _ => self
                    .active_custom_query
                    .as_deref()
                    .unwrap_or("all_outliers")
                    .to_owned(),
            },
            NavTarget::FreshBreakouts => match &self.fresh_scope {
                PackScope::Pack(pid) if self.active_custom_query.is_none() => {
                    format!("{pid}_fresh")
                }
                _ => self
                    .active_custom_query
                    .as_deref()
                    .unwrap_or("fresh_breakouts")
                    .to_owned(),
            },
            NavTarget::SavedBookmarks => "saved_bookmarks".to_owned(),
            NavTarget::ChannelWatchlist => "watchlist".to_owned(),
            NavTarget::CreatorLab(cid) => {
                if cid.is_empty() {
                    "creator_lab".to_owned()
                } else {
                    format!("creator_{cid}")
                }
            }
            NavTarget::RecentLookups => "recent_lookups".to_owned(),
            NavTarget::SwipeLibrary => "swipe_library".to_owned(),
            NavTarget::VideoDetail(vid) => format!("video_{vid}"),
        };
        let paths = self.paths.clone();
        let scope_for_fallback = scope.clone();
        let snapshot_for_fallback = snapshot.clone();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { write_outlier_export_file(&paths, &scope, format, &snapshot) })
                .await;

            match outcome {
                Ok(dest_path) => {
                    let _ = this.update(cx, |store, cx| {
                        store.record_export_completed(dest_path, count, format, cx);
                    });
                }
                Err(err) => {
                    // Fallback to native OS Save Panel (e.g. macOS Powerbox NSSavePanel) when direct
                    // ~/Downloads access is restricted by OS folder permissions.
                    let maybe_receiver = this
                        .update(cx, |store, cx| {
                            if cx.is_test() {
                                return None;
                            }
                            let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
                            let suggested = build_export_filename(&scope_for_fallback, format, &ts);
                            let dir = store.paths.downloads_dir();
                            Some(cx.prompt_for_new_path(&dir, Some(&suggested)))
                        })
                        .ok()
                        .flatten();

                    if let Some(receiver) = maybe_receiver {
                        match receiver.await {
                            Ok(Ok(Some(chosen_path))) => {
                                let chosen_clone = chosen_path.clone();
                                let save_res = cx
                                    .background_executor()
                                    .spawn(async move {
                                        write_outlier_export_to_path(
                                            &chosen_clone,
                                            format,
                                            &snapshot_for_fallback,
                                        )
                                    })
                                    .await;
                                let _ = this.update(cx, |store, cx| match save_res {
                                    Ok(()) => {
                                        store.record_export_completed(
                                            chosen_path,
                                            count,
                                            format,
                                            cx,
                                        );
                                    }
                                    Err(save_err) => {
                                        cx.emit(StoreEvent::Notify {
                                            kind: NotificationType::Error,
                                            message: format!("Export failed: {save_err:#}").into(),
                                        });
                                    }
                                });
                            }
                            Ok(Ok(None)) | Err(_) => {}
                            Ok(Err(panel_err)) => {
                                let _ = this.update(cx, |_store, cx| {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!("Export failed: {err:#} ({panel_err:#})")
                                            .into(),
                                    });
                                });
                            }
                        }
                    } else {
                        let _ = this.update(cx, |_store, cx| {
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Error,
                                message: format!("Export failed: {err:#}").into(),
                            });
                        });
                    }
                }
            }
        })
        .detach();
    }

    fn record_export_completed(
        &mut self,
        dest_path: std::path::PathBuf,
        count: usize,
        format: ExportFormat,
        cx: &mut Context<Self>,
    ) {
        self.last_export_path = Some(dest_path.clone());
        cx.emit(StoreEvent::ExportCompleted {
            path: dest_path,
            count,
            format,
        });
        cx.notify();
    }

    // ── Stage 2 / Step 2.3: Multi-Video Horizontal Topic Comparison (2..=5 videos, 0 extra quota) ──

    pub fn is_video_in_compare(&self, video_id: &str) -> bool {
        self.compare_selected_ids.iter().any(|id| id == video_id)
    }

    pub const fn compare_selected_count(&self) -> usize {
        self.compare_selected_ids.len()
    }

    /// Resolves currently checked video IDs into full `VideoOutlier` records in selection order.
    pub fn compare_selected_videos(&self) -> Vec<Arc<VideoOutlier>> {
        let mut resolved = Vec::with_capacity(self.compare_selected_ids.len());
        for vid in &self.compare_selected_ids {
            if let Some(found) = self
                .visible_outliers
                .iter()
                .find(|v| v.video_id == *vid)
                .or_else(|| self.known_outliers.iter().find(|v| v.video_id == *vid))
                .or_else(|| self.bookmarked_outliers.iter().find(|v| v.video_id == *vid))
            {
                resolved.push(Arc::clone(found));
                continue;
            }
            for prof in self.channel_dna_profiles.values() {
                if let Some(found) = prof.recent_uploads.iter().find(|v| v.video_id == *vid) {
                    resolved.push(Arc::new(found.clone()));
                    break;
                }
            }
        }
        resolved
    }

    /// Toggles a video in the 2--5 video comparison tray. Returns `true` if now selected.
    pub fn toggle_compare_video(&mut self, video_id: &str, cx: &mut Context<Self>) -> bool {
        let clean = video_id.trim();
        if clean.is_empty() {
            return false;
        }
        if let Some(pos) = self.compare_selected_ids.iter().position(|id| id == clean) {
            self.compare_selected_ids.remove(pos);
            cx.emit(StoreEvent::CompareSelectionChanged);
            cx.notify();
            return false;
        }
        if self.is_video_hidden(clean) {
            return false;
        }
        if self.compare_selected_ids.len() >= MAX_COMPARE_VIDEOS {
            let msg = radar::toast_compare_max_limit(self.locale, MAX_COMPARE_VIDEOS);
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return false;
        }
        self.compare_selected_ids.push(clean.to_owned());
        cx.emit(StoreEvent::CompareSelectionChanged);
        cx.notify();
        true
    }

    /// Clears all checked videos from the comparison tray.
    pub fn clear_compare_selection(&mut self, cx: &mut Context<Self>) {
        if self.compare_selected_ids.is_empty() {
            return;
        }
        self.compare_selected_ids.clear();
        cx.emit(StoreEvent::CompareSelectionChanged);
        cx.notify();
    }

    /// Assembles a [`TopicComparisonBrief`] strictly from local SQLite cache (0 API quota, 0 network).
    pub fn assemble_compare_brief_blocking(
        paths: &AppPaths,
        videos: &[Arc<VideoOutlier>],
        study_notes: &HashMap<String, VideoStudyNote>,
        active_materials: Option<&Arc<TeardownMaterials>>,
        active_forensics: Option<&Arc<VideoForensicsExt>>,
        locale: Locale,
    ) -> anyhow::Result<TopicComparisonBrief> {
        let conn_opt = open_db(&paths.sqlite_db_path()).ok();
        let mut inputs = Vec::with_capacity(videos.len());

        for video in videos {
            let cached_mats = conn_opt
                .as_ref()
                .and_then(|c| {
                    load_cached_teardown_record(c, &video.video_id)
                        .ok()
                        .flatten()
                })
                .map(CachedTeardownRecord::into_materials)
                .or_else(|| {
                    active_materials
                        .filter(|m| m.video_id == video.video_id)
                        .map(|m| (**m).clone())
                });
            let cached_forensics = conn_opt
                .as_ref()
                .and_then(|c| get_video_forensics_ext(c, &video.video_id).ok().flatten())
                .or_else(|| {
                    active_forensics
                        .filter(|f| f.video_id == video.video_id)
                        .map(|f| (**f).clone())
                });
            let note = study_notes.get(&video.video_id).cloned();

            inputs.push(CompareVideoInput {
                outlier: (**video).clone(),
                materials: cached_mats,
                forensics: cached_forensics,
                study_note: note,
            });
        }

        build_topic_comparison_brief(&inputs, locale, Utc::now().timestamp())
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Assembles a strictly tool-agnostic [`SourceDossier`] (`1` or `2..=5` videos)
    /// from local SQLite cache plus active in-memory teardown materials at 0 API quota.
    pub fn assemble_source_dossier_blocking(
        paths: &AppPaths,
        videos: &[Arc<VideoOutlier>],
        study_notes: &HashMap<String, VideoStudyNote>,
        active_materials: Option<&Arc<TeardownMaterials>>,
        active_forensics: Option<&Arc<VideoForensicsExt>>,
    ) -> anyhow::Result<SourceDossier> {
        let conn_opt = open_db(&paths.sqlite_db_path()).ok();
        let mut inputs = Vec::with_capacity(videos.len());

        for video in videos {
            let cached_mats = conn_opt
                .as_ref()
                .and_then(|c| {
                    load_cached_teardown_record(c, &video.video_id)
                        .ok()
                        .flatten()
                })
                .map(CachedTeardownRecord::into_materials)
                .or_else(|| {
                    active_materials
                        .filter(|m| m.video_id == video.video_id)
                        .map(|m| (**m).clone())
                });
            let cached_forensics = conn_opt
                .as_ref()
                .and_then(|c| get_video_forensics_ext(c, &video.video_id).ok().flatten())
                .or_else(|| {
                    active_forensics
                        .filter(|f| f.video_id == video.video_id)
                        .map(|f| (**f).clone())
                });
            let note = study_notes.get(&video.video_id).cloned();

            inputs.push(SourceDossierInput {
                outlier: (**video).clone(),
                materials: cached_mats,
                forensics: cached_forensics,
                study_note: note,
            });
        }

        build_source_dossier(&inputs, Utc::now().timestamp()).map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Copies the 5-act [`StoryBlueprint`] narrative intent Markdown for the currently selected
    /// video to the system clipboard at 0 API quota (Capability #2b).
    pub fn copy_selected_story_blueprint(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            let msg = SharedString::new_static(radar::toast_select_video_copy_dossier(self.locale));
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg,
            });
            return;
        };
        self.clipboard_copy_seq = self.clipboard_copy_seq.wrapping_add(1);
        let copy_seq = self.clipboard_copy_seq;
        let paths = self.paths.clone();
        let study_note = self.study_notes.get(&video.video_id).cloned();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;

        cx.spawn(async move |this, cx| {
            let markdown = cx
                .background_executor()
                .spawn(async move {
                    let conn_opt = open_db(&paths.sqlite_db_path()).ok();
                    let cached_mats = conn_opt
                        .as_ref()
                        .and_then(|c| {
                            load_cached_teardown_record(c, &video.video_id)
                                .ok()
                                .flatten()
                        })
                        .map(CachedTeardownRecord::into_materials)
                        .or_else(|| {
                            active_mats
                                .filter(|m| m.video_id == video.video_id)
                                .map(|m| (*m).clone())
                        });
                    let cached_ext = conn_opt
                        .as_ref()
                        .and_then(|c| get_video_forensics_ext(c, &video.video_id).ok().flatten())
                        .or_else(|| {
                            active_ext
                                .filter(|f| f.video_id == video.video_id)
                                .map(|f| (*f).clone())
                        });
                    let report = build_video_inspect_report(
                        (*video).clone(),
                        cached_mats.as_ref(),
                        cached_ext.as_ref(),
                        study_note,
                        InspectDataSources::default(),
                        Utc::now().timestamp(),
                    );
                    let blueprint = build_story_blueprint(&report, locale);
                    render_story_blueprint_markdown(&blueprint, locale)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.clipboard_copy_seq != copy_seq {
                    return;
                }
                cx.write_to_clipboard(ClipboardItem::new_string(markdown));
                cx.emit(StoreEvent::Notify {
                    kind: NotificationType::Success,
                    message: SharedString::new_static(inspector::toast_copied_story_blueprint(
                        store.locale,
                    )),
                });
            });
        })
        .detach();
    }

    /// Copies the tool-agnostic [`SourceDossier`] (Markdown or JSON) for the currently selected
    /// video in the Right Forensic Inspector at 0 API quota.
    pub fn copy_selected_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            let msg = SharedString::new_static(radar::toast_select_video_copy_dossier(self.locale));
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg,
            });
            return;
        };
        self.copy_source_dossier_for_videos(vec![video], as_json, cx);
    }

    /// Exports the tool-agnostic [`SourceDossier`] (`.md` or `.json`) for the currently selected
    /// video in the Right Forensic Inspector to Downloads at 0 API quota.
    pub fn export_selected_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(video) = self.selected_video.clone() else {
            let msg =
                SharedString::new_static(radar::toast_select_video_export_dossier(self.locale));
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg,
            });
            return;
        };
        let scope = format!("source_dossier_{}", video.video_id);
        self.export_source_dossier_for_videos(vec![video], scope, as_json, cx);
    }

    /// Copies the merged cross-source [`SourceDossier`] (Markdown or JSON) for `2..=5` checked
    /// videos in the center Compare Action Bar at 0 API quota.
    pub fn copy_compare_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        self.copy_source_dossier_for_videos(videos, as_json, cx);
    }

    /// Exports the merged cross-source [`SourceDossier`] (`.md` or `.json`) for `2..=5` checked
    /// videos in the center Compare Action Bar to Downloads at 0 API quota.
    pub fn export_compare_source_dossier(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        self.export_source_dossier_for_videos(
            videos,
            "source_dossier_multi".to_owned(),
            as_json,
            cx,
        );
    }

    fn copy_source_dossier_for_videos(
        &mut self,
        videos: Vec<Arc<VideoOutlier>>,
        as_json: bool,
        cx: &mut Context<Self>,
    ) {
        let count = videos.len();
        if !(MIN_DOSSIER_VIDEOS..=MAX_DOSSIER_VIDEOS).contains(&count) {
            return;
        }
        self.clipboard_copy_seq = self.clipboard_copy_seq.wrapping_add(1);
        let copy_seq = self.clipboard_copy_seq;
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dossier = Self::assemble_source_dossier_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                    )?;
                    let body = if as_json {
                        serialize_source_dossier_json(&dossier)
                            .map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_source_dossier_markdown(&dossier, locale)
                    };
                    Ok::<String, anyhow::Error>(body)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.clipboard_copy_seq != copy_seq {
                    return;
                }
                match result {
                    Ok(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        let fmt = if as_json { "JSON" } else { "Markdown" };
                        let msg: SharedString = if count == 1 {
                            radar::toast_copied_single_dossier(store.locale, fmt).into()
                        } else {
                            radar::toast_copied_multi_dossier(store.locale, count, fmt).into()
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Source Dossier failed: {err:#}").into(),
                        });
                    }
                }
            });
        })
        .detach();
    }

    fn export_source_dossier_for_videos(
        &mut self,
        videos: Vec<Arc<VideoOutlier>>,
        scope: String,
        as_json: bool,
        cx: &mut Context<Self>,
    ) {
        let count = videos.len();
        if !(MIN_DOSSIER_VIDEOS..=MAX_DOSSIER_VIDEOS).contains(&count) {
            return;
        }
        let ext = if as_json { "json" } else { "md" };
        let format_label: SharedString = if as_json {
            SharedString::new_static("JSON")
        } else {
            SharedString::new_static("Markdown")
        };
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;
        let scope_for_bg = scope.clone();

        cx.spawn(async move |this, cx| {
            let payload_res = cx
                .background_executor()
                .spawn(async move {
                    let dossier = Self::assemble_source_dossier_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                    )?;
                    let body = if as_json {
                        serialize_source_dossier_json(&dossier)
                            .map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_source_dossier_markdown(&dossier, locale)
                    };
                    let written = write_text_export_file(&paths, &scope_for_bg, ext, &body);
                    Ok::<(String, Result<std::path::PathBuf, StorageError>), anyhow::Error>((
                        body, written,
                    ))
                })
                .await;

            match payload_res {
                Ok((_, Ok(dest_path))) => {
                    let _ = this.update(cx, |store, cx| {
                        store.last_dossier_export_path = Some(dest_path.clone());
                        store.last_export_path = Some(dest_path.clone());
                        cx.emit(StoreEvent::SourceDossierExported {
                            path: dest_path,
                            video_count: count,
                            format_label,
                        });
                        cx.notify();
                    });
                }
                Ok((body, Err(write_err))) => {
                    let maybe_receiver = this
                        .update(cx, |store, cx| {
                            if cx.is_test() {
                                return None;
                            }
                            let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
                            let suggested = build_scoped_export_filename(&scope, ext, &ts);
                            let dir = store.paths.downloads_dir();
                            Some(cx.prompt_for_new_path(&dir, Some(&suggested)))
                        })
                        .ok()
                        .flatten();

                    if let Some(receiver) = maybe_receiver {
                        if let Ok(Ok(Some(chosen_path))) = receiver.await {
                            let chosen_clone = chosen_path.clone();
                            let save_res = cx
                                .background_executor()
                                .spawn(
                                    async move { write_text_export_to_path(&chosen_clone, &body) },
                                )
                                .await;
                            let _ = this.update(cx, |store, cx| match save_res {
                                Ok(()) => {
                                    store.last_dossier_export_path = Some(chosen_path.clone());
                                    store.last_export_path = Some(chosen_path.clone());
                                    cx.emit(StoreEvent::SourceDossierExported {
                                        path: chosen_path,
                                        video_count: count,
                                        format_label,
                                    });
                                    cx.notify();
                                }
                                Err(save_err) => {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!(
                                            "Source Dossier export failed: {save_err:#}"
                                        )
                                        .into(),
                                    });
                                }
                            });
                        }
                    } else {
                        let _ = this.update(cx, |_store, cx| {
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Error,
                                message: format!("Source Dossier export failed: {write_err:#}")
                                    .into(),
                            });
                        });
                    }
                }
                Err(err) => {
                    let _ = this.update(cx, |_store, cx| {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Source Dossier export failed: {err:#}").into(),
                        });
                    });
                }
            }
        })
        .detach();
    }

    fn prepare_compare_snapshot(&self, cx: &mut Context<Self>) -> Option<Vec<Arc<VideoOutlier>>> {
        let videos = self.compare_selected_videos();
        if videos.len() < MIN_COMPARE_VIDEOS || videos.len() > MAX_COMPARE_VIDEOS {
            let msg = radar::toast_select_compare_range(
                self.locale,
                MIN_COMPARE_VIDEOS,
                MAX_COMPARE_VIDEOS,
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return None;
        }
        Some(videos)
    }

    /// Copies the multi-video horizontal Topic Comparison Brief (Markdown) to the system clipboard at 0 quota.
    pub fn copy_compare_brief_markdown(&mut self, cx: &mut Context<Self>) {
        self.copy_compare_payload(false, None, cx);
    }

    /// Copies the multi-video AI Differentiation Topic Prompt to the system clipboard at 0 quota.
    pub fn copy_compare_ai_prompt(&mut self, target_niche: Option<String>, cx: &mut Context<Self>) {
        self.copy_compare_payload(true, target_niche, cx);
    }

    fn copy_compare_payload(
        &mut self,
        as_ai_prompt: bool,
        target_niche: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        self.clipboard_copy_seq = self.clipboard_copy_seq.wrapping_add(1);
        let copy_seq = self.clipboard_copy_seq;
        let count = videos.len();
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let brief = Self::assemble_compare_brief_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                        locale,
                    )?;
                    let body = if as_ai_prompt {
                        build_comparison_ai_prompt(&brief, target_niche.as_deref(), locale)
                    } else {
                        render_comparison_brief_markdown(&brief, locale)
                    };
                    Ok::<String, anyhow::Error>(body)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.clipboard_copy_seq != copy_seq {
                    return;
                }
                match result {
                    Ok(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        let msg: SharedString = if as_ai_prompt {
                            radar::toast_copied_compare_ai_prompt(store.locale, count).into()
                        } else {
                            radar::toast_copied_compare_brief_md(store.locale, count).into()
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Compare brief failed: {err:#}").into(),
                        });
                    }
                }
            });
        })
        .detach();
    }

    /// Exports the multi-video Topic Comparison Brief as `.md` or `.json` into Downloads (0 API quota).
    pub fn export_compare_brief(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let Some(videos) = self.prepare_compare_snapshot(cx) else {
            return;
        };
        let count = videos.len();
        let ext = if as_json { "json" } else { "md" };
        let format_label: SharedString = if as_json {
            SharedString::new_static("JSON")
        } else {
            SharedString::new_static("Markdown")
        };
        let paths = self.paths.clone();
        let notes = self.study_notes.clone();
        let active_mats = self.active_materials.clone();
        let active_ext = self.active_forensics.clone();
        let locale = self.locale;

        cx.spawn(async move |this, cx| {
            let payload_res = cx
                .background_executor()
                .spawn(async move {
                    let brief = Self::assemble_compare_brief_blocking(
                        &paths,
                        &videos,
                        &notes,
                        active_mats.as_ref(),
                        active_ext.as_ref(),
                        locale,
                    )?;
                    let body = if as_json {
                        serialize_comparison_brief_json(&brief)
                            .map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_comparison_brief_markdown(&brief, locale)
                    };
                    let written = write_text_export_file(&paths, "compare_brief", ext, &body);
                    Ok::<(String, Result<std::path::PathBuf, StorageError>), anyhow::Error>((
                        body, written,
                    ))
                })
                .await;

            match payload_res {
                Ok((_, Ok(dest_path))) => {
                    let _ = this.update(cx, |store, cx| {
                        store.last_compare_export_path = Some(dest_path.clone());
                        store.last_export_path = Some(dest_path.clone());
                        cx.emit(StoreEvent::CompareBriefExported {
                            path: dest_path,
                            video_count: count,
                            format_label,
                        });
                        cx.notify();
                    });
                }
                Ok((body, Err(write_err))) => {
                    let maybe_receiver = this
                        .update(cx, |store, cx| {
                            if cx.is_test() {
                                return None;
                            }
                            let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
                            let suggested = build_scoped_export_filename("compare_brief", ext, &ts);
                            let dir = store.paths.downloads_dir();
                            Some(cx.prompt_for_new_path(&dir, Some(&suggested)))
                        })
                        .ok()
                        .flatten();

                    if let Some(receiver) = maybe_receiver {
                        if let Ok(Ok(Some(chosen_path))) = receiver.await {
                            let chosen_clone = chosen_path.clone();
                            let save_res = cx
                                .background_executor()
                                .spawn(
                                    async move { write_text_export_to_path(&chosen_clone, &body) },
                                )
                                .await;
                            let _ = this.update(cx, |store, cx| match save_res {
                                Ok(()) => {
                                    store.last_compare_export_path = Some(chosen_path.clone());
                                    store.last_export_path = Some(chosen_path.clone());
                                    cx.emit(StoreEvent::CompareBriefExported {
                                        path: chosen_path,
                                        video_count: count,
                                        format_label,
                                    });
                                    cx.notify();
                                }
                                Err(save_err) => {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!("Compare export failed: {save_err:#}")
                                            .into(),
                                    });
                                }
                            });
                        }
                    } else {
                        let _ = this.update(cx, |_store, cx| {
                            cx.emit(StoreEvent::Notify {
                                kind: NotificationType::Error,
                                message: format!("Compare export failed: {write_err:#}").into(),
                            });
                        });
                    }
                }
                Err(err) => {
                    let _ = this.update(cx, |_store, cx| {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Compare export failed: {err:#}").into(),
                        });
                    });
                }
            }
        })
        .detach();
    }
}
