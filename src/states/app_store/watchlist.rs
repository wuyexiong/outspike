use super::{AppStore, NavTarget, StoreEvent};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    i18n::Locale,
    models::{SortBy, VideoOutlier, WatchedChannel, WatchlistDurationMode},
    niche_presets::contains_forbidden_emoji,
    watchlist::{ChannelHealthReport, diagnose_watchlist_channel_health},
};
use outspike_storage::{
    db::{
        apply_watchlist_batch_with_stub_cleanup, open_db, remove_watched_channel,
        rename_watchlist_group, update_watched_channel_group, upsert_watched_channel,
    },
    exporter::write_text_export_file,
    watchlist_io::{
        WatchlistImportEntry, assign_channels_to_group_deduped, curated_seed_entries_for_groups,
        merge_resolved_watchlist_channels, parse_watchlist_import_text, serialize_watchlist_json,
        serialize_watchlist_txt,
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

    /// Switches the active Watchlist channel group filter (`None` = All, `Some("")` = Ungrouped, `Some(group)`).
    pub fn set_watchlist_group_filter(&mut self, group: Option<String>, cx: &mut Context<Self>) {
        let normalized = group.map(|g| g.trim().to_owned());
        if self.watchlist_group_filter == normalized {
            return;
        }
        self.watchlist_group_filter = normalized;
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
            return Err(locale
                .pick(
                    "Group name must not contain Unicode emoji (Zero-Emoji policy).",
                    "分组名称禁止包含 Emoji 表情符号（遵循 Zero-Emoji 规范）。",
                )
                .into());
        }
        let cid = channel_id.trim().to_owned();
        let Some(target) = self
            .watched_channels
            .iter_mut()
            .find(|ch| ch.channel_id == cid)
        else {
            return Err(locale
                .pick("Tracked channel not found.", "未找到该追踪频道。")
                .into());
        };
        let ch_title = target.channel_title.clone();
        target.group_name.clone_from(&clean_group);

        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg: SharedString = if clean_group.is_empty() {
            match locale {
                Locale::En => format!("Moved {ch_title} to Ungrouped.").into(),
                Locale::ZhCn => format!("已将 {ch_title} 移至「未分组」。").into(),
            }
        } else {
            match locale {
                Locale::En => format!("Assigned {ch_title} to group \"{clean_group}\".").into(),
                Locale::ZhCn => format!("已将 {ch_title} 归入分组「{clean_group}」。").into(),
            }
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = update_watched_channel_group(&conn, &cid, &clean_group);
                }
            })
            .detach();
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
            return Err(locale
                .pick(
                    "Choose an existing group to rename.",
                    "请选择要重命名的已有分组。",
                )
                .into());
        }
        if contains_forbidden_emoji(&clean_new) {
            return Err(locale
                .pick(
                    "Group name must not contain Unicode emoji (Zero-Emoji policy).",
                    "分组名称禁止包含 Emoji 表情符号（遵循 Zero-Emoji 规范）。",
                )
                .into());
        }

        let mut moved = 0usize;
        for ch in &mut self.watched_channels {
            if ch.normalized_group() == clean_old {
                ch.group_name.clone_from(&clean_new);
                moved += 1;
            }
        }
        if moved == 0 {
            return Err(locale
                .pick("No channels found in that group.", "该分组下暂无频道。")
                .into());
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
            match locale {
                Locale::En => format!("Cleared group \"{clean_old}\" ({moved} channels).").into(),
                Locale::ZhCn => format!("已解散分组「{clean_old}」（共 {moved} 个频道）。").into(),
            }
        } else {
            match locale {
                Locale::En => {
                    format!("Renamed group \"{clean_old}\" -> \"{clean_new}\" ({moved} channels).")
                        .into()
                }
                Locale::ZhCn => {
                    format!("已将分组「{clean_old}」重命名为「{clean_new}」（{moved} 个频道）。")
                        .into()
                }
            }
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = rename_watchlist_group(&conn, &clean_old, &clean_new);
                }
            })
            .detach();
        Ok(moved)
    }

    pub(super) fn merge_updated_watched_channels(
        &mut self,
        incoming: Vec<WatchedChannel>,
    ) -> Vec<String> {
        merge_resolved_watchlist_channels(&mut self.watched_channels, incoming)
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
        for v in &self.all_cached_outliers {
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
            return Err(locale
                .pick(
                    "No valid @handle or channel/UC... URLs found in the input.",
                    "输入中未解析出有效的 @handle 或 channel/UC... 频道链接。",
                )
                .into());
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
            return Err(locale
                .pick(
                    "Select at least one built-in curated seed group to import.",
                    "请至少勾选一个内置精选频道种子分组。",
                )
                .into());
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
            (false, false) => Err(self
                .locale
                .pick(
                    "Select a curated seed group or paste @handle / channel/UC... links first.",
                    "请先勾选内置精选种子分组，或在下方粘贴 @handle / channel/UC... 链接。",
                )
                .into()),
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
            return Err(locale
                .pick(
                    "No channels selected to add to Watchlist.",
                    "未选择要加入观察列表的频道。",
                )
                .into());
        }
        let clean_group = group_name.trim().to_owned();
        if contains_forbidden_emoji(&clean_group) {
            return Err(locale
                .pick(
                    "Group name must not contain Unicode emoji (Zero-Emoji policy).",
                    "分组名称禁止包含 Emoji 表情符号（遵循 Zero-Emoji 规范）。",
                )
                .into());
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
            return Err(locale
                .pick("No valid channels found.", "未解析到有效频道。")
                .into());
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
            match locale {
                Locale::En => format!("Added {count} channel(s) to Watchlist (Ungrouped).").into(),
                Locale::ZhCn => format!("已将 {count} 个频道加入观察列表（未分组）。").into(),
            }
        } else {
            match locale {
                Locale::En => {
                    format!("Assigned {count} channel(s) to Watchlist group \"{clean_group}\".")
                        .into()
                }
                Locale::ZhCn => {
                    format!("已将 {count} 个频道批量归入观察分组「{clean_group}」。").into()
                }
            }
        };
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = apply_watchlist_batch_with_stub_cleanup(
                        &conn,
                        &obsolete_stubs,
                        &upserted,
                        true,
                    );
                }
            })
            .detach();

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
            let msg = locale.pick(
                "No tracked channels available to export.",
                "当前没有可导出的追踪频道。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg.into(),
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
                    let msg: SharedString = match store.locale {
                        Locale::En => format!("Exported {count} channels -> {filename}").into(),
                        Locale::ZhCn => format!("已导出 {count} 个追踪频道 -> {filename}").into(),
                    };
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
        let msg = self.locale.pick(
            "Added channel to Watchlist.",
            "已将该黑马频道加入追踪列表。",
        );
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = upsert_watched_channel(&conn, &entry);
                }
            })
            .detach();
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
        let cid = channel_id.to_owned();
        self.watched_channels.retain(|c| c.channel_id != cid);
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.recompute_visible_snapshot();
        }
        cx.emit(StoreEvent::OutliersUpdated);
        let msg = self.locale.pick(
            "Removed channel from Watchlist.",
            "已从追踪列表移除该频道。",
        );
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = remove_watched_channel(&conn, &cid);
                }
            })
            .detach();
    }
}
