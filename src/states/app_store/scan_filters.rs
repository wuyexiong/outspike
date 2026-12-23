use super::{
    AppStore, DirectInspectBanner, NavTarget, PoolScanProvenance, PoolSourceKind, StoreEvent,
};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use imbl::Vector;
use outspike_core::{
    i18n::Locale,
    models::{
        FilterSpec, NichePack, RadarMode, RadarViewMode, ScanParams, ScanQuotaEstimate,
        VideoOutlier, VideoStudyNote, estimate_pack_scan_quota,
    },
    niche_presets::effective_pack_for_mode,
    scoring::{apply_local_filters, sort_outliers},
    youtube_api::ChannelLookupRef,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Synchronous 0ms snapshot of mode provenance, cache freshness, and pre-scan quota estimate for the center workbench.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveryModeContext {
    pub target_pack: NichePack,
    pub radar_mode: RadarMode,
    pub scan_params: ScanParams,
    pub expected_cache_key: String,
    pub exact_cache_fetched_at: Option<i64>,
    pub cache_ttl_secs: i64,
    pub pool_total_count: usize,
    pub visible_count: usize,
    pub pool_source: PoolSourceKind,
    pub quota_estimate: ScanQuotaEstimate,
    pub force_rescan_estimate: ScanQuotaEstimate,
}

fn format_cache_age_short(elapsed_secs: i64, locale: Locale) -> String {
    let clamped = elapsed_secs.max(0);
    if clamped < 60 {
        return locale.pick("just now", "刚刚").to_owned();
    }
    if clamped < 3_600 {
        let mins = clamped / 60;
        return match locale {
            Locale::En => format!("{mins}m ago"),
            Locale::ZhCn => format!("{mins}分钟前"),
        };
    }
    let hours = clamped / 3_600;
    match locale {
        Locale::En => format!("{hours}h ago"),
        Locale::ZhCn => format!("{hours}小时前"),
    }
}

impl DiscoveryModeContext {
    pub const fn is_exact_mode_loaded(&self) -> bool {
        matches!(self.pool_source, PoolSourceKind::ExactModeScan { .. })
    }

    pub fn format_window_tag(days: u32) -> String {
        if days <= 1 {
            "24h".to_owned()
        } else {
            format!("{days}d")
        }
    }

    /// Concise provenance badge label (`"90d 低粉合并池"` vs `"最新 7d 实扫结果"`).
    pub fn source_badge_label(&self, locale: Locale) -> String {
        match self.pool_source {
            PoolSourceKind::EmptyNotScanned => locale
                .pick("Pool Empty (Not Scanned)", "当前池为空（尚未实扫）")
                .to_owned(),
            PoolSourceKind::ExactModeScan { mode, days, .. } => {
                let w = Self::format_window_tag(days);
                match (mode, locale) {
                    (RadarMode::FreshBreakout, Locale::En) => format!("Latest {w} Live Scan"),
                    (RadarMode::FreshBreakout, Locale::ZhCn) => format!("最新 {w} 实扫结果"),
                    (RadarMode::Outlier, Locale::En) => format!("{w} Low-Sub Live Scan"),
                    (RadarMode::Outlier, Locale::ZhCn) => format!("{w} 低粉实扫结果"),
                }
            }
            PoolSourceKind::MergedOrMismatchedPool {
                origin_mode,
                origin_days,
                is_all_packs_union,
            } => {
                let orig_m = origin_mode.unwrap_or(RadarMode::Outlier);
                let orig_w = Self::format_window_tag(origin_days.unwrap_or(90));
                if is_all_packs_union {
                    match locale {
                        Locale::En => format!("All-Pack {orig_w} Low-Sub Merged Pool"),
                        Locale::ZhCn => format!("全赛道 {orig_w} 低粉合并池"),
                    }
                } else if orig_m == RadarMode::Outlier {
                    match locale {
                        Locale::En => format!("{orig_w} Low-Sub Merged Pool"),
                        Locale::ZhCn => format!("{orig_w} 低粉合并池"),
                    }
                } else {
                    match locale {
                        Locale::En => format!("{orig_w} Fresh Merged Pool"),
                        Locale::ZhCn => format!("{orig_w} 爆款合并池"),
                    }
                }
            }
        }
    }

    /// Concise single-line cache freshness and active seed summary.
    pub fn freshness_summary(&self, now_unix: i64, locale: Locale) -> String {
        let seeds_note = match locale {
            Locale::En => format!(
                "{}/{} seeds",
                self.quota_estimate.enabled_seed_count, self.quota_estimate.total_seed_count
            ),
            Locale::ZhCn => format!(
                "{}/{} 词",
                self.quota_estimate.enabled_seed_count, self.quota_estimate.total_seed_count
            ),
        };

        match self.pool_source {
            PoolSourceKind::ExactModeScan {
                fetched_at_unix, ..
            } => {
                let age = fetched_at_unix.map_or_else(
                    || locale.pick("just now", "刚刚").to_owned(),
                    |ts| format_cache_age_short(now_unix.saturating_sub(ts), locale),
                );
                match locale {
                    Locale::En => format!("Cache fresh ({age}) · {seeds_note}"),
                    Locale::ZhCn => format!("缓存新鲜 ({age}) · {seeds_note}"),
                }
            }
            PoolSourceKind::MergedOrMismatchedPool { .. } => {
                if let Some(ts) = self.exact_cache_fetched_at {
                    let age = format_cache_age_short(now_unix.saturating_sub(ts), locale);
                    match locale {
                        Locale::En => format!("Cached {age} · click to load ({seeds_note})"),
                        Locale::ZhCn => format!("已有缓存 ({age}) · 点击加载 ({seeds_note})"),
                    }
                } else {
                    let win = Self::format_window_tag(self.scan_params.days);
                    match locale {
                        Locale::En => format!(
                            "Local filter only · not scanned for {} {win} ({seeds_note})",
                            self.radar_mode.label(locale)
                        ),
                        Locale::ZhCn => format!(
                            "仅本地过滤 · 未按 {} {win} 实扫 ({seeds_note})",
                            self.radar_mode.label(locale)
                        ),
                    }
                }
            }
            PoolSourceKind::EmptyNotScanned => {
                if let Some(ts) = self.exact_cache_fetched_at {
                    let age = format_cache_age_short(now_unix.saturating_sub(ts), locale);
                    match locale {
                        Locale::En => format!("Cache ready ({age}) · {seeds_note}"),
                        Locale::ZhCn => format!("本地缓存就绪 ({age}) · {seeds_note}"),
                    }
                } else {
                    match locale {
                        Locale::En => format!(
                            "{seeds_note} · {}",
                            self.scan_params.search_order.label(locale)
                        ),
                        Locale::ZhCn => format!(
                            "启用 {seeds_note} · {}",
                            self.scan_params.search_order.label(locale)
                        ),
                    }
                }
            }
        }
    }

    /// Action button label for `btn-context-scan-mode`.
    pub fn action_button_label(&self, compact: bool, locale: Locale) -> String {
        if compact {
            if self.is_exact_mode_loaded() {
                return locale.pick("Rescan", "强制重扫").to_owned();
            }
            if self.exact_cache_fetched_at.is_some() {
                return locale.pick("Load Cache", "加载缓存").to_owned();
            }
            return locale.pick("Live Scan", "立即实扫").to_owned();
        }

        let win = Self::format_window_tag(self.scan_params.days);
        if self.is_exact_mode_loaded() {
            return match locale {
                Locale::En => format!("Rescan {win} Live"),
                Locale::ZhCn => format!("强制重扫 {win}"),
            };
        }
        if self.exact_cache_fetched_at.is_some() {
            return match locale {
                Locale::En => format!("Load {win} Cache (0 pts)"),
                Locale::ZhCn => format!("加载 {win} 缓存 (0点)"),
            };
        }
        match locale {
            Locale::En => format!("Scan {} {win}", self.radar_mode.label(locale)),
            Locale::ZhCn => "按当前模式/窗口实扫".to_owned(),
        }
    }
}

impl AppStore {
    pub fn filters_for_mode(&self, mode: RadarMode) -> &FilterSpec {
        match mode {
            RadarMode::Outlier => &self.outlier_mode_filters,
            RadarMode::FreshBreakout => &self.fresh_mode_filters,
        }
    }

    pub fn set_radar_view_mode(&mut self, next_view: RadarViewMode, cx: &mut Context<Self>) {
        if self.radar_view_mode == next_view {
            return;
        }
        self.radar_view_mode = next_view;
        cx.emit(StoreEvent::ViewModeChanged(next_view));
        cx.notify();
    }

    /// Returns the Unix timestamp of a valid non-expired `pack_outliers:*` snapshot in SQLite
    /// for `(pack, mode, filters, lang_override)`, or `None` if uncached/expired.
    pub fn fresh_pack_scan_cache_timestamp(
        &self,
        pack: &NichePack,
        mode: RadarMode,
        filters: &FilterSpec,
        lang_override: &str,
    ) -> Option<i64> {
        let norm_lang = lang_override.trim().to_ascii_lowercase();
        let effective_lang = if norm_lang.is_empty() {
            pack.default_lang.as_str()
        } else {
            norm_lang.as_str()
        };
        let params = ScanParams::for_pack_with_mode(pack, mode, filters, effective_lang);
        let key = params.pack_scan_cache_key(pack, mode, effective_lang);
        let ttl = params.pack_scan_cache_ttl_secs();
        let now_unix = Utc::now().timestamp();
        self.pack_scan_snapshots
            .get(&key)
            .copied()
            .filter(|&fetched_at| now_unix.saturating_sub(fetched_at) <= ttl)
    }

    pub fn has_fresh_pack_scan_cache(
        &self,
        pack: &NichePack,
        mode: RadarMode,
        filters: &FilterSpec,
        lang_override: &str,
    ) -> bool {
        self.fresh_pack_scan_cache_timestamp(pack, mode, filters, lang_override)
            .is_some()
    }

    /// Computes a real-time [`ScanQuotaEstimate`] for `(pack, mode, filters, lang_override)`
    /// factoring in enabled vs paused seed phrases, `include_long`, local SQLite cache hit,
    /// Top-45 channel guardrail, and today's remaining Pacific Time daily quota.
    pub fn estimate_scan_quota_for_pack(
        &self,
        pack: &NichePack,
        mode: RadarMode,
        filters: &FilterSpec,
        lang_override: &str,
    ) -> ScanQuotaEstimate {
        let norm_lang = lang_override.trim().to_ascii_lowercase();
        let effective_lang = if norm_lang.is_empty() {
            pack.default_lang.as_str()
        } else {
            norm_lang.as_str()
        };
        let params = ScanParams::for_pack_with_mode(pack, mode, filters, effective_lang);
        let cache_hit = self
            .fresh_pack_scan_cache_timestamp(pack, mode, filters, effective_lang)
            .is_some();
        estimate_pack_scan_quota(pack, mode, &params, cache_hit, &self.quota)
    }

    /// Seeds a synthetic `pack_outliers:*` snapshot timestamp and optional pool provenance
    /// for deterministic headless UI testing (with network dialing disabled).
    pub fn seed_test_pack_scan_snapshot(
        &mut self,
        cache_key: impl Into<String>,
        fetched_at_unix: i64,
        provenance: Option<PoolScanProvenance>,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        self.pack_scan_snapshots
            .insert(cache_key.into(), fetched_at_unix);
        if let Some(prov) = provenance {
            self.pool_provenance_by_pack
                .insert(prov.pack_id.clone(), prov);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Computes the synchronous 0ms mode-provenance, cache-freshness, and pre-scan quota context
    /// for the center discovery workbench (`AllOutliers` / `NichePack`, excluding direct-URL,
    /// `SavedBookmarks`, and `ChannelWatchlist` views).
    pub fn active_discovery_context(&self) -> Option<DiscoveryModeContext> {
        let (target_pack, is_all_packs_union) = match &self.active_nav {
            NavTarget::NichePack(pid) => {
                let pack = self.packs.iter().find(|p| p.id == pid.as_ref())?.clone();
                (pack, false)
            }
            NavTarget::AllOutliers => {
                if self.active_direct_banner.is_some() {
                    return None;
                }
                if let Some(ref kw) = self.active_custom_query {
                    let adhoc = NichePack {
                        id: format!("custom:{}", kw.to_ascii_lowercase()),
                        name_en: format!("Search: {kw}"),
                        name_zh: format!("突击搜索: {kw}"),
                        icon: "Search".to_owned(),
                        queries: vec![kw.to_string()],
                        disabled_queries: Vec::new(),
                        default_lang: self.search_lang.to_string(),
                        default_max_subs: self.filters.max_subs,
                        is_builtin: false,
                        sort_order: 999,
                    };
                    (adhoc, false)
                } else {
                    (self.active_pack()?, true)
                }
            }
            NavTarget::SavedBookmarks
            | NavTarget::ChannelWatchlist
            | NavTarget::CreatorLab(_)
            | NavTarget::RecentLookups
            | NavTarget::SwipeLibrary => return None,
        };

        let norm_lang = self.search_lang.trim().to_ascii_lowercase();
        let effective_lang = if norm_lang.is_empty() {
            target_pack.default_lang.as_str()
        } else {
            norm_lang.as_str()
        };
        let scan_params = ScanParams::for_pack_with_mode(
            &target_pack,
            self.radar_mode,
            &self.filters,
            effective_lang,
        );
        let expected_cache_key =
            scan_params.pack_scan_cache_key(&target_pack, self.radar_mode, effective_lang);
        let cache_ttl_secs = scan_params.pack_scan_cache_ttl_secs();
        let now_unix = Utc::now().timestamp();
        let exact_cache_fetched_at = self
            .pack_scan_snapshots
            .get(&expected_cache_key)
            .copied()
            .filter(|&ts| now_unix.saturating_sub(ts) <= cache_ttl_secs);

        let pool_total_count = if is_all_packs_union {
            self.all_cached_outliers.len()
        } else if !self.current_pack_outliers.is_empty()
            && self
                .current_pack_outliers
                .first()
                .is_some_and(|v| v.pack_id == target_pack.id)
        {
            self.current_pack_outliers.len()
        } else {
            self.all_cached_outliers
                .iter()
                .filter(|v| v.pack_id == target_pack.id)
                .count()
        };

        let pool_source = if is_all_packs_union {
            if pool_total_count == 0 {
                PoolSourceKind::EmptyNotScanned
            } else {
                PoolSourceKind::MergedOrMismatchedPool {
                    origin_mode: Some(RadarMode::Outlier),
                    origin_days: Some(90),
                    is_all_packs_union: true,
                }
            }
        } else if let Some(prov) = self.pool_provenance_by_pack.get(&target_pack.id)
            && prov.cache_key == expected_cache_key
        {
            PoolSourceKind::ExactModeScan {
                mode: prov.mode,
                days: prov.days,
                search_order: prov.search_order,
                include_long: prov.include_long,
                from_cache: prov.from_cache,
                fetched_at_unix: exact_cache_fetched_at.or(Some(prov.fetched_at_unix)),
            }
        } else if pool_total_count == 0 {
            PoolSourceKind::EmptyNotScanned
        } else {
            let prov = self.pool_provenance_by_pack.get(&target_pack.id);
            PoolSourceKind::MergedOrMismatchedPool {
                origin_mode: prov.map_or(Some(RadarMode::Outlier), |p| Some(p.mode)),
                origin_days: prov.map_or(Some(90), |p| Some(p.days)),
                is_all_packs_union: false,
            }
        };

        let quota_estimate = estimate_pack_scan_quota(
            &target_pack,
            self.radar_mode,
            &scan_params,
            exact_cache_fetched_at.is_some(),
            &self.quota,
        );
        let force_rescan_estimate = estimate_pack_scan_quota(
            &target_pack,
            self.radar_mode,
            &scan_params,
            false,
            &self.quota,
        );

        Some(DiscoveryModeContext {
            target_pack,
            radar_mode: self.radar_mode,
            scan_params,
            expected_cache_key,
            exact_cache_fetched_at,
            cache_ttl_secs,
            pool_total_count,
            visible_count: self.visible_outliers.len(),
            pool_source,
            quota_estimate,
            force_rescan_estimate,
        })
    }

    /// Switches between `RadarMode::Outlier` (low-subscriber anomalies) and
    /// `RadarMode::FreshBreakout` (short-window VPH surging hits) while keeping each mode's
    /// filter parameters completely isolated.
    pub fn set_radar_mode(&mut self, next_mode: RadarMode, cx: &mut Context<Self>) {
        if self.radar_mode == next_mode {
            return;
        }
        let shared_keyword = self.filters.keyword.clone();
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters = self.filters.clone(),
            RadarMode::FreshBreakout => self.fresh_mode_filters = self.filters.clone(),
        }
        self.radar_mode = next_mode;
        let mut next_filters = match next_mode {
            RadarMode::Outlier => self.outlier_mode_filters.clone(),
            RadarMode::FreshBreakout => self.fresh_mode_filters.clone(),
        };
        next_filters.keyword = shared_keyword;
        self.filters = next_filters;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::FiltersSynced);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Triggered by sidebar `Scout Active Pack` button or `Cmd+R` (`RefreshRadar`).
    pub fn scout_active_pack(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            self.refresh_watchlist_now(force_refresh, cx);
            return;
        }
        if let NavTarget::CreatorLab(ref cid) = self.active_nav
            && !cid.is_empty()
        {
            let target = cid.to_string();
            let is_self = self.self_channel_id.as_deref() == Some(target.as_str());
            self.open_creator_lab_by_ref(ChannelLookupRef::Id(target), is_self, true, cx);
            return;
        }
        if let Some(direct) = self.active_direct_banner.clone()
            && matches!(self.active_nav, NavTarget::AllOutliers)
        {
            match direct {
                DirectInspectBanner::Video { video_id, .. } => {
                    self.inspect_video_by_id(video_id.as_ref(), force_refresh, cx);
                }
                DirectInspectBanner::Channel { channel_id, .. } => {
                    self.scout_channel_direct(
                        ChannelLookupRef::Id(channel_id.to_string()),
                        force_refresh,
                        cx,
                    );
                }
            }
            return;
        }

        if let Some(custom_kw) = self.active_custom_query.clone()
            && matches!(self.active_nav, NavTarget::AllOutliers)
        {
            self.scout_custom_keyword_inner(&custom_kw, force_refresh, cx);
            return;
        }

        let pack_id = self.active_pack_id.clone();
        self.active_custom_query = None;
        self.active_direct_banner = None;
        self.active_nav = NavTarget::NichePack(pack_id.clone());
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        if let Some(pack) = self.active_pack() {
            if effective_pack_for_mode(&pack, self.radar_mode).enabled_query_count() == 0 {
                let msg: SharedString = self
                    .locale
                    .pick(
                        "All seed phrases in this Niche Pack are paused. Open Edit Niche Pack and enable at least 1 seed phrase to scan.",
                        "当前赛道包内的种子词已全部暂停，请先在编辑赛道包中启用至少 1 条种子词后再发起扫描。",
                    )
                    .into();
                cx.emit(StoreEvent::Notify {
                    kind: NotificationType::Warning,
                    message: msg,
                });
                cx.notify();
                return;
            }
            self.scan_generation = self.scan_generation.wrapping_add(1);
            let generation = self.scan_generation;
            self.spawn_scan_pipeline(pack, force_refresh, true, generation, cx);
        }
        cx.notify();
    }

    pub(super) fn scout_custom_keyword_inner(
        &mut self,
        clean_kw: &SharedString,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        // Clear local filter keyword so deep-mined sibling hits on qualifying channels remain visible.
        self.filters.keyword.clear();
        self.active_direct_banner = None;
        self.active_custom_query = Some(clean_kw.clone());
        self.active_nav = NavTarget::AllOutliers;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        let lang = self.search_lang.to_string();
        let adhoc_pack = NichePack {
            id: format!("custom:{}", clean_kw.to_ascii_lowercase()),
            name_en: format!("Search: {clean_kw}"),
            name_zh: format!("突击搜索: {clean_kw}"),
            icon: "Search".to_owned(),
            queries: vec![clean_kw.to_string()],
            disabled_queries: Vec::new(),
            default_lang: lang,
            default_max_subs: self.filters.max_subs,
            is_builtin: false,
            sort_order: 999,
        };

        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        self.spawn_scan_pipeline(adhoc_pack, force_refresh, true, generation, cx);
        cx.notify();
    }

    pub(super) fn merge_scanned_outliers(&mut self, fresh: &[Arc<VideoOutlier>]) {
        if fresh.is_empty() {
            return;
        }
        let fresh_by_id: HashMap<&str, &Arc<VideoOutlier>> = fresh
            .iter()
            .map(|item| (item.video_id.as_str(), item))
            .collect();

        let mut merged: Vec<Arc<VideoOutlier>> =
            Vec::with_capacity(self.all_cached_outliers.len() + fresh.len());
        let mut seen = HashSet::with_capacity(self.all_cached_outliers.len() + fresh.len());

        for item in fresh {
            if seen.insert(item.video_id.clone()) {
                merged.push(Arc::clone(item));
            }
        }
        for existing in &self.all_cached_outliers {
            if seen.insert(existing.video_id.clone()) {
                if let Some(updated) = fresh_by_id.get(existing.video_id.as_str()) {
                    merged.push(Arc::clone(updated));
                } else {
                    merged.push(Arc::clone(existing));
                }
            }
        }
        self.all_cached_outliers = merged;
    }

    pub(super) fn recompute_pack_counts(&mut self) {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for item in &self.all_cached_outliers {
            if !item.pack_id.is_empty() {
                *counts.entry(item.pack_id.clone()).or_insert(0) += 1;
            }
        }
        self.pack_hit_counts = counts;
    }

    /// Center pane filter bar action: pure in-memory millisecond filtering (0 API quota).
    pub fn update_filters(&mut self, next: FilterSpec, cx: &mut Context<Self>) {
        self.filters = next.clone();
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters = next,
            RadarMode::FreshBreakout => self.fresh_mode_filters = next,
        }
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::CachesCleared);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Resets the active radar mode's local filter thresholds back to its own preset defaults
    /// (preserving the inactive mode's independent parameters) AND clears the topbar keyword filter.
    pub fn reset_all_filters(&mut self, cx: &mut Context<Self>) {
        let defaults = self.radar_mode.default_filter_spec();
        self.filters = defaults.clone();
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters = defaults,
            RadarMode::FreshBreakout => self.fresh_mode_filters = defaults,
        }
        self.saved_status_filter = None;
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::FiltersReset);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn set_local_keyword_filter(&mut self, keyword: &str, cx: &mut Context<Self>) {
        let trimmed = keyword.trim();
        if self.filters.keyword == trimmed {
            return;
        }
        trimmed.clone_into(&mut self.filters.keyword);
        match self.radar_mode {
            RadarMode::Outlier => trimmed.clone_into(&mut self.outlier_mode_filters.keyword),
            RadarMode::FreshBreakout => trimmed.clone_into(&mut self.fresh_mode_filters.keyword),
        }
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn set_search_language(&mut self, lang: impl Into<SharedString>, cx: &mut Context<Self>) {
        let next = lang.into();
        if self.search_lang == next {
            return;
        }
        self.search_lang = next;
        cx.notify();
    }

    /// Toggles whether YouTube Data API v3 Stage 1 `search.list` also queries `videoDuration=long`
    /// (`>20min` deep long-form videos) in addition to `medium` (`4..20min`), isolated per radar mode.
    pub fn set_include_long(&mut self, include_long: bool, cx: &mut Context<Self>) {
        if self.filters.include_long == include_long {
            return;
        }
        self.filters.include_long = include_long;
        match self.radar_mode {
            RadarMode::Outlier => self.outlier_mode_filters.include_long = include_long,
            RadarMode::FreshBreakout => self.fresh_mode_filters.include_long = include_long,
        }
        cx.emit(StoreEvent::FiltersSynced);
        cx.notify();
    }

    pub(super) fn selection_in_visible(&self) -> bool {
        let Some(ref sel) = self.selected_video else {
            return false;
        };
        self.visible_outliers
            .iter()
            .any(|item| item.video_id == sel.video_id)
    }

    fn filter_curated_pool_without_discovery_caps(
        pool: &[Arc<VideoOutlier>],
        spec: &FilterSpec,
        study_notes: &HashMap<String, VideoStudyNote>,
    ) -> Vec<Arc<VideoOutlier>> {
        let kw = spec.keyword.trim().to_ascii_lowercase();
        let mut items: Vec<Arc<VideoOutlier>> = pool
            .iter()
            .filter(|item| {
                if let Some(req_style) = spec.style
                    && item.content_style != req_style
                {
                    return false;
                }
                if !kw.is_empty() {
                    let title_match = item.title.to_ascii_lowercase().contains(&kw);
                    let ch_match = item.channel_title.to_ascii_lowercase().contains(&kw);
                    let note_match = study_notes
                        .get(&item.video_id)
                        .is_some_and(|n| n.takeaway_note.to_ascii_lowercase().contains(&kw));
                    if !(title_match || ch_match || note_match) {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();
        sort_outliers(&mut items, spec.sort_by);
        items
    }

    pub(super) fn recompute_visible_snapshot(&mut self) {
        let mut effective_spec = self.filters.clone();
        effective_spec.pack_id = None;

        // Direct URL/ID or @handle inspection bypasses strict discovery caps (max_subs, min_multiplier,
        // max_age_days, per_channel cap) so creators can study any benchmark video or channel freely.
        if matches!(self.active_nav, NavTarget::AllOutliers) && self.active_direct_banner.is_some()
        {
            let direct_items = Self::filter_curated_pool_without_discovery_caps(
                &self.current_pack_outliers,
                &effective_spec,
                &self.study_notes,
            );
            let unique_channels: HashSet<&str> =
                direct_items.iter().map(|v| v.channel_id.as_str()).collect();
            self.visible_channel_count = unique_channels.len();
            self.visible_outliers = Vector::from(direct_items);
            return;
        }

        // Saved Bookmarks are explicitly curated by the user (including high-sub benchmark videos
        // inspected via Cmd+K URLs), so they must never be silently hidden by discovery thresholds.
        if matches!(self.active_nav, NavTarget::SavedBookmarks) {
            let status_scoped: Vec<Arc<VideoOutlier>> = match self.saved_status_filter {
                Some(req_status) => self
                    .bookmarked_outliers
                    .iter()
                    .filter(|v| self.workflow_status_for(&v.video_id) == req_status)
                    .cloned()
                    .collect(),
                None => self.bookmarked_outliers.clone(),
            };
            let saved_items = Self::filter_curated_pool_without_discovery_caps(
                &status_scoped,
                &effective_spec,
                &self.study_notes,
            );
            let unique_channels: HashSet<&str> =
                saved_items.iter().map(|v| v.channel_id.as_str()).collect();
            self.visible_channel_count = unique_channels.len();
            self.visible_outliers = Vector::from(saved_items);
            return;
        }

        // Watchlist tracks explicitly chosen benchmark creators (including >50K channels discovered
        // via Cmd+K @handle), so bypass discovery subs/multiplier caps and apply group, duration,
        // hourly recency, and user-chosen Watchlist sort.
        if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
            let mut watched_ids: HashSet<&str> = HashSet::new();
            let mut watched_handles_lower: HashSet<String> = HashSet::new();
            for ch in self
                .watched_channels
                .iter()
                .filter(|c| self.channel_matches_watchlist_group(c))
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
                .all_cached_outliers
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
            let mut wl_spec = effective_spec;
            wl_spec.sort_by = self.watchlist_sort;
            let wl_items = Self::filter_curated_pool_without_discovery_caps(
                &watched_pool,
                &wl_spec,
                &self.study_notes,
            );
            let unique_channels: HashSet<&str> =
                wl_items.iter().map(|v| v.channel_id.as_str()).collect();
            self.visible_channel_count = unique_channels.len();
            self.visible_outliers = Vector::from(wl_items);
            return;
        }

        let source_pool: Vec<Arc<VideoOutlier>> = match &self.active_nav {
            NavTarget::AllOutliers => {
                if self.active_custom_query.is_some() {
                    self.current_pack_outliers.clone()
                } else {
                    self.all_cached_outliers.clone()
                }
            }
            NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist => {
                unreachable!("handled above without discovery caps")
            }
            NavTarget::CreatorLab(cid) => self
                .channel_dna_profiles
                .get(cid.as_ref())
                .map_or_else(Vec::new, |p| {
                    p.recent_uploads.iter().cloned().map(Arc::new).collect()
                }),
            NavTarget::RecentLookups | NavTarget::SwipeLibrary => Vec::new(),
            NavTarget::NichePack(pack_id) => {
                if !self.current_pack_outliers.is_empty()
                    && self
                        .current_pack_outliers
                        .first()
                        .is_some_and(|v| v.pack_id == pack_id.as_ref())
                {
                    self.current_pack_outliers.clone()
                } else {
                    self.all_cached_outliers
                        .iter()
                        .filter(|v| v.pack_id == pack_id.as_ref())
                        .cloned()
                        .collect()
                }
            }
        };

        let filtered = apply_local_filters(&source_pool, &effective_spec);
        let unique_channels: HashSet<&str> =
            filtered.iter().map(|v| v.channel_id.as_str()).collect();
        self.visible_channel_count = unique_channels.len();
        self.visible_outliers = Vector::from(filtered);
    }
}
