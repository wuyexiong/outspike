use super::{AppStore, NavTarget, StoreEvent};
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    i18n::tr::inspector,
    models::{RecentLookupKind, SourceMode, VideoOutlier},
    scoring::format_duration,
};
use outspike_storage::{
    db::{get_cached_outlier_by_id, open_db},
    thumb_cache::hydrate_existing_local_thumbnails,
};
use std::collections::HashSet;
use std::sync::Arc;

impl AppStore {
    /// Returns `true` when the workspace is currently presenting the full-width `Focused Video Detail Studio`.
    pub const fn is_video_detail_open(&self) -> bool {
        matches!(self.active_nav, NavTarget::VideoDetail(_))
    }

    /// Returns the active list navigation target (or `detail_return_nav` while inside `NavTarget::VideoDetail`).
    pub fn effective_list_nav(&self) -> &NavTarget {
        if self.is_video_detail_open() {
            &self.detail_return_nav
        } else {
            &self.active_nav
        }
    }

    fn build_default_detail_context_ids(&self, target_video_id: &str) -> Vec<String> {
        let mut ids: Vec<String> = match self.effective_list_nav() {
            NavTarget::CreatorLab(cid) => {
                self.channel_dna_profiles
                    .get(cid.as_ref())
                    .map_or_else(Vec::new, |p| {
                        p.recent_uploads
                            .iter()
                            .filter(|u| {
                                u.video_id == target_video_id
                                    || !self.hidden_video_ids.contains(&u.video_id)
                            })
                            .map(|u| u.video_id.clone())
                            .collect()
                    })
            }
            NavTarget::RecentLookups => self
                .recent_lookups
                .iter()
                .filter(|e| e.lookup_kind == RecentLookupKind::Video)
                .map(|e| e.target_value.clone())
                .collect(),
            NavTarget::SwipeLibrary => {
                let mut seen = HashSet::new();
                self.swipe_atoms
                    .iter()
                    .filter_map(|a| a.source_video_id.as_ref())
                    .filter(|vid| seen.insert((*vid).clone()))
                    .cloned()
                    .collect()
            }
            NavTarget::OutlierScout
            | NavTarget::FreshBreakouts
            | NavTarget::SavedBookmarks
            | NavTarget::ChannelWatchlist
            | NavTarget::VideoDetail(_) => self
                .visible_outliers
                .iter()
                .map(|v| v.video_id.clone())
                .collect(),
        };

        if !target_video_id.is_empty() && !ids.iter().any(|id| id == target_video_id) {
            ids.insert(0, target_video_id.to_owned());
        }
        ids
    }

    /// Opens `video` in the full-width `Focused Video Detail Studio`, snapshotting the originating
    /// list route (`detail_return_nav`) and batch sibling IDs for `J / K` prev/next stepping.
    pub fn open_video_detail(&mut self, video: Arc<VideoOutlier>, cx: &mut Context<Self>) {
        self.open_video_detail_with_context(video, None, cx);
    }

    /// Opens `video` in the full-width `Focused Video Detail Studio` with an optional caller-provided
    /// ordered batch list (e.g., Creator Lab's sorted Packaging Wall).
    pub fn open_video_detail_with_context(
        &mut self,
        video: Arc<VideoOutlier>,
        context_ids: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.active_nav, NavTarget::VideoDetail(_)) {
            self.detail_return_nav = self.active_nav.clone();
        }
        let vid = video.video_id.clone();
        if let Some(mut explicit) = context_ids {
            if !vid.is_empty() && !explicit.iter().any(|id| id == &vid) {
                explicit.insert(0, vid.clone());
            }
            self.detail_context_ids = explicit;
        } else if !matches!(self.active_nav, NavTarget::VideoDetail(_))
            || !self.detail_context_ids.iter().any(|id| id == &vid)
        {
            self.detail_context_ids = self.build_default_detail_context_ids(&vid);
        }

        let same_selected = self
            .selected_video
            .as_ref()
            .is_some_and(|cur| cur.video_id == vid);
        if !same_selected {
            self.apply_selected_video(Some(video), cx);
        }

        let next_nav = NavTarget::VideoDetail(vid.into());
        if self.active_nav != next_nav {
            self.active_nav = next_nav.clone();
            cx.emit(StoreEvent::NavChanged(next_nav));
        }
        cx.emit(StoreEvent::OpenInspectorRequested);
        cx.notify();
    }

    /// Closes the full-width `Focused Video Detail Studio` and restores `detail_return_nav`
    /// with zero scroll-offset or filter loss on the underlying list view.
    pub fn close_video_detail(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_video_detail_open() {
            return false;
        }
        let return_to = match &self.detail_return_nav {
            NavTarget::VideoDetail(_) => NavTarget::OutlierScout,
            other => other.clone(),
        };
        self.active_nav = return_to.clone();
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::NavChanged(return_to));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
        true
    }

    /// Toggles the full-width `Focused Video Detail Studio` (`Cmd+I` / `Ctrl+I` / TopBar toggle):
    /// closes detail view if currently open, or opens detail view if a `selected_video` is available.
    pub fn toggle_video_detail(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_video_detail_open() {
            return self.close_video_detail(cx);
        }
        if let Some(sel) = self.selected_video.clone() {
            self.open_video_detail(sel, cx);
            return true;
        }
        if let Some(first) = self.visible_outliers.front().cloned() {
            self.open_video_detail(first, cx);
            return true;
        }
        false
    }

    /// Returns `(1-based current index, total count)` within `detail_context_ids` for the active detail video.
    pub fn detail_batch_position(&self) -> (usize, usize) {
        let Some(ref sel) = self.selected_video else {
            return (0, 0);
        };
        if let Some(pos) = self
            .detail_context_ids
            .iter()
            .position(|id| id == &sel.video_id)
        {
            (pos + 1, self.detail_context_ids.len())
        } else {
            (1, 1)
        }
    }

    pub fn can_step_detail_prev(&self) -> bool {
        let (pos, total) = self.detail_batch_position();
        total > 1 && pos > 1
    }

    pub fn can_step_detail_next(&self) -> bool {
        let (pos, total) = self.detail_batch_position();
        total > 1 && pos > 0 && pos < total
    }

    pub(super) fn resolve_in_memory_video_by_id(
        &self,
        video_id: &str,
    ) -> Option<Arc<VideoOutlier>> {
        if let Some(v) = self
            .visible_outliers_arc
            .iter()
            .find(|v| v.video_id == video_id)
            .or_else(|| self.known_outliers.iter().find(|v| v.video_id == video_id))
            .or_else(|| self.outlier_pool.iter().find(|v| v.video_id == video_id))
            .or_else(|| self.fresh_pool.iter().find(|v| v.video_id == video_id))
            .or_else(|| {
                self.bookmarked_outliers
                    .iter()
                    .find(|v| v.video_id == video_id)
            })
            .or_else(|| {
                self.current_pack_outliers
                    .iter()
                    .find(|v| v.video_id == video_id)
            })
        {
            return Some(Arc::clone(v));
        }
        for prof in self.channel_dna_profiles.values() {
            if let Some(found) = prof.recent_uploads.iter().find(|u| u.video_id == video_id) {
                return Some(Arc::new(found.clone()));
            }
        }
        None
    }

    fn spawn_sqlite_detail_fallback(
        &mut self,
        target_id: String,
        keep_detail_open: bool,
        cx: &mut Context<Self>,
    ) {
        let db_path = self.paths.sqlite_db_path();
        let thumb_dir = self.paths.thumb_cache_dir();
        let clear_epoch = self.current_cache_clear_epoch();
        let expected_gen = self.materials_generation;
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let conn = open_db(&db_path).ok()?;
                    let item = get_cached_outlier_by_id(&conn, &target_id).ok()??;
                    let mut one = vec![item];
                    hydrate_existing_local_thumbnails(&thumb_dir, &mut one);
                    one.into_iter().next()
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.current_cache_clear_epoch() != clear_epoch
                    || store.materials_generation != expected_gen
                {
                    return;
                }
                if let Some(target_video) = loaded {
                    store.merge_known_outliers(std::slice::from_ref(&target_video));
                    store.apply_selected_video(Some(Arc::clone(&target_video)), cx);
                    if keep_detail_open && store.is_video_detail_open() {
                        let next_nav = NavTarget::VideoDetail(target_video.video_id.clone().into());
                        store.active_nav = next_nav.clone();
                        cx.emit(StoreEvent::NavChanged(next_nav));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Steps backward (`delta = -1`, `K`) or forward (`delta = 1`, `J`) across `detail_context_ids`
    /// without leaving the Focused Video Detail Studio.
    pub fn step_detail_video(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some(ref sel) = self.selected_video else {
            return false;
        };
        let Some(cur_ix) = self
            .detail_context_ids
            .iter()
            .position(|id| id == &sel.video_id)
        else {
            return false;
        };
        let Some(next_ix) = cur_ix.checked_add_signed(delta) else {
            return false;
        };
        let Some(target_id) = self.detail_context_ids.get(next_ix).cloned() else {
            return false;
        };
        let Some(target_video) = self.resolve_in_memory_video_by_id(&target_id) else {
            let keep_open = self.is_video_detail_open();
            self.spawn_sqlite_detail_fallback(target_id, keep_open, cx);
            return true;
        };

        self.apply_selected_video(Some(Arc::clone(&target_video)), cx);
        if self.is_video_detail_open() {
            let next_nav = NavTarget::VideoDetail(target_video.video_id.clone().into());
            self.active_nav = next_nav.clone();
            cx.emit(StoreEvent::NavChanged(next_nav));
        }
        cx.notify();
        true
    }

    /// Capability #6d: Direct 0-search-quota inspection when clicking any historical upload bar
    /// (`#1..#15`) in Tab 1's 15-upload channel baseline chart.
    pub fn inspect_channel_upload_bar(&mut self, video_id: &str, cx: &mut Context<Self>) -> bool {
        let target_id = video_id.trim();
        if target_id.is_empty() {
            return false;
        }
        if self
            .selected_video
            .as_ref()
            .is_some_and(|v| v.video_id == target_id)
        {
            return false;
        }

        // 1. 0-quota instant RAM hit (zero foreground SQLite I/O)
        if let Some(cached) = self.resolve_in_memory_video_by_id(target_id) {
            self.open_video_detail(cached, cx);
            return true;
        }

        // 2. Live BYOK single-video direct lookup (2-4 quota units, 0 expensive search.list quota)
        if self.auto_network_fetch && self.has_api_key {
            self.inspect_video_by_id(target_id, false, cx);
            return true;
        }

        // 3. Offline / zero-key instant synthesis from the parent video's `recent_uploads` baseline
        let Some(parent) = self.selected_video.clone() else {
            return false;
        };
        let Some(upload) = parent
            .recent_uploads
            .iter()
            .find(|u| u.video_id == target_id)
            .cloned()
        else {
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: SharedString::new_static(inspector::empty_select_outlier(self.locale)),
            });
            return false;
        };

        let median = parent.median_views.max(1);
        let mult = (upload.views as f64 / median as f64 * 10.0).round() / 10.0;
        let v_to_subs = if parent.subs > 0 {
            (upload.views as f64 / parent.subs as f64 * 10.0).round() / 10.0
        } else {
            0.0
        };
        let dur_sec = upload.duration_sec.max(180);
        let synthesized = Arc::new(VideoOutlier {
            video_id: upload.video_id.clone(),
            url: format!("https://www.youtube.com/watch?v={}", upload.video_id),
            title: upload.title,
            description: String::new(),
            channel_id: parent.channel_id.clone(),
            channel_title: parent.channel_title.clone(),
            channel_handle: parent.channel_handle.clone(),
            channel_url: parent.channel_url.clone(),
            published_at: upload.published_at,
            age_days: 14.0,
            age_hours: 336.0,
            duration_sec: dur_sec,
            duration_fmt: format_duration(dur_sec),
            views: upload.views,
            likes: 0,
            comments: 0,
            views_per_day: upload.views / 14,
            views_per_hour: upload.views / 336,
            thumbnail_url: format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", upload.video_id),
            local_thumb_path: None,
            pack_id: parent.pack_id.clone(),
            lane_label: parent.lane_label.clone(),
            matched_query: parent.matched_query.clone(),
            source_mode: SourceMode::Mined,
            content_style: parent.content_style,
            subs: parent.subs,
            channel_video_count: parent.channel_video_count,
            median_views: parent.median_views,
            recent_longform_count: parent.recent_longform_count,
            outlier_multiplier: mult,
            velocity_multiplier: mult,
            views_to_subs: v_to_subs,
            is_consistent_winner: parent.is_consistent_winner,
            effective_outlier_score: mult,
            teardown_priority_score: mult,
            recent_uploads: parent.recent_uploads.clone(),
            is_bookmarked: false,
        });
        self.merge_known_outliers(std::slice::from_ref(&synthesized));
        self.open_video_detail(synthesized, cx);
        true
    }
}
