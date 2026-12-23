use super::{AppStore, NavTarget, StoreEvent};
use chrono::{Local, Utc};
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    briefing::{
        AtomSearchFilters, AtomSearchReport, generate_swipe_atom_id, render_atom_search_markdown,
    },
    export::build_scoped_export_filename,
    i18n::Locale,
    models::{
        PLATFORM_YOUTUBE, StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, VideoOutlier,
        VideoStudyNote,
    },
    niche_presets::contains_forbidden_emoji,
};
use outspike_storage::{
    StorageError,
    db::{
        delete_swipe_atom, get_cached_outlier_by_id, open_db, set_outlier_bookmarked,
        upsert_swipe_atom, upsert_video_study_note,
    },
    exporter::{write_text_export_file, write_text_export_to_path},
    thumb_cache::hydrate_existing_local_thumbnails,
};
use std::sync::Arc;

impl AppStore {
    pub fn next_swipe_atom_id(
        &mut self,
        kind: SwipeAtomKind,
        source_video_id: Option<&str>,
    ) -> String {
        self.swipe_id_seq = self.swipe_id_seq.wrapping_add(1);
        generate_swipe_atom_id(
            kind,
            source_video_id,
            Utc::now().timestamp(),
            self.swipe_id_seq,
        )
    }

    pub fn study_note_for(&self, video_id: &str) -> Option<&VideoStudyNote> {
        self.study_notes.get(video_id)
    }

    pub fn workflow_status_for(&self, video_id: &str) -> StudyWorkflowStatus {
        self.study_notes
            .get(video_id)
            .map_or(StudyWorkflowStatus::ToStudy, |n| n.workflow_status)
    }

    /// Returns `(total, to_study, adaptable, produced)` counts across all bookmarked videos.
    pub fn saved_status_counts(&self) -> (usize, usize, usize, usize) {
        let mut to_study = 0usize;
        let mut adaptable = 0usize;
        let mut produced = 0usize;
        for v in &self.bookmarked_outliers {
            match self.workflow_status_for(&v.video_id) {
                StudyWorkflowStatus::ToStudy => to_study += 1,
                StudyWorkflowStatus::Adaptable => adaptable += 1,
                StudyWorkflowStatus::Produced => produced += 1,
            }
        }
        (
            self.bookmarked_outliers.len(),
            to_study,
            adaptable,
            produced,
        )
    }

    /// Saves (inserts or updates) a single reusable viral building block in `swipe_atoms` (Step 3.3).
    pub fn save_swipe_atom(
        &mut self,
        mut atom: SwipeAtom,
        notify_toast: bool,
        cx: &mut Context<Self>,
    ) -> Result<SwipeAtom, String> {
        if atom.id.trim().is_empty() {
            atom.id = self.next_swipe_atom_id(atom.atom_kind, atom.source_video_id.as_deref());
        }
        if atom.platform.trim().is_empty() {
            PLATFORM_YOUTUBE.clone_into(&mut atom.platform);
        }
        atom.title_or_template = String::from(atom.title_or_template.trim());
        atom.content_body = String::from(atom.content_body.trim());
        atom.takeaway_note = String::from(atom.takeaway_note.trim());
        atom.tags = atom
            .tags
            .into_iter()
            .map(|t| t.trim().trim_start_matches('#').to_owned())
            .filter(|t| !t.is_empty())
            .collect();
        if atom.created_at_unix <= 0 {
            atom.created_at_unix = Utc::now().timestamp();
        }

        if atom.title_or_template.is_empty() {
            return Err(self
                .locale
                .pick(
                    "Title or formula must not be empty.",
                    "标题或填空母版不能为空。",
                )
                .to_owned());
        }
        if contains_forbidden_emoji(&atom.title_or_template)
            || contains_forbidden_emoji(&atom.content_body)
            || contains_forbidden_emoji(&atom.takeaway_note)
            || atom.tags.iter().any(|t| contains_forbidden_emoji(t))
        {
            return Err(self
                .locale
                .pick(
                    "Unicode emoji glyphs are prohibited by Outspike's Zero-Emoji policy.",
                    "系统零 Emoji 契约禁止写入 Unicode 表情符号。",
                )
                .to_owned());
        }

        let db_path = self.paths.sqlite_db_path();
        if let Ok(conn) = open_db(&db_path) {
            upsert_swipe_atom(&conn, &atom).map_err(|e| e.to_string())?;
        } else {
            return Err("Failed to open local SQLite database for swipe_atoms".to_owned());
        }

        self.swipe_atoms.retain(|existing| existing.id != atom.id);
        self.swipe_atoms.push(atom.clone());
        self.swipe_atoms.sort_by(|a, b| {
            b.created_at_unix
                .cmp(&a.created_at_unix)
                .then_with(|| a.id.cmp(&b.id))
        });

        cx.emit(StoreEvent::SwipeAtomsUpdated);
        if notify_toast {
            let msg: SharedString = match self.locale {
                Locale::En => format!(
                    "Saved [{}] to Atomic Swipe Library.",
                    atom.atom_kind.label(Locale::En)
                )
                .into(),
                Locale::ZhCn => format!(
                    "已保存「{}」到原子级爆款元件库。",
                    atom.atom_kind.label(Locale::ZhCn)
                )
                .into(),
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Success,
                message: msg,
            });
        }
        cx.notify();
        Ok(atom)
    }

    /// Removes an atom from `swipe_atoms` both in memory and in SQLite.
    pub fn delete_swipe_atom_by_id(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let before = self.swipe_atoms.len();
        self.swipe_atoms.retain(|a| a.id != id);
        let removed_mem = self.swipe_atoms.len() < before;

        let db_path = self.paths.sqlite_db_path();
        let target_id = id.to_owned();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = delete_swipe_atom(&conn, &target_id);
                }
            })
            .detach();

        if removed_mem {
            cx.emit(StoreEvent::SwipeAtomsUpdated);
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: self
                    .locale
                    .pick(
                        "Removed atom from Swipe Library.",
                        "已从爆款元件库删除该元件。",
                    )
                    .into(),
            });
            cx.notify();
        }
        removed_mem
    }

    /// Opens the cached source video referenced by a [`SwipeAtom`] at 0 API quota.
    pub fn open_source_video_from_swipe_atom(
        &mut self,
        video_id: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let found = self
            .all_cached_outliers
            .iter()
            .chain(self.bookmarked_outliers.iter())
            .find(|v| v.video_id == video_id)
            .cloned()
            .or_else(|| {
                let conn = open_db(&self.paths.sqlite_db_path()).ok()?;
                let item = get_cached_outlier_by_id(&conn, video_id).ok()??;
                let mut one = vec![item];
                hydrate_existing_local_thumbnails(&self.paths.thumb_cache_dir(), &mut one);
                one.into_iter().next()
            });

        if let Some(video) = found {
            self.active_nav = NavTarget::AllOutliers;
            self.active_custom_query = None;
            self.active_direct_banner = None;
            if !self
                .all_cached_outliers
                .iter()
                .any(|v| v.video_id == video.video_id)
            {
                self.all_cached_outliers.push(Arc::clone(&video));
            }
            self.recompute_visible_snapshot();
            self.apply_selected_video(Some(video), cx);
            cx.emit(StoreEvent::NavChanged(NavTarget::AllOutliers));
            cx.emit(StoreEvent::OpenInspectorRequested);
            cx.emit(StoreEvent::OutliersUpdated);
            cx.notify();
            true
        } else {
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: self
                    .locale
                    .pick(
                        "Source video is not in local cache; paste its ID in Cmd+K to inspect.",
                        "原视频不在本地缓存中，可在顶部 Cmd+K 粘贴视频 ID 重新直拆。",
                    )
                    .into(),
            });
            false
        }
    }

    /// Exports filtered [`SwipeAtom`] entries to Downloads as clean one-way `.md` or `.json`.
    pub fn export_swipe_atoms(
        &mut self,
        atoms: Vec<SwipeAtom>,
        kind_filter: Option<SwipeAtomKind>,
        tag_filter: Option<String>,
        query_filter: Option<String>,
        as_json: bool,
        cx: &mut Context<Self>,
    ) {
        if atoms.is_empty() {
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: self
                    .locale
                    .pick(
                        "No matching swipe atoms to export.",
                        "当前筛选下无可导出的爆款元件。",
                    )
                    .into(),
            });
            return;
        }
        let count = atoms.len();
        let ext = if as_json { "json" } else { "md" };
        let format_label: SharedString = if as_json {
            SharedString::new_static("JSON")
        } else {
            SharedString::new_static("Markdown")
        };
        let paths = self.paths.clone();
        let locale = self.locale;
        let report = AtomSearchReport {
            platform: PLATFORM_YOUTUBE.to_owned(),
            filters: AtomSearchFilters {
                kind: kind_filter.map(|k| k.as_code().to_owned()),
                tag: tag_filter,
                status: None,
                query: query_filter,
                limit: count,
            },
            total_matches: count,
            atoms,
            study_notes: Vec::new(),
            generated_at_unix: Utc::now().timestamp(),
        };

        cx.spawn(async move |this, cx| {
            let payload_res = cx
                .background_executor()
                .spawn(async move {
                    let body = if as_json {
                        serde_json::to_string_pretty(&report).map_err(|e| anyhow::anyhow!("{e}"))?
                    } else {
                        render_atom_search_markdown(&report, locale)
                    };
                    let written = write_text_export_file(&paths, "swipe_atoms", ext, &body);
                    Ok::<(String, Result<std::path::PathBuf, StorageError>), anyhow::Error>((
                        body, written,
                    ))
                })
                .await;

            match payload_res {
                Ok((_, Ok(dest_path))) => {
                    let _ = this.update(cx, |store, cx| {
                        store.last_swipe_export_path = Some(dest_path.clone());
                        store.last_export_path = Some(dest_path.clone());
                        cx.emit(StoreEvent::SwipeAtomsExported {
                            path: dest_path,
                            count,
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
                            let suggested = build_scoped_export_filename("swipe_atoms", ext, &ts);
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
                                    store.last_swipe_export_path = Some(chosen_path.clone());
                                    store.last_export_path = Some(chosen_path.clone());
                                    cx.emit(StoreEvent::SwipeAtomsExported {
                                        path: chosen_path,
                                        count,
                                        format_label,
                                    });
                                    cx.notify();
                                }
                                Err(save_err) => {
                                    cx.emit(StoreEvent::Notify {
                                        kind: NotificationType::Error,
                                        message: format!(
                                            "Swipe Library export failed: {save_err:#}"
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
                                message: format!("Swipe Library export failed: {write_err:#}")
                                    .into(),
                            });
                        });
                    }
                }
                Err(err) => {
                    let _ = this.update(cx, |_store, cx| {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("Swipe Library export failed: {err:#}").into(),
                        });
                    });
                }
            }
        })
        .detach();
    }

    /// Switches the Saved Bookmarks workflow status filter (`None` = All).
    pub fn set_saved_status_filter(
        &mut self,
        status: Option<StudyWorkflowStatus>,
        cx: &mut Context<Self>,
    ) {
        if self.saved_status_filter == status {
            return;
        }
        self.saved_status_filter = status;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Saves a creator's one-line takeaway note and workflow status for `video` with 0ms optimistic
    /// UI update and background SQLite persistence. Automatically bookmarks the video if a non-empty
    /// note or non-default workflow status (`Adaptable` / `Produced`) is set so the study note never
    /// disappears when transient scan cache expires.
    pub fn save_study_note(
        &mut self,
        video: &VideoOutlier,
        status: StudyWorkflowStatus,
        takeaway_note: &str,
        notify_toast: bool,
        cx: &mut Context<Self>,
    ) {
        let clean_note = takeaway_note.trim().to_owned();
        let existing_status = self.workflow_status_for(&video.video_id);
        let existing_note = self
            .study_notes
            .get(&video.video_id)
            .map_or("", |n| n.takeaway_note.as_str());
        let existing_tags = self
            .study_notes
            .get(&video.video_id)
            .map_or_default(|n| n.tags.clone());

        if existing_status == status && existing_note == clean_note {
            return;
        }

        let note_record = VideoStudyNote {
            video_id: video.video_id.clone(),
            workflow_status: status,
            takeaway_note: clean_note.clone(),
            tags: existing_tags,
            updated_at_unix: Utc::now().timestamp(),
        };

        if note_record.workflow_status == StudyWorkflowStatus::ToStudy
            && note_record.takeaway_note.is_empty()
            && note_record.tags.is_empty()
        {
            self.study_notes.remove(&video.video_id);
        } else {
            self.study_notes
                .insert(video.video_id.clone(), note_record.clone());
        }

        let auto_bookmarked = !video.is_bookmarked
            && (!clean_note.is_empty() || status != StudyWorkflowStatus::ToStudy);
        let mut updated_outlier_opt: Option<VideoOutlier> = None;

        if auto_bookmarked {
            let mut updated_record = video.clone();
            updated_record.is_bookmarked = true;
            let updated_arc = Arc::new(updated_record.clone());
            for slot in &mut self.all_cached_outliers {
                if slot.video_id == video.video_id {
                    *slot = Arc::clone(&updated_arc);
                }
            }
            for slot in &mut self.current_pack_outliers {
                if slot.video_id == video.video_id {
                    *slot = Arc::clone(&updated_arc);
                }
            }
            self.bookmarked_outliers
                .retain(|v| v.video_id != video.video_id);
            self.bookmarked_outliers.insert(0, Arc::clone(&updated_arc));
            if self
                .selected_video
                .as_ref()
                .is_some_and(|sel| sel.video_id == video.video_id)
            {
                self.selected_video = Some(updated_arc);
            }
            updated_outlier_opt = Some(updated_record);
        }

        self.study_notes_revision = self.study_notes_revision.wrapping_add(1);
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() && matches!(self.active_nav, NavTarget::SavedBookmarks) {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        cx.emit(StoreEvent::StudyNoteUpdated {
            video_id: video.video_id.clone().into(),
        });
        cx.emit(StoreEvent::OutliersUpdated);
        if notify_toast {
            let msg = if auto_bookmarked {
                match self.locale {
                    Locale::En => format!(
                        "Saved study note ({}) & added to Bookmarks.",
                        status.label(self.locale)
                    ),
                    Locale::ZhCn => format!(
                        "已保存复盘笔记（{}）并自动加入收藏。",
                        status.label(self.locale)
                    ),
                }
            } else {
                match self.locale {
                    Locale::En => format!("Updated study note ({}).", status.label(self.locale)),
                    Locale::ZhCn => format!("已更新复盘笔记（{}）。", status.label(self.locale)),
                }
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Success,
                message: msg.into(),
            });
        }
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    if let Some(ref bm) = updated_outlier_opt {
                        let _ = set_outlier_bookmarked(&conn, bm, true);
                    }
                    let _ = upsert_video_study_note(&conn, &note_record);
                }
            })
            .detach();
    }

    /// Toggles bookmark state on an outlier card (`Saved Bookmarks`) with 0ms optimistic UI update + async SQLite write.
    pub fn toggle_bookmark(&mut self, target: &VideoOutlier, cx: &mut Context<Self>) {
        let next_bookmarked = !target.is_bookmarked;
        let mut updated_record = target.clone();
        updated_record.is_bookmarked = next_bookmarked;
        let updated_arc = Arc::new(updated_record.clone());

        for slot in &mut self.all_cached_outliers {
            if slot.video_id == target.video_id {
                *slot = Arc::clone(&updated_arc);
            }
        }
        for slot in &mut self.current_pack_outliers {
            if slot.video_id == target.video_id {
                *slot = Arc::clone(&updated_arc);
            }
        }
        for prof in self.channel_dna_profiles.values_mut() {
            if prof
                .recent_uploads
                .iter()
                .any(|u| u.video_id == target.video_id)
            {
                for upload in &mut Arc::make_mut(prof).recent_uploads {
                    if upload.video_id == target.video_id {
                        upload.is_bookmarked = next_bookmarked;
                    }
                }
            }
        }

        if next_bookmarked {
            self.bookmarked_outliers
                .retain(|v| v.video_id != target.video_id);
            self.bookmarked_outliers.insert(0, Arc::clone(&updated_arc));
        } else {
            self.bookmarked_outliers
                .retain(|v| v.video_id != target.video_id);
        }

        if self
            .selected_video
            .as_ref()
            .is_some_and(|sel| sel.video_id == target.video_id)
        {
            self.selected_video = Some(Arc::clone(&updated_arc));
            cx.emit(StoreEvent::VideoSelected(self.selected_video.clone()));
        }

        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
        let toast_msg = if next_bookmarked {
            self.locale
                .pick("Saved outlier to Bookmarks.", "已收藏至爆款样板库。")
        } else {
            self.locale
                .pick("Removed from Saved Bookmarks.", "已从收藏库移除。")
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: toast_msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = set_outlier_bookmarked(&conn, &updated_record, next_bookmarked);
                }
            })
            .detach();
    }
}
