use super::{AppStore, NavTarget, PackScope, StoreEvent};
use gpui_kit::Context;
use outspike_core::models::{RadarMode, VideoOutlier};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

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

fn count_by_pack(pool: &[Arc<VideoOutlier>]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for item in pool {
        if !item.pack_id.is_empty() {
            *counts.entry(item.pack_id.clone()).or_insert(0) += 1;
        }
    }
    counts
}

impl AppStore {
    pub fn outlier_pool_count(&self) -> usize {
        self.outlier_pool.len()
    }

    pub fn fresh_pool_count(&self) -> usize {
        self.fresh_pool.len()
    }

    pub fn total_cached_count(&self) -> usize {
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_pool.len(),
            RadarMode::FreshBreakout => self.fresh_pool.len(),
        }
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

    /// Merges non-discovery videos (Watchlist RSS/deep sync, Creator Lab uploads, Direct `Cmd+K`
    /// video/channel inspect) into `known_outliers` without polluting `outlier_pool` or `fresh_pool`,
    /// while refreshing any existing entry if that video ID already belonged to a discovery pool.
    pub(super) fn merge_known_outliers(&mut self, fresh: &[Arc<VideoOutlier>]) {
        if fresh.is_empty() {
            return;
        }
        merge_outlier_vec(&mut self.known_outliers, fresh);
        for item in fresh {
            for slot in &mut self.outlier_pool {
                if slot.video_id == item.video_id {
                    *slot = Arc::clone(item);
                }
            }
            for slot in &mut self.fresh_pool {
                if slot.video_id == item.video_id {
                    *slot = Arc::clone(item);
                }
            }
        }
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
    }

    pub(super) fn recompute_pack_counts(&mut self) {
        self.outlier_pack_counts = count_by_pack(&self.outlier_pool);
        self.fresh_pack_counts = count_by_pack(&self.fresh_pool);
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
