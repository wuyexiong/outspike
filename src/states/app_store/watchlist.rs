use super::{AppStore, NavTarget, StoreEvent, watchlist_jobs::WatchlistDbOp};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    i18n::tr::watchlist as tr_wl,
    models::{FilterSpec, SortBy, VideoOutlier, WatchedChannel, WatchlistDurationMode},
    niche_presets::contains_forbidden_emoji,
    watchlist::{ChannelHealthReport, diagnose_watchlist_channel_health},
};
use outspike_storage::{
    exporter::write_text_export_file,
    watchlist_io::{
        WatchlistImportEntry, assign_channels_to_group_deduped, curated_seed_entries_for_groups,
        merge_existing_watchlist_channels_only, merge_resolved_watchlist_channels,
        parse_watchlist_import_text, serialize_watchlist_json, serialize_watchlist_txt,
    },
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

impl AppStore {
    /// Returns `(named_groups_with_counts, ungrouped_count)` sorted case-insensitively.
    pub fn watchlist_groups_summary(&self) -> (Vec<(String, usize)>, usize) {
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut ungrouped = 0usize;
        for ch in &self.watched_channels {
            let grp = ch.normalized_group();
            if grp.is_empty() {
                ungrouped += 1;
            } else {
                *counts.entry(grp.to_owned()).or_insert(0) += 1;
            }
        }
        let mut named: Vec<(String, usize)> = counts.into_iter().collect();
        named.sort_by(|a, b| {
            a.0.to_ascii_lowercase()
                .cmp(&b.0.to_ascii_lowercase())
                .then_with(|| a.0.cmp(&b.0))
        });
        (named, ungrouped)
    }

    pub fn channel_matches_watchlist_group(&self, ch: &WatchedChannel) -> bool {
        match self.watchlist_group_filter.as_deref() {
            None => true,
            Some(target) => ch.normalized_group() == target.trim(),
        }
    }

    pub fn watchlist_filtered_channels(&self) -> Vec<WatchedChannel> {
        self.watched_channels
            .iter()
            .filter(|ch| self.channel_matches_watchlist_group(ch))
            .cloned()
            .collect()
    }

    pub const fn is_watchlist_roster_collapsed(&self) -> bool {
        self.settings.window.watchlist_roster_collapsed
    }

    pub fn set_watchlist_roster_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if self.settings.window.watchlist_roster_collapsed == collapsed {
            return;
        }
        self.settings.window.watchlist_roster_collapsed = collapsed;
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.notify();
    }

    pub fn toggle_watchlist_roster_collapsed(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.window.watchlist_roster_collapsed;
        self.set_watchlist_roster_collapsed(next, cx);
    }

    pub fn watchlist_focused_channel(&self) -> Option<&WatchedChannel> {
        let fcid = self.watchlist_focused_channel_id.as_deref()?;
        self.watched_channels
            .iter()
            .find(|ch| ch.channel_id == fcid)
    }

    /// Focuses the right-hand Watchlist video stream on a single tracked creator (`None` restores full group stream).
    pub fn set_watchlist_focused_channel(
        &mut self,
        channel_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let normalized = channel_id.map(|id| id.trim().to_owned()).filter(|id| {
            !id.is_empty() && self.watched_channels.iter().any(|c| c.channel_id == *id)
        });
        if self.watchlist_focused_channel_id == normalized {
            return;
        }
        self.watchlist_focused_channel_id = normalized;
        self.show_hidden_videos = false;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Toggles single-creator focus on the right-hand Watchlist video stream when clicking a left-roster channel row.
    pub fn toggle_watchlist_focused_channel(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let clean = channel_id.trim();
        let next = if self.watchlist_focused_channel_id.as_deref() == Some(clean) {
            None
        } else {
            Some(clean.to_owned())
        };
        self.set_watchlist_focused_channel(next, cx);
    }

    fn reconcile_watchlist_group_and_focus(&mut self) {
        if let Some(ref target) = self.watchlist_group_filter {
            let wanted = target.trim();
            let has_any = self
                .watched_channels
                .iter()
                .any(|ch| ch.normalized_group() == wanted);
            if !has_any {
                self.watchlist_group_filter = None;
            }
        }
        if let Some(ref fcid) = self.watchlist_focused_channel_id {
            let valid = self
                .watched_channels
                .iter()
                .any(|ch| ch.channel_id == *fcid && self.channel_matches_watchlist_group(ch));
            if !valid {
                self.watchlist_focused_channel_id = None;
            }
        }
    }

    pub(super) fn compute_watchlist_visible_outliers(
        &self,
        base_spec: &FilterSpec,
    ) -> Vec<Arc<VideoOutlier>> {
        let mut watched_ids: HashSet<&str> = HashSet::new();
        let mut watched_handles_lower: HashSet<String> = HashSet::new();
        let focused_cid = self.watchlist_focused_channel_id.as_deref();
        for ch in self
            .watched_channels
            .iter()
            .filter(|c| self.channel_matches_watchlist_group(c))
            .filter(|c| focused_cid.is_none_or(|fcid| c.channel_id == fcid))
        {
            if !ch.is_handle_stub() && !ch.channel_id.trim().is_empty() {
                watched_ids.insert(ch.channel_id.as_str());
            }
            if ch.channel_handle.trim().starts_with('@') {
                watched_handles_lower.insert(ch.channel_handle.trim().to_ascii_lowercase());
            } else if ch.is_handle_stub() {
                watched_handles_lower.insert(ch.channel_id.trim().to_ascii_lowercase());
            }
        }
        let watched_pool: Vec<Arc<VideoOutlier>> = self
            .known_outliers
            .iter()
            .filter(|v| {
                watched_ids.contains(v.channel_id.as_str())
                    || (v.channel_handle.trim().starts_with('@')
                        && watched_handles_lower
                            .contains(&v.channel_handle.trim().to_ascii_lowercase()))
            })
            .filter(|v| {
                self.watchlist_duration_mode
                    .matches_video(v.duration_sec, &v.title)
            })
            .filter(|v| {
                self.watchlist_window_days
                    .is_none_or(|max_d| v.effective_age_hours() <= f64::from(max_d) * 24.0)
            })
            .cloned()
            .collect();
        let mut wl_spec = base_spec.clone();
        wl_spec.sort_by = self.watchlist_sort;
        Self::filter_curated_pool_without_discovery_caps(&watched_pool, &wl_spec, &self.study_notes)
    }

    /// Switches the active Watchlist channel group filter (`None` = All, `Some("")` = Ungrouped, `Some(group)`).
    pub fn set_watchlist_group_filter(&mut self, group: Option<String>, cx: &mut Context<Self>) {
        let normalized = group.map(|g| g.trim().to_owned());
        if self.watchlist_group_filter == normalized && self.watchlist_focused_channel_id.is_none()
        {
            return;
        }
        self.watchlist_group_filter = normalized;
        self.watchlist_focused_channel_id = None;
        self.show_hidden_videos = false;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Switches Watchlist duration policy (`LongformOnly >=180s` / `IncludeShortClips >=60s` / `All`).
    pub fn set_watchlist_duration_mode(
        &mut self,
        mode: WatchlistDurationMode,
        cx: &mut Context<Self>,
    ) {
        if self.watchlist_duration_mode == mode {
            return;
        }
        self.watchlist_duration_mode = mode;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Assigns or clears a single tracked Watchlist channel's group name (`""` = Ungrouped).
    pub fn update_watched_channel_group(
        &mut self,
        channel_id: &str,
        group_name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        let locale = self.locale;
        let clean_group = group_name.trim().to_owned();
        if contains_forbidden_emoji(&clean_group) {
            return Err(SharedString::new_static(tr_wl::err_group_no_emoji(locale)));
        }
        let cid = channel_id.trim().to_owned();
        let Some(target) = self
            .watched_channels
            .iter_mut()
            .find(|ch| ch.channel_id == cid)
        else {
            return Err(SharedString::new_static(tr_wl::err_channel_not_found(
                locale,
            )));
        };
        let ch_title = target.channel_title.clone();
        target.group_name.clone_from(&clean_group);
        self.reconcile_watchlist_group_and_focus();

        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg: SharedString = if clean_group.is_empty() {
            tr_wl::toast_moved_to_ungrouped(locale, &ch_title).into()
        } else {
            tr_wl::toast_assigned_to_group(locale, &ch_title, &clean_group).into()
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        self.enqueue_watchlist_db_op(
            WatchlistDbOp::UpdateGroup {
                channel_id: cid,
                group_name: clean_group,
            },
            cx,
        );
        Ok(())
    }

    /// Renames an existing Watchlist group across all member channels (`new_group == ""` ungroups them).
    pub fn rename_watchlist_group(
        &mut self,
        old_group: &str,
        new_group: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        let clean_old = old_group.trim().to_owned();
        let clean_new = new_group.trim().to_owned();
        if clean_old.is_empty() {
            return Err(SharedString::new_static(tr_wl::err_choose_group_to_rename(
                locale,
            )));
        }
        if contains_forbidden_emoji(&clean_new) {
            return Err(SharedString::new_static(tr_wl::err_group_no_emoji(locale)));
        }

        let mut moved = 0usize;
        for ch in &mut self.watched_channels {
            if ch.normalized_group() == clean_old {
                ch.group_name.clone_from(&clean_new);
                moved += 1;
            }
        }
        if moved == 0 {
            return Err(SharedString::new_static(tr_wl::err_no_channels_in_group(
                locale,
            )));
        }
        if self.watchlist_group_filter.as_deref() == Some(clean_old.as_str()) {
            self.watchlist_group_filter = if clean_new.is_empty() {
                None
            } else {
                Some(clean_new.clone())
            };
        }
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg: SharedString = if clean_new.is_empty() {
            tr_wl::toast_cleared_group(locale, &clean_old, moved).into()
        } else {
            tr_wl::toast_renamed_group(locale, &clean_old, &clean_new, moved).into()
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        self.enqueue_watchlist_db_op(
            WatchlistDbOp::RenameGroup {
                old_group: clean_old,
                new_group: clean_new,
            },
            cx,
        );
        Ok(moved)
    }

    pub(super) fn merge_updated_watched_channels(
        &mut self,
        incoming: Vec<WatchedChannel>,
    ) -> Vec<String> {
        let prev_focus = self.watchlist_focused_channel_id.clone();
        let obsolete = merge_resolved_watchlist_channels(&mut self.watched_channels, incoming);
        if let Some(ref fcid) = prev_focus
            && !self.watched_channels.iter().any(|c| c.channel_id == *fcid)
            && let Some(upgraded) = self
                .watched_channels
                .iter()
                .find(|c| c.matches_id_or_handle(fcid, fcid))
        {
            self.watchlist_focused_channel_id = Some(upgraded.channel_id.clone());
        }
        self.reconcile_watchlist_group_and_focus();
        obsolete
    }

    pub(super) fn merge_existing_watched_channels_after_sync(
        &mut self,
        incoming: Vec<WatchedChannel>,
        cx: &mut Context<Self>,
    ) {
        let prev_focus = self.watchlist_focused_channel_id.clone();
        let obsolete_stubs =
            merge_existing_watchlist_channels_only(&mut self.watched_channels, incoming);
        if let Some(ref fcid) = prev_focus
            && !self.watched_channels.iter().any(|c| c.channel_id == *fcid)
            && let Some(upgraded) = self
                .watched_channels
                .iter()
                .find(|c| c.matches_id_or_handle(fcid, fcid))
        {
            self.watchlist_focused_channel_id = Some(upgraded.channel_id.clone());
        }
        self.reconcile_watchlist_group_and_focus();
        if !self.watched_channels.is_empty() || !obsolete_stubs.is_empty() {
            let snapshot_rows = self.watched_channels.clone();
            self.enqueue_watchlist_db_op(
                WatchlistDbOp::ApplyBatchWithStubCleanup {
                    obsolete_stubs,
                    channels: snapshot_rows,
                    overwrite_group: false,
                },
                cx,
            );
        }
    }

    /// Computes 0-quota SNR health diagnostics (`Dormant >90d`, `ShortsHeavy >=60%`,
    /// `LowOrganicEngagement`) for every tracked Watchlist channel using only locally cached
    /// video outliers and optional Creator Lab DNA profiles.
    pub fn watchlist_channel_health_map(&self) -> HashMap<String, ChannelHealthReport> {
        if self.watched_channels.is_empty() {
            return HashMap::new();
        }
        let now_utc = Utc::now();
        let mut videos_by_cid: HashMap<&str, Vec<&VideoOutlier>> = HashMap::new();
        let mut videos_by_handle: HashMap<String, Vec<&VideoOutlier>> = HashMap::new();
        for v in &self.known_outliers {
            let cid = v.channel_id.trim();
            if !cid.is_empty() {
                videos_by_cid.entry(cid).or_default().push(v.as_ref());
            }
            let h = v.channel_handle.trim();
            if h.starts_with('@') {
                videos_by_handle
                    .entry(h.to_ascii_lowercase())
                    .or_default()
                    .push(v.as_ref());
            }
        }

        let mut reports = HashMap::with_capacity(self.watched_channels.len());
        for ch in &self.watched_channels {
            let mut matched_videos: Vec<&VideoOutlier> = Vec::new();
            let mut seen_vids: HashSet<&str> = HashSet::new();
            if !ch.is_handle_stub()
                && let Some(list) = videos_by_cid.get(ch.channel_id.trim())
            {
                for &v in list {
                    if seen_vids.insert(v.video_id.as_str()) {
                        matched_videos.push(v);
                    }
                }
            }
            let handle_key = if ch.channel_handle.trim().starts_with('@') {
                Some(ch.channel_handle.trim().to_ascii_lowercase())
            } else if ch.is_handle_stub() {
                Some(ch.channel_id.trim().to_ascii_lowercase())
            } else {
                None
            };
            if let Some(ref h_lower) = handle_key
                && let Some(list) = videos_by_handle.get(h_lower)
            {
                for &v in list {
                    if seen_vids.insert(v.video_id.as_str()) {
                        matched_videos.push(v);
                    }
                }
            }

            let dna_opt = self
                .channel_dna_profiles
                .get(&ch.channel_id)
                .map(Arc::as_ref)
                .or_else(|| {
                    self.channel_dna_profiles
                        .values()
                        .map(Arc::as_ref)
                        .find(|p| ch.matches_id_or_handle(&p.channel_id, &p.channel_handle))
                });

            let report = diagnose_watchlist_channel_health(ch, &matched_videos, dna_opt, now_utc);
            reports.insert(ch.channel_id.clone(), report);
        }
        reports
    }

    /// Switches the Watchlist feed recency filter (`None` = All, `Some(1)` = Today 24h, `Some(5)` = 5d, `Some(7)` = 7d, `Some(30)` = 30d).
    pub fn set_watchlist_window(&mut self, days: Option<u32>, cx: &mut Context<Self>) {
        if self.watchlist_window_days == days {
            return;
        }
        self.watchlist_window_days = days;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Switches Watchlist ordering (`ViewsPerHour` / `ViewsPerDay` / `OutlierMultiplier` / `TotalViews`).
    pub fn set_watchlist_sort(&mut self, sort: SortBy, cx: &mut Context<Self>) {
        if self.watchlist_sort == sort {
            return;
        }
        self.watchlist_sort = sort;
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Batch-imports Watchlist channels parsed from TXT or JSON (`@handle`, `youtube.com/@handle`,
    /// `channel/UC...`, or exported Outspike JSON). Preserves user-renamed groups and existing
    /// `subs` / `median_views` baselines.
    pub fn import_watchlist_from_text(
        &mut self,
        raw_text: &str,
        default_group: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        let report = parse_watchlist_import_text(raw_text, default_group)
            .map_err(|err| SharedString::from(err.to_string()))?;
        if report.entries.is_empty() {
            return Err(SharedString::new_static(
                tr_wl::err_no_valid_handles_in_input(locale),
            ));
        }
        self.import_watchlist_entries(&report.entries, cx)
    }

    /// Batch-imports selected thematic groups from Outspike's built-in 5-group / 80-channel
    /// curated vertical Watchlist seed catalog, deduplicating against already-tracked channels
    /// without overwriting user-renamed groups or existing `subs` / `median_views` baselines.
    pub fn import_curated_watchlist_seed_groups(
        &mut self,
        selected_groups: &[String],
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        let entries = curated_seed_entries_for_groups(selected_groups)
            .map_err(|err| SharedString::from(err.to_string()))?;
        if entries.is_empty() {
            return Err(SharedString::new_static(
                tr_wl::err_select_at_least_one_seed_group(locale),
            ));
        }
        self.import_watchlist_entries(&entries, cx)
    }

    /// Combined Watchlist import entrypoint supporting selected built-in seed groups, custom
    /// TXT/JSON manifest text, or both together in one deduplicated transaction.
    pub fn import_watchlist_seed_and_text(
        &mut self,
        selected_seed_groups: &[String],
        raw_text: &str,
        default_group: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let has_seeds = !selected_seed_groups.is_empty();
        let has_text = !raw_text.trim().is_empty();
        match (has_seeds, has_text) {
            (false, false) => Err(SharedString::new_static(
                tr_wl::err_select_seed_or_paste_links(self.locale),
            )),
            (true, false) => self.import_curated_watchlist_seed_groups(selected_seed_groups, cx),
            (false, true) => self.import_watchlist_from_text(raw_text, default_group, cx),
            (true, true) => {
                let mut combined = curated_seed_entries_for_groups(selected_seed_groups)
                    .map_err(|err| SharedString::from(err.to_string()))?;
                let text_report = parse_watchlist_import_text(raw_text, default_group)
                    .map_err(|err| SharedString::from(err.to_string()))?;
                combined.extend(text_report.entries);
                self.import_watchlist_entries(&combined, cx)
            }
        }
    }

    /// Explicitly assigns 1..N discovered channels (from center video cards or multi-select
    /// `compare-action-bar`) into `group_name` (`""` = Ungrouped), deduplicating duplicate channels,
    /// enforcing Zero-Emoji validation, and preserving richer `subs` / `median_views` baselines.
    pub fn batch_assign_channels_to_watchlist_group(
        &mut self,
        channels: &[WatchedChannel],
        group_name: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        if channels.is_empty() {
            return Err(SharedString::new_static(tr_wl::err_no_channels_selected(
                locale,
            )));
        }
        let clean_group = group_name.trim().to_owned();
        if contains_forbidden_emoji(&clean_group) {
            return Err(SharedString::new_static(tr_wl::err_group_no_emoji(locale)));
        }

        let (upserted, obsolete_stubs) = assign_channels_to_group_deduped(
            &mut self.watched_channels,
            channels,
            &clean_group,
            Utc::now().timestamp(),
        )
        .map_err(|err| SharedString::from(err.to_string()))?;

        let count = upserted.len();
        if count == 0 {
            return Err(SharedString::new_static(tr_wl::err_no_valid_channels(
                locale,
            )));
        }

        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
        }
        cx.emit(StoreEvent::OutliersUpdated);

        let msg: SharedString = if clean_group.is_empty() {
            tr_wl::toast_batch_added_ungrouped(locale, count).into()
        } else {
            tr_wl::toast_batch_assigned_group(locale, count, &clean_group).into()
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        self.enqueue_watchlist_db_op(
            WatchlistDbOp::ApplyBatchWithStubCleanup {
                obsolete_stubs,
                channels: upserted,
                overwrite_group: true,
            },
            cx,
        );

        Ok(count)
    }

    /// Exports tracked Watchlist channels (all or active group) as TXT or JSON into Downloads.
    pub fn export_watchlist_channels(
        &mut self,
        format: &str,
        only_active_group: bool,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let channels = if only_active_group && self.watchlist_group_filter.is_some() {
            self.watchlist_filtered_channels()
        } else {
            self.watched_channels.clone()
        };
        if channels.is_empty() {
            let msg = SharedString::new_static(tr_wl::toast_no_channels_to_export(locale));
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg,
            });
            return;
        }

        let is_json = format.eq_ignore_ascii_case("json");
        let ext = if is_json { "json" } else { "txt" };
        let scope = match (only_active_group, self.watchlist_group_filter.as_deref()) {
            (true, Some(grp)) if !grp.trim().is_empty() => format!("watchlist-{}", grp.trim()),
            (true, Some(_)) => "watchlist-ungrouped".to_owned(),
            _ => "watchlist-channels".to_owned(),
        };
        let count = channels.len();
        let body = if is_json {
            match serialize_watchlist_json(&channels) {
                Ok(b) => b,
                Err(err) => {
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Error,
                        message: format!("Watchlist export failed: {err}").into(),
                    });
                    return;
                }
            }
        } else {
            serialize_watchlist_txt(&channels)
        };

        let paths = self.paths.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { write_text_export_file(&paths, &scope, ext, &body) })
                .await;

            let _ = this.update(cx, |store, cx| match result {
                Ok(path) => {
                    store.last_watchlist_export_path = Some(path.clone());
                    let filename = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("watchlist-export");
                    let msg: SharedString =
                        tr_wl::toast_exported_channels(store.locale, count, filename).into();
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Success,
                        message: msg,
                    });
                    cx.notify();
                }
                Err(err) => {
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Error,
                        message: format!("Watchlist export failed: {err}").into(),
                    });
                }
            });
        })
        .detach();
    }

    /// Helper used by `WatchlistImportDialog` live preview so UI stays decoupled from storage internals.
    pub fn preview_watchlist_import(
        raw_text: &str,
        default_group: &str,
    ) -> Result<Vec<WatchlistImportEntry>, SharedString> {
        parse_watchlist_import_text(raw_text, default_group)
            .map(|r| r.entries)
            .map_err(|e| SharedString::from(e.to_string()))
    }

    /// Adds or removes a channel entry from `Channel Watchlist` (`watched_channels`).
    pub fn toggle_watch_channel_entry(&mut self, entry: WatchedChannel, cx: &mut Context<Self>) {
        if self.is_channel_watched(&entry.channel_id) {
            let cid = entry.channel_id;
            self.remove_watched_channel_by_id(&cid, cx);
            return;
        }

        self.watched_channels
            .retain(|c| c.channel_id != entry.channel_id);
        self.watched_channels.insert(0, entry.clone());

        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg = SharedString::new_static(tr_wl::toast_added_channel(self.locale));
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        self.enqueue_watchlist_db_op(WatchlistDbOp::UpsertOne(entry), cx);
    }

    /// Adds or removes a channel from `Channel Watchlist` (`watched_channels`).
    pub fn toggle_watch_channel_from_video(
        &mut self,
        video: &VideoOutlier,
        cx: &mut Context<Self>,
    ) {
        let default_group = self
            .watchlist_group_filter
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .unwrap_or("")
            .to_owned();
        let entry = WatchedChannel {
            channel_id: video.channel_id.clone(),
            channel_title: video.channel_title.clone(),
            channel_handle: video.channel_handle.clone(),
            subs: video.subs,
            median_views: video.median_views,
            group_name: default_group,
            added_at_unix: Utc::now().timestamp(),
        };
        self.toggle_watch_channel_entry(entry, cx);
    }

    pub fn remove_watched_channel_by_id(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let cid = channel_id.trim().to_owned();
        let before = self.watched_channels.len();
        self.watched_channels.retain(|c| c.channel_id != cid);
        if self.watched_channels.len() == before {
            return;
        }
        self.reconcile_watchlist_group_and_focus();
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg = SharedString::new_static(tr_wl::toast_removed_channel(self.locale));
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg,
        });
        cx.notify();

        self.enqueue_watchlist_db_op(WatchlistDbOp::RemoveOne(cid), cx);
    }

    /// Atomically removes a batch of dormant / low-SNR channels from Watchlist in memory and inside
    /// a single SQLite `SAVEPOINT` transaction, falling back to All Channels if the active group
    /// becomes empty and clearing single-creator focus if the focused creator was removed.
    pub fn remove_watched_channels_batch(
        &mut self,
        channel_ids: &[String],
        cx: &mut Context<Self>,
    ) -> usize {
        let mut ids_for_db = Vec::new();
        let mut remove_set = HashSet::new();
        for raw in channel_ids {
            let clean = raw.trim();
            if !clean.is_empty() && remove_set.insert(clean.to_owned()) {
                ids_for_db.push(clean.to_owned());
            }
        }
        if remove_set.is_empty() {
            return 0;
        }

        let before = self.watched_channels.len();
        self.watched_channels
            .retain(|ch| !remove_set.contains(&ch.channel_id));
        let removed_count = before.saturating_sub(self.watched_channels.len());
        if removed_count == 0 {
            return 0;
        }

        self.reconcile_watchlist_group_and_focus();
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg: SharedString =
            tr_wl::toast_batch_removed_channels(self.locale, removed_count).into();
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        self.enqueue_watchlist_db_op(WatchlistDbOp::RemoveBatch(ids_for_db), cx);
        removed_count
    }
}
