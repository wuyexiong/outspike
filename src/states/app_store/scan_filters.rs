use super::{
    AppStore, DirectInspectBanner, NavTarget, PackScope, PoolScanProvenance, PoolSourceKind,
    StoreEvent,
};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use imbl::Vector;
use outspike_core::{
    i18n::{Locale, tr::radar},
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
        return radar::age_just_now(locale).to_owned();
    }
    if clamped < 3_600 {
        let mins = clamped / 60;
        return radar::age_mins_ago(locale, mins);
    }
    let hours = clamped / 3_600;
    radar::age_hours_ago(locale, hours)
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
            PoolSourceKind::EmptyNotScanned => radar::ctx_pool_empty(locale).to_owned(),
            PoolSourceKind::ExactModeScan { mode, days, .. } => {
                let w = Self::format_window_tag(days);
                match mode {
                    RadarMode::FreshBreakout => radar::ctx_live_scan_fresh(locale, &w),
                    RadarMode::Outlier => radar::ctx_live_scan_outlier(locale, &w),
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
                    radar::ctx_merged_all_packs(locale, &orig_w)
                } else if orig_m == RadarMode::Outlier {
                    radar::ctx_merged_outlier(locale, &orig_w)
                } else {
                    radar::ctx_merged_fresh(locale, &orig_w)
                }
            }
        }
    }

    /// Concise single-line cache freshness and active seed summary.
    pub fn freshness_summary(&self, now_unix: i64, locale: Locale) -> String {
        let seeds_note = radar::ctx_seeds_ratio(
            locale,
            self.quota_estimate.enabled_seed_count,
            self.quota_estimate.total_seed_count,
        );

        match self.pool_source {
            PoolSourceKind::ExactModeScan {
                fetched_at_unix, ..
            } => {
                let age = fetched_at_unix.map_or_else(
                    || radar::age_just_now(locale).to_owned(),
                    |ts| format_cache_age_short(now_unix.saturating_sub(ts), locale),
                );
                radar::ctx_cache_fresh(locale, &age, &seeds_note)
            }
            PoolSourceKind::MergedOrMismatchedPool { .. } => {
                if let Some(ts) = self.exact_cache_fetched_at {
                    let age = format_cache_age_short(now_unix.saturating_sub(ts), locale);
                    radar::ctx_cached_click_load(locale, &age, &seeds_note)
                } else {
                    let win = Self::format_window_tag(self.scan_params.days);
                    radar::ctx_local_filter_only(
                        locale,
                        self.radar_mode.label(locale),
                        &win,
                        &seeds_note,
                    )
                }
            }
            PoolSourceKind::EmptyNotScanned => {
                if let Some(ts) = self.exact_cache_fetched_at {
                    let age = format_cache_age_short(now_unix.saturating_sub(ts), locale);
                    radar::ctx_cache_ready(locale, &age, &seeds_note)
                } else {
                    radar::ctx_unscanned_seeds_order(
                        locale,
                        &seeds_note,
                        self.scan_params.search_order.label(locale),
                    )
                }
            }
        }
    }

    /// Action button label for `btn-context-scan-mode`.
    pub fn action_button_label(&self, compact: bool, locale: Locale) -> String {
        if compact {
            if self.is_exact_mode_loaded() {
                return radar::ctx_btn_rescan_short(locale).to_owned();
            }
            if self.exact_cache_fetched_at.is_some() {
                return radar::ctx_btn_load_cache_short(locale).to_owned();
            }
            return radar::ctx_btn_live_scan_short(locale).to_owned();
        }

        let win = Self::format_window_tag(self.scan_params.days);
        if self.is_exact_mode_loaded() {
            return radar::ctx_btn_rescan_win(locale, &win);
        }
        if self.exact_cache_fetched_at.is_some() {
            return radar::ctx_btn_load_cache_win(locale, &win);
        }
        radar::ctx_btn_scan_mode_win(locale, self.radar_mode.label(locale), &win)
    }
}

impl AppStore {
    pub fn filters_for_mode(&self, mode: RadarMode) -> &FilterSpec {
        match mode {
            RadarMode::Outlier => &self.outlier_mode_filters,
            RadarMode::FreshBreakout => &self.fresh_mode_filters,
        }
    }

    pub fn active_scope(&self) -> &PackScope {
        match self.effective_list_nav() {
            NavTarget::FreshBreakouts => &self.fresh_scope,
            _ => &self.outlier_scope,
        }
    }

    pub fn set_radar_view_mode(&mut self, next_view: RadarViewMode, cx: &mut Context<Self>) {
        let changed = self.radar_view_mode != next_view;
        self.radar_view_mode = next_view;
        match self.effective_list_nav() {
            NavTarget::OutlierScout => {
                if self.outlier_view_mode != next_view
                    || self.settings.outlier_view_mode != next_view
                {
                    self.outlier_view_mode = next_view;
                    self.settings.outlier_view_mode = next_view;
                    self.persist_preferences_async(cx);
                }
            }
            NavTarget::FreshBreakouts => {
                if self.fresh_view_mode != next_view || self.settings.fresh_view_mode != next_view {
                    self.fresh_view_mode = next_view;
                    self.settings.fresh_view_mode = next_view;
                    self.persist_preferences_async(cx);
                }
            }
            _ => {
                self.non_discovery_view_mode = next_view;
            }
        }
        if changed {
            cx.emit(StoreEvent::ViewModeChanged(next_view));
            cx.notify();
        }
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
            self.pool_provenance_by_mode_pack
                .insert((prov.mode, prov.pack_id.clone()), prov);
        }
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Computes the synchronous 0ms mode-provenance, cache-freshness, and pre-scan quota context
    /// for the center discovery workbench (`OutlierScout` / `FreshBreakouts`).
    pub fn active_discovery_context(&self) -> Option<DiscoveryModeContext> {
        let (target_pack, is_all_packs_union) = match self.effective_list_nav() {
            NavTarget::OutlierScout | NavTarget::FreshBreakouts => {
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
                        default_lang: self.search_lang.to_string(),
                        default_max_subs: self.filters.max_subs,
                        sort_order: 999,
                        ..NichePack::default()
                    };
                    (adhoc, false)
                } else {
                    match self.active_scope() {
                        PackScope::Pack(pid) => {
                            let pack = self.packs.iter().find(|p| p.id == pid.as_ref())?.clone();
                            (pack, false)
                        }
                        PackScope::AllScanned => (self.active_pack()?, true),
                    }
                }
            }
            NavTarget::SavedBookmarks
            | NavTarget::ChannelWatchlist
            | NavTarget::CreatorLab(_)
            | NavTarget::RecentLookups
            | NavTarget::SwipeLibrary
            | NavTarget::VideoDetail(_) => return None,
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

        let active_mode_pool = self.pool_for_mode(self.radar_mode);
        let pool_total_count = if is_all_packs_union {
            active_mode_pool.len()
        } else if self.active_custom_query.is_some()
            && !self.current_pack_outliers.is_empty()
            && self
                .current_pack_outliers
                .first()
                .is_some_and(|v| v.pack_id == target_pack.id)
        {
            self.current_pack_outliers.len()
        } else {
            active_mode_pool
                .iter()
                .filter(|v| v.pack_id == target_pack.id)
                .count()
        };

        let default_days = match self.radar_mode {
            RadarMode::Outlier => 90,
            RadarMode::FreshBreakout => 7,
        };

        let pool_source = if is_all_packs_union {
            if pool_total_count == 0 {
                PoolSourceKind::EmptyNotScanned
            } else {
                PoolSourceKind::MergedOrMismatchedPool {
                    origin_mode: Some(self.radar_mode),
                    origin_days: Some(default_days),
                    is_all_packs_union: true,
                }
            }
        } else if let Some(prov) = self
            .pool_provenance_by_mode_pack
            .get(&(self.radar_mode, target_pack.id.clone()))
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
            let prov = self
                .pool_provenance_by_mode_pack
                .get(&(self.radar_mode, target_pack.id.clone()));
            PoolSourceKind::MergedOrMismatchedPool {
                origin_mode: prov.map_or(Some(self.radar_mode), |p| Some(p.mode)),
                origin_days: prov.map_or(Some(default_days), |p| Some(p.days)),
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

    /// Switches between `NavTarget::OutlierScout` (`RadarMode::Outlier`) and
    /// `NavTarget::FreshBreakouts` (`RadarMode::FreshBreakout`) while keeping each mode's
    /// pool, scope, view mode, and filter parameters completely isolated.
    pub fn set_radar_mode(&mut self, next_mode: RadarMode, cx: &mut Context<Self>) {
        let target_nav = match next_mode {
            RadarMode::Outlier => NavTarget::OutlierScout,
            RadarMode::FreshBreakout => NavTarget::FreshBreakouts,
        };
        if self.radar_mode == next_mode && self.active_nav == target_nav {
            return;
        }
        self.select_discover_nav(target_nav, cx);
    }

    /// Triggered by top Scope Bar `Scout` button or `Cmd+R` (`RefreshRadar`).
    pub fn scout_active_pack(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        if let NavTarget::VideoDetail(ref vid) = self.active_nav {
            if !vid.is_empty() {
                let target_vid = vid.to_string();
                self.inspect_video_by_id(&target_vid, force_refresh, cx);
            }
            return;
        }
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
            && matches!(
                self.active_nav,
                NavTarget::OutlierScout | NavTarget::FreshBreakouts
            )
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
            && matches!(
                self.active_nav,
                NavTarget::OutlierScout | NavTarget::FreshBreakouts
            )
        {
            self.scout_custom_keyword_inner(&custom_kw, force_refresh, cx);
            return;
        }

        let pack_id = match self.active_scope() {
            PackScope::Pack(pid) => pid.clone(),
            PackScope::AllScanned => self.active_pack_id.clone(),
        };
        self.active_pack_id = pack_id.clone();
        self.active_custom_query = None;
        self.active_direct_banner = None;
        let next_nav = match self.radar_mode {
            RadarMode::Outlier => {
                self.outlier_scope = PackScope::Pack(pack_id);
                NavTarget::OutlierScout
            }
            RadarMode::FreshBreakout => {
                self.fresh_scope = PackScope::Pack(pack_id);
                NavTarget::FreshBreakouts
            }
        };
        self.active_nav = next_nav.clone();
        cx.emit(StoreEvent::NavChanged(next_nav));

        if let Some(pack) = self.active_pack() {
            if effective_pack_for_mode(&pack, self.radar_mode).enabled_query_count() == 0 {
                let msg = SharedString::new_static(radar::toast_all_seeds_paused(self.locale));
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
        if !matches!(
            self.active_nav,
            NavTarget::OutlierScout | NavTarget::FreshBreakouts
        ) {
            self.active_nav = match self.radar_mode {
                RadarMode::Outlier => NavTarget::OutlierScout,
                RadarMode::FreshBreakout => NavTarget::FreshBreakouts,
            };
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        let lang = self.search_lang.to_string();
        let adhoc_pack = NichePack {
            id: format!("custom:{}", clean_kw.to_ascii_lowercase()),
            name_en: format!("Search: {clean_kw}"),
            name_zh: format!("突击搜索: {clean_kw}"),
            icon: "Search".to_owned(),
            queries: vec![clean_kw.to_string()],
            default_lang: lang,
            default_max_subs: self.filters.max_subs,
            sort_order: 999,
            ..NichePack::default()
        };

        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        self.spawn_scan_pipeline(adhoc_pack, force_refresh, true, generation, cx);
        cx.notify();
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

    pub(super) fn filter_curated_pool_without_discovery_caps(
        pool: &[Arc<VideoOutlier>],
        spec: &FilterSpec,
        study_notes: &HashMap<String, VideoStudyNote>,
    ) -> Vec<Arc<VideoOutlier>> {
        let kw = spec.keyword.trim();
        let kw_lower = if kw.is_ascii() {
            kw.to_ascii_lowercase()
        } else {
            kw.to_lowercase()
        };
        let tag_needle = kw_lower.trim_start_matches('#').trim();
        let mut items: Vec<Arc<VideoOutlier>> = pool
            .iter()
            .filter(|item| {
                if let Some(req_style) = spec.style
                    && item.content_style != req_style
                {
                    return false;
                }
                if !kw_lower.is_empty() {
                    let title_match = outspike_core::scoring::contains_case_insensitive_fast(
                        &item.title,
                        &kw_lower,
                    );
                    let ch_match = title_match
                        || outspike_core::scoring::contains_case_insensitive_fast(
                            &item.channel_title,
                            &kw_lower,
                        );
                    let note_match = ch_match
                        || study_notes.get(&item.video_id).is_some_and(|n| {
                            outspike_core::scoring::contains_case_insensitive_fast(
                                &n.takeaway_note,
                                &kw_lower,
                            ) || (!tag_needle.is_empty()
                                && n.tags.iter().any(|t| {
                                    outspike_core::scoring::contains_case_insensitive_fast(
                                        t, tag_needle,
                                    )
                                }))
                        });
                    if !note_match {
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

    fn apply_hidden_partition(
        &mut self,
        candidates: Vec<Arc<VideoOutlier>>,
    ) -> Vec<Arc<VideoOutlier>> {
        if self.hidden_video_ids.is_empty() {
            self.visible_hidden_ids.clear();
            self.show_hidden_videos = false;
            return candidates;
        }
        let mut normal = Vec::with_capacity(candidates.len());
        let mut hidden = Vec::new();
        for item in candidates {
            if self.hidden_video_ids.contains(&item.video_id) {
                hidden.push(item);
            } else {
                normal.push(item);
            }
        }
        self.visible_hidden_ids = hidden.iter().map(|v| v.video_id.clone()).collect();
        if self.show_hidden_videos {
            if hidden.is_empty() {
                self.show_hidden_videos = false;
                normal
            } else {
                hidden
            }
        } else {
            normal
        }
    }

    fn commit_visible_items(&mut self, items: Vec<Arc<VideoOutlier>>) {
        let unique_channels: HashSet<&str> = items.iter().map(|v| v.channel_id.as_str()).collect();
        self.visible_channel_count = unique_channels.len();
        self.visible_outliers = Vector::from(items.clone());
        self.visible_outliers_arc = Arc::new(items);
        self.visible_revision = self.visible_revision.wrapping_add(1);
    }

    pub(super) fn recompute_visible_snapshot(&mut self) {
        let mut effective_spec = self.filters.clone();
        effective_spec.pack_id = None;
        let list_nav = self.effective_list_nav().clone();

        // Direct URL/ID or @handle inspection bypasses strict discovery caps (max_subs, min_multiplier,
        // max_age_days, per_channel cap) so creators can study any benchmark video or channel freely.
        if matches!(
            list_nav,
            NavTarget::OutlierScout | NavTarget::FreshBreakouts
        ) && self.active_direct_banner.is_some()
        {
            let direct_items = Self::filter_curated_pool_without_discovery_caps(
                &self.current_pack_outliers,
                &effective_spec,
                &self.study_notes,
            );
            let direct_items = if matches!(
                self.active_direct_banner,
                Some(DirectInspectBanner::Video { .. })
            ) {
                self.visible_hidden_ids.clear();
                self.show_hidden_videos = false;
                direct_items
            } else {
                self.apply_hidden_partition(direct_items)
            };
            self.commit_visible_items(direct_items);
            return;
        }

        // Saved Bookmarks are explicitly curated by the user (including high-sub benchmark videos
        // inspected via Cmd+K URLs), so they must never be silently hidden by discovery thresholds.
        if matches!(list_nav, NavTarget::SavedBookmarks) {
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
            let saved_items = self.apply_hidden_partition(saved_items);
            self.commit_visible_items(saved_items);
            return;
        }

        // Watchlist tracks explicitly chosen benchmark creators (including >50K channels discovered
        // via Cmd+K @handle), so bypass discovery subs/multiplier caps and apply group, single-creator
        // focus, duration, hourly recency, and user-chosen Watchlist sort over `known_outliers`.
        if matches!(list_nav, NavTarget::ChannelWatchlist) {
            let wl_items = self.compute_watchlist_visible_outliers(&effective_spec);
            let wl_items = self.apply_hidden_partition(wl_items);
            self.commit_visible_items(wl_items);
            return;
        }

        let source_pool: Vec<Arc<VideoOutlier>> = match &list_nav {
            NavTarget::OutlierScout | NavTarget::VideoDetail(_) => {
                if self.active_custom_query.is_some() {
                    self.current_pack_outliers.clone()
                } else {
                    match &self.outlier_scope {
                        PackScope::AllScanned => self.outlier_pool.clone(),
                        PackScope::Pack(pack_id) => self
                            .outlier_pool
                            .iter()
                            .filter(|v| v.pack_id == pack_id.as_ref())
                            .cloned()
                            .collect(),
                    }
                }
            }
            NavTarget::FreshBreakouts => {
                if self.active_custom_query.is_some() {
                    self.current_pack_outliers.clone()
                } else {
                    match &self.fresh_scope {
                        PackScope::AllScanned => self.fresh_pool.clone(),
                        PackScope::Pack(pack_id) => self
                            .fresh_pool
                            .iter()
                            .filter(|v| v.pack_id == pack_id.as_ref())
                            .cloned()
                            .collect(),
                    }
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
        };

        let filtered = if self.hidden_video_ids.is_empty() {
            self.visible_hidden_ids.clear();
            self.show_hidden_videos = false;
            apply_local_filters(&source_pool, &effective_spec)
        } else {
            let mut normal_source = Vec::with_capacity(source_pool.len());
            let mut hidden_source = Vec::new();
            for item in source_pool {
                if self.hidden_video_ids.contains(&item.video_id) {
                    hidden_source.push(item);
                } else {
                    normal_source.push(item);
                }
            }
            let mut hidden_spec = effective_spec.clone();
            hidden_spec.max_per_channel = 0;
            let hidden_filtered = apply_local_filters(&hidden_source, &hidden_spec);
            self.visible_hidden_ids = hidden_filtered.iter().map(|v| v.video_id.clone()).collect();
            if self.show_hidden_videos {
                if hidden_filtered.is_empty() {
                    self.show_hidden_videos = false;
                    apply_local_filters(&normal_source, &effective_spec)
                } else {
                    hidden_filtered
                }
            } else {
                apply_local_filters(&normal_source, &effective_spec)
            }
        };
        self.commit_visible_items(filtered);
    }
}
