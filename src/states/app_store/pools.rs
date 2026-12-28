use super::{AppStore, NavTarget, PackScope, StoreEvent};
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    i18n::tr::radar,
    models::{RadarMode, VideoOutlier},
};
use outspike_storage::db::{
    clear_hidden_videos, hide_video as db_hide_video, open_db, unhide_video as db_unhide_video,
    unhide_videos_batch as db_unhide_videos_batch,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

pub(super) enum HiddenVideoDbOp {
    Hide(String),
    Unhide(String),
    UnhideBatch(Vec<String>),
    ClearAll,
}

#[derive(Default)]
pub(super) struct HiddenVideoDbQueue {
    ops: VecDeque<HiddenVideoDbOp>,
    draining: bool,
}

fn merge_outlier_vec(target: &mut Vec<Arc<VideoOutlier>>, fresh: &[Arc<VideoOutlier>]) {
    if fresh.is_empty() {
        return;
    }
    let fresh_by_id: HashMap<&str, &Arc<VideoOutlier>> = fresh
        .iter()
        .map(|item| (item.video_id.as_str(), item))
        .collect();

    let mut merged: Vec<Arc<VideoOutlier>> = Vec::with_capacity(target.len() + fresh.len());
    let mut seen = HashSet::with_capacity(target.len() + fresh.len());

    for item in fresh {
        if seen.insert(item.video_id.clone()) {
            merged.push(Arc::clone(item));
        }
    }
    for existing in target.iter() {
        if seen.insert(existing.video_id.clone()) {
            if let Some(updated) = fresh_by_id.get(existing.video_id.as_str()) {
                merged.push(Arc::clone(updated));
            } else {
                merged.push(Arc::clone(existing));
            }
        }
    }
    *target = merged;
}

fn count_by_pack(
    pool: &[Arc<VideoOutlier>],
    hidden_video_ids: &HashSet<String>,
) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for item in pool {
        if !item.pack_id.is_empty() && !hidden_video_ids.contains(&item.video_id) {
            *counts.entry(item.pack_id.clone()).or_insert(0) += 1;
        }
    }
    counts
}

impl AppStore {
    pub fn outlier_pool_count(&self) -> usize {
        self.outlier_pool
            .iter()
            .filter(|v| !self.hidden_video_ids.contains(&v.video_id))
            .count()
    }

    pub fn fresh_pool_count(&self) -> usize {
        self.fresh_pool
            .iter()
            .filter(|v| !self.hidden_video_ids.contains(&v.video_id))
            .count()
    }

    pub fn total_cached_count(&self) -> usize {
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_pool_count(),
            RadarMode::FreshBreakout => self.fresh_pool_count(),
        }
    }

    pub(super) fn enqueue_hidden_db_op(&self, op: HiddenVideoDbOp, cx: &mut Context<Self>) {
        let should_spawn = {
            let mut q = self
                .hidden_db_queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            q.ops.push_back(op);
            if q.draining {
                false
            } else {
                q.draining = true;
                true
            }
        };
        if !should_spawn {
            return;
        }
        let queue = Arc::clone(&self.hidden_db_queue);
        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                let conn = match open_db(&db_path) {
                    Ok(c) => c,
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "HiddenVideoDbQueue failed to open SQLite; retaining queued mutations"
                        );
                        let mut q = queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        q.draining = false;
                        return;
                    }
                };
                loop {
                    let next_op = {
                        let mut q = queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if let Some(op) = q.ops.pop_front() {
                            op
                        } else {
                            q.draining = false;
                            break;
                        }
                    };
                    match next_op {
                        HiddenVideoDbOp::Hide(vid) => {
                            let _ = db_hide_video(&conn, &vid);
                        }
                        HiddenVideoDbOp::Unhide(vid) => {
                            let _ = db_unhide_video(&conn, &vid);
                        }
                        HiddenVideoDbOp::UnhideBatch(vids) => {
                            let _ = db_unhide_videos_batch(&conn, &vids);
                        }
                        HiddenVideoDbOp::ClearAll => {
                            let _ = clear_hidden_videos(&conn);
                        }
                    }
                }
            })
            .detach();
    }

    pub fn is_video_hidden(&self, video_id: &str) -> bool {
        self.hidden_video_ids.contains(video_id.trim())
    }

    pub fn hidden_videos_count(&self) -> usize {
        self.hidden_video_ids.len()
    }

    pub const fn visible_hidden_count(&self) -> usize {
        self.visible_hidden_ids.len()
    }

    pub fn set_show_hidden_videos(&mut self, show: bool, cx: &mut Context<Self>) {
        let next = show && !self.visible_hidden_ids.is_empty();
        if self.show_hidden_videos == next {
            return;
        }
        self.show_hidden_videos = next;
        let mut cmp_changed = false;
        if !next && !self.compare_selected_ids.is_empty() {
            let before = self.compare_selected_ids.len();
            self.compare_selected_ids
                .retain(|id| !self.hidden_video_ids.contains(id));
            cmp_changed = self.compare_selected_ids.len() != before;
        }
        self.recompute_visible_snapshot();
        if !self.is_video_detail_open() && !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        if cmp_changed {
            cx.emit(StoreEvent::CompareSelectionChanged);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn toggle_show_hidden_videos(&mut self, cx: &mut Context<Self>) {
        self.set_show_hidden_videos(!self.show_hidden_videos, cx);
    }

    /// Persistently hides a single video card across every channel, feed, table, and future scan.
    pub fn hide_video(
        &mut self,
        video_id: &str,
        title_hint: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let clean_id = video_id.trim().to_owned();
        if clean_id.is_empty() || !self.hidden_video_ids.insert(clean_id.clone()) {
            return false;
        }

        let resolved_title = title_hint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                self.known_outliers
                    .iter()
                    .find(|v| v.video_id == clean_id)
                    .map(|v| v.title.clone())
            })
            .unwrap_or_else(|| clean_id.clone());

        let prev_cmp_len = self.compare_selected_ids.len();
        self.compare_selected_ids.retain(|id| id != &clean_id);
        let cmp_changed = self.compare_selected_ids.len() != prev_cmp_len;

        // If hiding the video currently open in Focused Video Detail Studio, step to sibling or return to list.
        let mut detail_closed = false;
        if let NavTarget::VideoDetail(ref cur_vid) = self.active_nav
            && cur_vid.as_ref() == clean_id
        {
            let next_sibling_id = self
                .detail_context_ids
                .iter()
                .position(|id| id == &clean_id)
                .and_then(|pos| {
                    self.detail_context_ids
                        .iter()
                        .skip(pos + 1)
                        .find(|id| !self.hidden_video_ids.contains(id.as_str()))
                        .or_else(|| {
                            self.detail_context_ids[..pos]
                                .iter()
                                .rev()
                                .find(|id| !self.hidden_video_ids.contains(id.as_str()))
                        })
                        .cloned()
                });
            self.detail_context_ids.retain(|id| id != &clean_id);
            if let Some(next_id) = next_sibling_id
                && let Some(next_video) = self.resolve_in_memory_video_by_id(&next_id)
            {
                self.apply_selected_video(Some(Arc::clone(&next_video)), cx);
                let next_nav = NavTarget::VideoDetail(next_video.video_id.clone().into());
                self.active_nav = next_nav.clone();
                cx.emit(StoreEvent::NavChanged(next_nav));
            } else {
                detail_closed = self.close_video_detail(cx);
            }
        } else {
            self.detail_context_ids.retain(|id| id != &clean_id);
        }

        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        if !self.is_video_detail_open() && !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        if cmp_changed {
            cx.emit(StoreEvent::CompareSelectionChanged);
        }
        if !detail_closed {
            cx.emit(StoreEvent::OutliersUpdated);
        }
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: SharedString::from(radar::toast_video_hidden(self.locale, &resolved_title)),
        });
        cx.notify();

        self.enqueue_hidden_db_op(HiddenVideoDbOp::Hide(clean_id), cx);
        true
    }

    /// Restores a single previously hidden video card across all channels and views.
    pub fn unhide_video(
        &mut self,
        video_id: &str,
        title_hint: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let clean_id = video_id.trim().to_owned();
        if clean_id.is_empty() || !self.hidden_video_ids.remove(&clean_id) {
            return false;
        }

        let resolved_title = title_hint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                self.known_outliers
                    .iter()
                    .find(|v| v.video_id == clean_id)
                    .map(|v| v.title.clone())
            })
            .unwrap_or_else(|| clean_id.clone());

        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        if !self.is_video_detail_open() && !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        cx.emit(StoreEvent::OutliersUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: SharedString::from(radar::toast_video_restored(self.locale, &resolved_title)),
        });
        cx.notify();

        self.enqueue_hidden_db_op(HiddenVideoDbOp::Unhide(clean_id), cx);
        true
    }

    /// Toggles hidden state for a single video card. Returns the new `is_hidden` boolean.
    pub fn toggle_hide_video(
        &mut self,
        video_id: &str,
        title_hint: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_video_hidden(video_id) {
            self.unhide_video(video_id, title_hint, cx);
            false
        } else {
            self.hide_video(video_id, title_hint, cx);
            true
        }
    }

    /// Restores a specific batch of hidden video IDs (e.g. all hidden items in the active view or channel).
    pub fn restore_hidden_videos_batch(
        &mut self,
        video_ids: &[String],
        cx: &mut Context<Self>,
    ) -> usize {
        let mut to_restore = Vec::new();
        for raw in video_ids {
            let clean = raw.trim();
            if !clean.is_empty() && self.hidden_video_ids.remove(clean) {
                to_restore.push(clean.to_owned());
            }
        }
        let restored = to_restore.len();
        if restored == 0 {
            return 0;
        }

        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        if !self.is_video_detail_open() && !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        cx.emit(StoreEvent::OutliersUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: SharedString::from(radar::toast_hidden_restored_batch(self.locale, restored)),
        });
        cx.notify();

        self.enqueue_hidden_db_op(HiddenVideoDbOp::UnhideBatch(to_restore), cx);
        restored
    }

    /// Restores all hidden video cards belonging to the current list view / channel filter.
    pub fn restore_visible_hidden_videos(&mut self, cx: &mut Context<Self>) -> usize {
        let ids = self.visible_hidden_ids.clone();
        self.restore_hidden_videos_batch(&ids, cx)
    }

    /// Restores every hidden video card globally across the entire application (`Settings -> General`).
    pub fn clear_all_hidden_videos(&mut self, cx: &mut Context<Self>) -> usize {
        let count = self.hidden_video_ids.len();
        if count == 0 {
            return 0;
        }
        self.hidden_video_ids.clear();
        self.show_hidden_videos = false;
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        if !self.is_video_detail_open() && !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        cx.emit(StoreEvent::OutliersUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: SharedString::from(radar::toast_hidden_restored_batch(self.locale, count)),
        });
        cx.notify();

        self.enqueue_hidden_db_op(HiddenVideoDbOp::ClearAll, cx);
        count
    }

    pub fn pack_hit_count_for_mode(&self, mode: RadarMode, pack_id: &str) -> usize {
        match mode {
            RadarMode::Outlier => self.outlier_pack_counts.get(pack_id).copied().unwrap_or(0),
            RadarMode::FreshBreakout => self.fresh_pack_counts.get(pack_id).copied().unwrap_or(0),
        }
    }

    pub fn pack_hit_count(&self, pack_id: &str) -> usize {
        self.pack_hit_count_for_mode(self.radar_mode, pack_id)
    }

    pub(super) fn pool_for_mode(&self, mode: RadarMode) -> &[Arc<VideoOutlier>] {
        match mode {
            RadarMode::Outlier => &self.outlier_pool,
            RadarMode::FreshBreakout => &self.fresh_pool,
        }
    }

    fn sync_bookmarked_and_selected_from_fresh(&mut self, fresh: &[Arc<VideoOutlier>]) {
        if fresh.is_empty() {
            return;
        }
        let fresh_by_id: HashMap<&str, &Arc<VideoOutlier>> = fresh
            .iter()
            .map(|item| (item.video_id.as_str(), item))
            .collect();

        for slot in &mut self.bookmarked_outliers {
            if let Some(item) = fresh_by_id.get(slot.video_id.as_str()) {
                let mut updated = (***item).clone();
                updated.is_bookmarked = true;
                if updated.local_thumb_path.is_none() {
                    updated.local_thumb_path.clone_from(&slot.local_thumb_path);
                }
                *slot = Arc::new(updated);
            }
        }
        if let Some(ref sel) = self.selected_video
            && let Some(item) = fresh_by_id.get(sel.video_id.as_str())
        {
            let mut updated = (***item).clone();
            if sel.is_bookmarked {
                updated.is_bookmarked = true;
            }
            if updated.local_thumb_path.is_none() {
                updated.local_thumb_path.clone_from(&sel.local_thumb_path);
            }
            self.selected_video = Some(Arc::new(updated));
        }
    }

    /// Merges non-discovery videos (Watchlist RSS/deep sync, Creator Lab uploads, Direct `Cmd+K`
    /// video/channel inspect) into `known_outliers` without polluting `outlier_pool` or `fresh_pool`,
    /// while refreshing any existing entry in `O(F + P)` if that video ID already belonged to a discovery pool.
    pub(super) fn merge_known_outliers(&mut self, fresh: &[Arc<VideoOutlier>]) {
        if fresh.is_empty() {
            return;
        }
        merge_outlier_vec(&mut self.known_outliers, fresh);
        let fresh_by_id: HashMap<&str, &Arc<VideoOutlier>> = fresh
            .iter()
            .map(|item| (item.video_id.as_str(), item))
            .collect();
        for slot in &mut self.outlier_pool {
            if let Some(item) = fresh_by_id.get(slot.video_id.as_str()) {
                *slot = Arc::clone(item);
            }
        }
        for slot in &mut self.fresh_pool {
            if let Some(item) = fresh_by_id.get(slot.video_id.as_str()) {
                *slot = Arc::clone(item);
            }
        }
        self.sync_bookmarked_and_selected_from_fresh(fresh);
    }

    /// Merges discovery scan results strictly into `mode`'s isolated pool (`outlier_pool` vs `fresh_pool`)
    /// plus `known_outliers`.
    pub(super) fn merge_scanned_outliers_for_mode(
        &mut self,
        mode: RadarMode,
        fresh: &[Arc<VideoOutlier>],
    ) {
        if fresh.is_empty() {
            return;
        }
        match mode {
            RadarMode::Outlier => merge_outlier_vec(&mut self.outlier_pool, fresh),
            RadarMode::FreshBreakout => merge_outlier_vec(&mut self.fresh_pool, fresh),
        }
        merge_outlier_vec(&mut self.known_outliers, fresh);
        self.sync_bookmarked_and_selected_from_fresh(fresh);
    }

    pub(super) fn recompute_pack_counts(&mut self) {
        self.outlier_pack_counts = count_by_pack(&self.outlier_pool, &self.hidden_video_ids);
        self.fresh_pack_counts = count_by_pack(&self.fresh_pool, &self.hidden_video_ids);
    }

    /// Updates an in-place modified record (e.g. bookmark toggle or hydrated thumbnail path)
    /// across all active pools so every view sees the latest `Arc<VideoOutlier>`.
    pub(super) fn replace_video_across_pools(&mut self, updated: &Arc<VideoOutlier>) -> bool {
        let mut hit = false;
        let vid = updated.video_id.as_str();
        for pool in [
            &mut self.outlier_pool,
            &mut self.fresh_pool,
            &mut self.known_outliers,
            &mut self.current_pack_outliers,
        ] {
            for slot in pool {
                if slot.video_id == vid {
                    *slot = Arc::clone(updated);
                    hit = true;
                }
            }
        }
        hit
    }

    /// Seeds synthetic outlier fixtures into the active `radar_mode`'s isolated discovery pool
    /// with background network dialing disabled.
    pub fn seed_test_outliers(&mut self, outliers: &[Arc<VideoOutlier>], cx: &mut Context<Self>) {
        self.seed_test_outliers_for_mode(self.radar_mode, outliers, cx);
    }

    /// Seeds synthetic outlier fixtures into an explicit `RadarMode` discovery pool (`Outlier` vs `FreshBreakout`)
    /// with background network dialing disabled.
    pub fn seed_test_outliers_for_mode(
        &mut self,
        mode: RadarMode,
        outliers: &[Arc<VideoOutlier>],
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        self.merge_scanned_outliers_for_mode(mode, outliers);
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        let next = self.visible_outliers.front().cloned();
        self.apply_selected_video(next, cx);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Left sidebar primary navigation (`OutlierScout` / `FreshBreakouts` / `ChannelWatchlist` /
    /// `SavedBookmarks` / `SwipeLibrary` / `RecentLookups`).
    pub fn select_discover_nav(&mut self, nav: NavTarget, cx: &mut Context<Self>) {
        let mut mode_switched = false;
        let mut next_view_mode = self.radar_view_mode;
        match &nav {
            NavTarget::OutlierScout => {
                self.active_custom_query = None;
                self.active_direct_banner = None;
                if self.radar_mode != RadarMode::Outlier {
                    let shared_kw = self.filters.keyword.clone();
                    self.fresh_mode_filters = self.filters.clone();
                    self.radar_mode = RadarMode::Outlier;
                    let mut restored = self.outlier_mode_filters.clone();
                    restored.keyword = shared_kw;
                    self.filters = restored;
                    mode_switched = true;
                }
                if let PackScope::Pack(ref pid) = self.outlier_scope {
                    self.active_pack_id = pid.clone();
                }
                next_view_mode = self.outlier_view_mode;
            }
            NavTarget::FreshBreakouts => {
                self.active_custom_query = None;
                self.active_direct_banner = None;
                if self.radar_mode != RadarMode::FreshBreakout {
                    let shared_kw = self.filters.keyword.clone();
                    self.outlier_mode_filters = self.filters.clone();
                    self.radar_mode = RadarMode::FreshBreakout;
                    let mut restored = self.fresh_mode_filters.clone();
                    restored.keyword = shared_kw;
                    self.filters = restored;
                    mode_switched = true;
                }
                if let PackScope::Pack(ref pid) = self.fresh_scope {
                    self.active_pack_id = pid.clone();
                }
                next_view_mode = self.fresh_view_mode;
            }
            NavTarget::ChannelWatchlist | NavTarget::SavedBookmarks => {
                next_view_mode = self.non_discovery_view_mode;
            }
            NavTarget::CreatorLab(_)
            | NavTarget::RecentLookups
            | NavTarget::SwipeLibrary
            | NavTarget::VideoDetail(_) => {}
        }

        let view_mode_changed = self.radar_view_mode != next_view_mode;
        self.radar_view_mode = next_view_mode;
        self.show_hidden_videos = false;
        self.active_nav = nav.clone();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        if mode_switched {
            cx.emit(StoreEvent::FiltersSynced);
        }
        if view_mode_changed {
            cx.emit(StoreEvent::ViewModeChanged(self.radar_view_mode));
        }
        cx.emit(StoreEvent::NavChanged(nav));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }
}
