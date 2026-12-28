use super::{AppStore, NavTarget, PackScope, StoreEvent};
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    i18n::tr,
    models::{NichePack, RadarMode, UNLIMITED_MAX_SUBS, VideoOutlier},
    niche_presets::{
        CURATED_PACK_ICONS, PACK_INDIE_SAAS, builtin_niche_packs, contains_forbidden_emoji,
        find_builtin_pack, generate_custom_pack_id,
    },
};
use outspike_storage::db::{
    commit_scan_results_for_mode, delete_custom_niche_pack, open_db, reset_builtin_niche_packs,
    reset_single_builtin_niche_pack, set_niche_pack_pinned, update_builtin_niche_pack_config,
    upsert_custom_niche_pack,
};
use std::{collections::HashSet, sync::Arc};

fn sanitize_disabled_list(queries: &[String], raw_disabled: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw_dis in raw_disabled {
        let dis = raw_dis.trim();
        if dis.is_empty() {
            continue;
        }
        if let Some(canonical) = queries.iter().find(|q| q.eq_ignore_ascii_case(dis))
            && !out.iter().any(|seen| seen.eq_ignore_ascii_case(canonical))
        {
            out.push(canonical.clone());
        }
    }
    out
}

impl AppStore {
    /// Selects `PackScope::AllScanned` or `PackScope::Pack(id)` inside the active discovery intent
    /// (`OutlierScout` or `FreshBreakouts`) without auto-triggering a live API scan.
    pub fn select_pack_scope(&mut self, scope: PackScope, cx: &mut Context<Self>) {
        self.active_custom_query = None;
        self.active_direct_banner = None;
        self.show_hidden_videos = false;

        if !matches!(
            self.active_nav,
            NavTarget::OutlierScout | NavTarget::FreshBreakouts
        ) {
            self.active_nav = match self.radar_mode {
                RadarMode::Outlier => NavTarget::OutlierScout,
                RadarMode::FreshBreakout => NavTarget::FreshBreakouts,
            };
        }

        if let PackScope::Pack(ref pack_id) = scope {
            self.active_pack_id = pack_id.clone();
            if let Some(pack) = self.active_pack() {
                let next_lang: SharedString = pack.default_lang.clone().into();
                let mut filters_changed = false;
                if self.search_lang != next_lang {
                    self.search_lang = next_lang;
                    filters_changed = true;
                }
                if self.radar_mode == RadarMode::Outlier
                    && self.filters.max_subs != pack.default_max_subs
                {
                    self.filters.max_subs = pack.default_max_subs;
                    self.outlier_mode_filters.max_subs = pack.default_max_subs;
                    filters_changed = true;
                }
                if filters_changed {
                    cx.emit(StoreEvent::FiltersSynced);
                }
            }
            self.current_pack_outliers = self
                .pool_for_mode(self.radar_mode)
                .iter()
                .filter(|v| v.pack_id == pack_id.as_ref())
                .cloned()
                .collect();
        } else {
            self.current_pack_outliers.clear();
        }

        match self.active_nav {
            NavTarget::FreshBreakouts => self.fresh_scope = scope,
            _ => self.outlier_scope = scope,
        }

        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Convenience pack selector: switches to `PackScope::Pack(pack_id)` inside the active discovery
    /// intent (defaulting to `OutlierScout` if currently on a Studio/Watchlist page).
    pub fn select_niche_pack(&mut self, pack_id: &SharedString, cx: &mut Context<Self>) {
        if !matches!(
            self.active_nav,
            NavTarget::OutlierScout | NavTarget::FreshBreakouts
        ) {
            self.select_discover_nav(
                match self.radar_mode {
                    RadarMode::Outlier => NavTarget::OutlierScout,
                    RadarMode::FreshBreakout => NavTarget::FreshBreakouts,
                },
                cx,
            );
        }
        self.select_pack_scope(PackScope::Pack(pack_id.clone()), cx);
    }

    /// Optimistically toggles `is_pinned` on any built-in or custom Niche Pack (`0ms`) and persists to SQLite.
    pub fn toggle_pack_pinned(&mut self, pack_id: &str, cx: &mut Context<Self>) -> Option<bool> {
        let trimmed = pack_id.trim();
        let mut next_packs: Vec<NichePack> = self.packs.iter().cloned().collect();
        let target = next_packs.iter_mut().find(|p| p.id == trimmed)?;
        target.is_pinned = !target.is_pinned;
        let next_pinned = target.is_pinned;

        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(next_packs);
        cx.emit(StoreEvent::PacksUpdated);
        cx.notify();

        let paths = self.paths.clone();
        let pid_owned = trimmed.to_owned();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = set_niche_pack_pinned(&conn, &pid_owned, next_pinned);
                }
            })
            .detach();

        Some(next_pinned)
    }

    /// Saves dual-track seed and preference edits on an existing built-in Niche Pack (`is_builtin = true`)
    /// while keeping its ID, bilingual titles, icon, and sort order locked.
    pub fn save_builtin_niche_pack_seeds(
        &mut self,
        draft: &NichePack,
        cx: &mut Context<Self>,
    ) -> Result<NichePack, SharedString> {
        let locale = self.locale;
        let trimmed_id = draft.id.trim();
        let Some(existing) = self
            .packs
            .iter()
            .find(|p| p.id == trimmed_id && p.is_builtin)
            .cloned()
        else {
            return Err(tr::workspace::err_custom_pack_not_found(locale).into());
        };

        let clean_queries: Vec<String> = draft
            .queries
            .iter()
            .map(|q| q.trim().to_owned())
            .filter(|q| !q.is_empty())
            .collect();
        if clean_queries.is_empty() {
            return Err(tr::workspace::err_pack_queries_empty(locale).into());
        }
        let clean_fresh_queries: Vec<String> = draft
            .fresh_queries
            .iter()
            .map(|q| q.trim().to_owned())
            .filter(|q| !q.is_empty())
            .collect();

        if clean_queries.iter().any(|q| contains_forbidden_emoji(q))
            || draft
                .disabled_queries
                .iter()
                .any(|q| contains_forbidden_emoji(q))
            || clean_fresh_queries
                .iter()
                .any(|q| contains_forbidden_emoji(q))
            || draft
                .disabled_fresh_queries
                .iter()
                .any(|q| contains_forbidden_emoji(q))
        {
            return Err(tr::workspace::err_pack_emoji_forbidden(locale).into());
        }

        let clean_lang = {
            let l = draft.default_lang.trim().to_ascii_lowercase();
            if l.is_empty() { "en".to_owned() } else { l }
        };
        let clean_max_subs = if draft.default_max_subs == UNLIMITED_MAX_SUBS {
            UNLIMITED_MAX_SUBS
        } else {
            draft.default_max_subs.max(1_000)
        };
        let clean_disabled = sanitize_disabled_list(&clean_queries, &draft.disabled_queries);
        let clean_disabled_fresh =
            sanitize_disabled_list(&clean_fresh_queries, &draft.disabled_fresh_queries);

        let updated = NichePack {
            queries: clean_queries,
            disabled_queries: clean_disabled,
            fresh_queries: clean_fresh_queries,
            disabled_fresh_queries: clean_disabled_fresh,
            default_lang: clean_lang.clone(),
            default_max_subs: clean_max_subs,
            is_pinned: draft.is_pinned,
            ..existing
        };

        let mut next_packs: Vec<NichePack> = self.packs.iter().cloned().collect();
        if let Some(slot) = next_packs.iter_mut().find(|p| p.id == updated.id) {
            *slot = updated.clone();
        }
        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(next_packs);

        if self.active_pack_id.as_ref() == updated.id {
            self.search_lang = clean_lang.into();
            self.outlier_mode_filters.max_subs = clean_max_subs;
            if self.radar_mode == RadarMode::Outlier {
                self.filters.max_subs = clean_max_subs;
            }
            cx.emit(StoreEvent::FiltersSynced);
        }

        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();

        let paths = self.paths.clone();
        let persisted = updated.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = paths.ensure_dirs();
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = update_builtin_niche_pack_config(&conn, &persisted);
                }
            })
            .detach();

        Ok(updated)
    }

    /// Restores a single built-in Niche Pack's dual-track seeds back to factory defaults (preserving `is_pinned`).
    pub fn restore_single_builtin_pack(
        &mut self,
        pack_id: &str,
        cx: &mut Context<Self>,
    ) -> Option<NichePack> {
        let trimmed = pack_id.trim();
        let mut factory = find_builtin_pack(trimmed)?;
        let current_pinned = self
            .packs
            .iter()
            .find(|p| p.id == trimmed)
            .map_or(factory.is_pinned, |p| p.is_pinned);
        factory.is_pinned = current_pinned;

        let mut next_packs: Vec<NichePack> = self.packs.iter().cloned().collect();
        if let Some(slot) = next_packs.iter_mut().find(|p| p.id == trimmed) {
            *slot = factory.clone();
        }
        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(next_packs);

        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();

        let paths = self.paths.clone();
        let pid_owned = trimmed.to_owned();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = reset_single_builtin_niche_pack(&conn, &pid_owned);
                }
            })
            .detach();

        Some(factory)
    }

    /// Creates or updates a user-defined custom Niche Pack (`is_builtin = false`), updates the left sidebar
    /// immediately (`0ms`), and persists to SQLite `niche_packs` on `background_executor`.
    pub fn save_custom_niche_pack(
        &mut self,
        mut draft: NichePack,
        editing_existing_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<NichePack, SharedString> {
        let locale = self.locale;
        let raw_en = draft.name_en.trim().to_owned();
        let raw_zh = draft.name_zh.trim().to_owned();
        if raw_en.is_empty() && raw_zh.is_empty() {
            return Err(tr::workspace::err_pack_name_empty(locale).into());
        }

        let clean_queries: Vec<String> = draft
            .queries
            .iter()
            .map(|q| q.trim().to_owned())
            .filter(|q| !q.is_empty())
            .collect();
        if clean_queries.is_empty() {
            return Err(tr::workspace::err_pack_queries_empty(locale).into());
        }

        let clean_fresh_queries: Vec<String> = draft
            .fresh_queries
            .iter()
            .map(|q| q.trim().to_owned())
            .filter(|q| !q.is_empty())
            .collect();

        if contains_forbidden_emoji(&raw_en)
            || contains_forbidden_emoji(&raw_zh)
            || contains_forbidden_emoji(&draft.icon)
            || clean_queries.iter().any(|q| contains_forbidden_emoji(q))
            || draft
                .disabled_queries
                .iter()
                .any(|q| contains_forbidden_emoji(q))
            || clean_fresh_queries
                .iter()
                .any(|q| contains_forbidden_emoji(q))
            || draft
                .disabled_fresh_queries
                .iter()
                .any(|q| contains_forbidden_emoji(q))
        {
            return Err(tr::workspace::err_pack_emoji_forbidden(locale).into());
        }

        let name_en = if raw_en.is_empty() {
            raw_zh.clone()
        } else {
            raw_en
        };
        let name_zh = if raw_zh.is_empty() {
            name_en.clone()
        } else {
            raw_zh
        };

        let icon_trimmed = draft.icon.trim();
        let valid_icon = if CURATED_PACK_ICONS.contains(&icon_trimmed) {
            icon_trimmed.to_owned()
        } else {
            "Layers".to_owned()
        };

        let pack_id = if let Some(existing_id) = editing_existing_id {
            let trimmed_id = existing_id.trim();
            if self
                .packs
                .iter()
                .any(|p| p.id == trimmed_id && p.is_builtin)
            {
                return Err(tr::workspace::err_builtin_pack_overwrite(locale).into());
            }
            trimmed_id.to_owned()
        } else if !draft.id.trim().is_empty() && !self.packs.iter().any(|p| p.id == draft.id.trim())
        {
            draft.id.trim().to_owned()
        } else {
            let existing_ids: Vec<&str> = self.packs.iter().map(|p| p.id.as_str()).collect();
            generate_custom_pack_id(&name_en, &name_zh, &existing_ids)
        };

        let sort_order = self.packs.iter().find(|p| p.id == pack_id).map_or_else(
            || {
                let max_existing = self.packs.iter().map(|p| p.sort_order).max().unwrap_or(90);
                max_existing.max(90) + 10
            },
            |existing| existing.sort_order,
        );

        let clean_lang = {
            let l = draft.default_lang.trim().to_ascii_lowercase();
            if l.is_empty() { "en".to_owned() } else { l }
        };
        let clean_max_subs = if draft.default_max_subs == UNLIMITED_MAX_SUBS {
            UNLIMITED_MAX_SUBS
        } else {
            draft.default_max_subs.max(1_000)
        };
        let clean_disabled = sanitize_disabled_list(&clean_queries, &draft.disabled_queries);
        let clean_disabled_fresh =
            sanitize_disabled_list(&clean_fresh_queries, &draft.disabled_fresh_queries);
        let is_new_pack =
            editing_existing_id.is_none() && !self.packs.iter().any(|p| p.id == pack_id);
        let clean_pinned = if is_new_pack && !draft.is_pinned {
            true
        } else {
            draft.is_pinned
        };

        draft = NichePack {
            id: pack_id.clone(),
            name_en,
            name_zh,
            icon: valid_icon,
            queries: clean_queries,
            disabled_queries: clean_disabled,
            fresh_queries: clean_fresh_queries,
            disabled_fresh_queries: clean_disabled_fresh,
            default_lang: clean_lang.clone(),
            default_max_subs: clean_max_subs,
            is_builtin: false,
            is_pinned: clean_pinned,
            sort_order,
        };

        let mut next_packs: Vec<NichePack> = self
            .packs
            .iter()
            .filter(|p| p.id != pack_id)
            .cloned()
            .collect();
        next_packs.push(draft.clone());
        next_packs.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.id.cmp(&b.id))
        });

        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(next_packs);

        let pid_shared: SharedString = pack_id.into();
        self.active_pack_id = pid_shared.clone();
        self.active_custom_query = None;
        if matches!(self.active_nav, NavTarget::FreshBreakouts) {
            self.fresh_scope = PackScope::Pack(pid_shared);
        } else {
            self.outlier_scope = PackScope::Pack(pid_shared);
            self.active_nav = NavTarget::OutlierScout;
        }
        self.search_lang = clean_lang.into();
        self.outlier_mode_filters.max_subs = clean_max_subs;
        if self.radar_mode == RadarMode::Outlier {
            self.filters.max_subs = clean_max_subs;
        }
        self.current_pack_outliers = self
            .pool_for_mode(self.radar_mode)
            .iter()
            .filter(|v| v.pack_id == draft.id)
            .cloned()
            .collect();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::FiltersSynced);
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();

        let paths = self.paths.clone();
        let persisted = draft.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = paths.ensure_dirs();
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = upsert_custom_niche_pack(&conn, &persisted);
                }
            })
            .detach();

        Ok(draft)
    }

    /// Deletes a user-created custom Niche Pack (`is_builtin = false`) from memory and SQLite `niche_packs`.
    pub fn delete_custom_niche_pack(
        &mut self,
        pack_id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        let locale = self.locale;
        let Some(existing) = self.packs.iter().find(|p| p.id == pack_id).cloned() else {
            return Err(tr::workspace::err_custom_pack_not_found(locale).into());
        };
        if existing.is_builtin {
            return Err(tr::workspace::err_builtin_pack_delete(locale).into());
        }

        let next_packs: Vec<NichePack> = self
            .packs
            .iter()
            .filter(|p| p.id != pack_id)
            .cloned()
            .collect();
        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(next_packs);

        let was_active_pack = self.active_pack_id.as_ref() == pack_id;
        if was_active_pack && self.pack_scanning {
            self.scan_generation = self.scan_generation.wrapping_add(1);
            self.pack_scanning = false;
            self.sync_scanning_flag();
            if !self.scanning {
                self.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });
            }
        }
        if was_active_pack {
            let fallback_id: SharedString = self
                .packs
                .first()
                .map_or_else(|| PACK_INDIE_SAAS.into(), |p| p.id.clone().into());
            self.active_pack_id = fallback_id;
        }
        if matches!(&self.outlier_scope, PackScope::Pack(active_id) if active_id.as_ref() == pack_id)
        {
            self.outlier_scope = PackScope::AllScanned;
        }
        if matches!(&self.fresh_scope, PackScope::Pack(active_id) if active_id.as_ref() == pack_id)
        {
            self.fresh_scope = PackScope::AllScanned;
        }

        // Purge transient unbookmarked scan hits and provenance belonging exclusively to the deleted pack.
        self.outlier_pool
            .retain(|v| v.pack_id != pack_id || v.is_bookmarked);
        self.fresh_pool
            .retain(|v| v.pack_id != pack_id || v.is_bookmarked);
        self.current_pack_outliers
            .retain(|v| v.pack_id != pack_id || v.is_bookmarked);
        self.known_outliers
            .retain(|v| v.pack_id != pack_id || v.is_bookmarked);
        self.pool_provenance_by_mode_pack
            .remove(&(RadarMode::Outlier, pack_id.to_owned()));
        self.pool_provenance_by_mode_pack
            .remove(&(RadarMode::FreshBreakout, pack_id.to_owned()));
        let raw_colon = format!("{pack_id}:");
        let snapshot_prefix_exact = format!("pack_outliers:{pack_id}");
        let snapshot_prefix_colon = format!("pack_outliers:{pack_id}:");
        self.pack_scan_snapshots.retain(|k, _| {
            k != pack_id
                && !k.starts_with(&raw_colon)
                && k != &snapshot_prefix_exact
                && !k.starts_with(&snapshot_prefix_colon)
        });
        let active_ids: HashSet<&str> = self
            .known_outliers
            .iter()
            .chain(self.bookmarked_outliers.iter())
            .map(|v| v.video_id.as_str())
            .collect();
        let prev_cmp = self.compare_selected_ids.len();
        self.compare_selected_ids
            .retain(|id| active_ids.contains(id.as_str()));
        if self.compare_selected_ids.len() != prev_cmp {
            cx.emit(StoreEvent::CompareSelectionChanged);
        }

        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }

        let msg: SharedString =
            tr::workspace::toast_deleted_custom_pack(locale, existing.display_name(locale)).into();
        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg,
        });
        cx.notify();

        let paths = self.paths.clone();
        let pid_owned = pack_id.to_owned();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = delete_custom_niche_pack(&conn, &pid_owned);
                }
            })
            .detach();

        Ok(())
    }

    /// Resets all 9 built-in Niche Packs back to factory defaults while keeping user custom packs intact.
    pub fn reset_builtin_packs(&mut self, cx: &mut Context<Self>) {
        let mut merged = builtin_niche_packs();
        for custom in self.packs.iter().filter(|p| !p.is_builtin) {
            merged.push(custom.clone());
        }
        merged.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.id.cmp(&b.id))
        });

        self.packs_mutation_epoch = self.packs_mutation_epoch.wrapping_add(1);
        self.packs = Arc::from(merged);

        let msg = tr::workspace::toast_reset_builtin_packs(self.locale);
        cx.emit(StoreEvent::PacksUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg.into(),
        });
        cx.notify();

        let paths = self.paths.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = paths.ensure_dirs();
                if let Ok(conn) = open_db(&paths.sqlite_db_path()) {
                    let _ = reset_builtin_niche_packs(&conn);
                }
            })
            .detach();
    }

    /// One-click promotes the active `Cmd+K` keyword blitz (or an explicit keyword) into a permanent
    /// custom Niche Pack in the left sidebar and migrates any already-discovered blitz hits into it.
    pub fn promote_custom_query_to_niche_pack(
        &mut self,
        keyword_override: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<NichePack, SharedString> {
        let locale = self.locale;
        let raw_kw = keyword_override
            .or_else(|| self.active_custom_query.as_ref().map(ToString::to_string))
            .unwrap_or_default();
        let clean_kw = raw_kw.trim().to_owned();
        if clean_kw.is_empty() {
            return Err(tr::workspace::err_no_active_keyword_promote(locale).into());
        }

        let source_pack_id = format!("custom:{}", clean_kw.to_ascii_lowercase());
        let active_mode = self.radar_mode;
        let migrated_source: Vec<Arc<VideoOutlier>> = self
            .current_pack_outliers
            .iter()
            .filter(|v| v.pack_id == source_pack_id)
            .cloned()
            .chain(
                self.pool_for_mode(active_mode)
                    .iter()
                    .filter(|v| v.pack_id == source_pack_id)
                    .cloned(),
            )
            .collect();

        let draft = NichePack {
            id: String::new(),
            name_en: clean_kw.clone(),
            name_zh: clean_kw.clone(),
            icon: "Search".to_owned(),
            queries: vec![clean_kw.clone()],
            fresh_queries: vec![clean_kw],
            default_lang: self.search_lang.to_string(),
            default_max_subs: self.filters.max_subs,
            is_builtin: false,
            is_pinned: true,
            sort_order: 100,
            ..NichePack::default()
        };

        let saved = self.save_custom_niche_pack(draft, None, cx)?;

        // Migrate any already-loaded hits from the temporary `custom:<kw>` blitz into the new pack
        let mut migrated: Vec<Arc<VideoOutlier>> = Vec::new();
        let mut seen = HashSet::new();
        for item in migrated_source {
            if seen.insert(item.video_id.clone()) {
                let mut cloned = (*item).clone();
                cloned.pack_id.clone_from(&saved.id);
                cloned.lane_label.clone_from(&saved.name_en);
                migrated.push(Arc::new(cloned));
            }
        }
        if !migrated.is_empty() {
            self.merge_scanned_outliers_for_mode(active_mode, &migrated);
            self.current_pack_outliers.clone_from(&migrated);
            self.recompute_pack_counts();
            self.recompute_visible_snapshot();
            if !self.selection_in_visible() {
                let first = self.visible_outliers.front().cloned();
                self.apply_selected_video(first, cx);
            }
            cx.emit(StoreEvent::OutliersUpdated);

            let db_path = self.paths.sqlite_db_path();
            let cache_pack_key = if saved.default_lang.eq_ignore_ascii_case("en") {
                saved.id.clone()
            } else {
                format!("{}:{}", saved.id, saved.default_lang)
            };
            cx.background_executor()
                .spawn(async move {
                    if let Ok(conn) = open_db(&db_path) {
                        let _ = commit_scan_results_for_mode(
                            &conn,
                            &cache_pack_key,
                            active_mode,
                            &migrated,
                            &[],
                        );
                    }
                })
                .detach();
        }

        let toast: SharedString =
            tr::workspace::toast_promoted_custom_pack(locale, saved.display_name(locale)).into();
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: toast,
        });
        cx.notify();
        Ok(saved)
    }
}
