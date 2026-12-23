use super::{AppStore, NavTarget, StoreEvent};
use crate::theme::apply_from_settings;
use gpui_kit::{Context, SharedString, Window, component::notification::NotificationType};
use outspike_core::{
    i18n::{Locale, tr},
    models::{NichePack, RadarMode, UNLIMITED_MAX_SUBS, VideoOutlier},
    niche_presets::{
        CURATED_PACK_ICONS, PACK_INDIE_SAAS, builtin_niche_packs, contains_forbidden_emoji,
        generate_custom_pack_id,
    },
};
use outspike_storage::{
    db::{
        clear_transient_scan_cache, commit_scan_results, delete_custom_niche_pack, open_db,
        reset_builtin_niche_packs, set_self_channel_dna_flag, upsert_custom_niche_pack,
    },
    paths::AppPaths,
    settings::{AppSettings, ThemePreference, save_settings_to},
    thumb_cache::clear_thumbnail_cache_dir,
};
use std::{collections::HashSet, sync::Arc};

impl AppStore {
    /// Left sidebar Niche Pack click: switch active pack immediately from local pool without auto-triggering a live scan.
    /// Users explicitly trigger scanning via `Scout Active Pack`, right-click `Scout This Pack`, or `Cmd+R`.
    pub fn select_niche_pack(&mut self, pack_id: &SharedString, cx: &mut Context<Self>) {
        self.active_pack_id = pack_id.clone();
        self.active_custom_query = None;
        self.active_direct_banner = None;
        self.active_nav = NavTarget::NichePack(pack_id.clone());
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
            .all_cached_outliers
            .iter()
            .filter(|v| v.pack_id == pack_id.as_ref())
            .cloned()
            .collect();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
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

        if contains_forbidden_emoji(&raw_en)
            || contains_forbidden_emoji(&raw_zh)
            || contains_forbidden_emoji(&draft.icon)
            || clean_queries.iter().any(|q| contains_forbidden_emoji(q))
            || draft
                .disabled_queries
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
        let mut clean_disabled: Vec<String> = Vec::new();
        for raw_dis in &draft.disabled_queries {
            let dis = raw_dis.trim();
            if dis.is_empty() {
                continue;
            }
            if let Some(canonical) = clean_queries.iter().find(|q| q.eq_ignore_ascii_case(dis))
                && !clean_disabled
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(canonical))
            {
                clean_disabled.push(canonical.clone());
            }
        }

        draft = NichePack {
            id: pack_id.clone(),
            name_en,
            name_zh,
            icon: valid_icon,
            queries: clean_queries,
            disabled_queries: clean_disabled,
            default_lang: clean_lang.clone(),
            default_max_subs: clean_max_subs,
            is_builtin: false,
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
        self.active_nav = NavTarget::NichePack(pid_shared);
        self.search_lang = clean_lang.into();
        self.outlier_mode_filters.max_subs = clean_max_subs;
        if self.radar_mode == RadarMode::Outlier {
            self.filters.max_subs = clean_max_subs;
        }
        self.current_pack_outliers = self
            .all_cached_outliers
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

        if self.active_pack_id.as_ref() == pack_id {
            let fallback_id: SharedString = self
                .packs
                .first()
                .map_or_else(|| PACK_INDIE_SAAS.into(), |p| p.id.clone().into());
            self.active_pack_id = fallback_id;
        }
        if matches!(&self.active_nav, NavTarget::NichePack(active_id) if active_id.as_ref() == pack_id)
        {
            self.active_nav = NavTarget::AllOutliers;
            cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        }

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
        let migrated_source: Vec<Arc<VideoOutlier>> = self
            .current_pack_outliers
            .iter()
            .filter(|v| v.pack_id == source_pack_id)
            .cloned()
            .chain(
                self.all_cached_outliers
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
            disabled_queries: Vec::new(),
            default_lang: self.search_lang.to_string(),
            default_max_subs: self.filters.max_subs,
            is_builtin: false,
            sort_order: 100,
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
            self.merge_scanned_outliers(&migrated);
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
                        let _ = commit_scan_results(&conn, &cache_pack_key, &migrated, &[]);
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

    /// Returns the paired locale that `Cmd+L / Ctrl+L` (`toggle_locale`) switches to.
    #[must_use]
    pub fn alternate_locale(&self) -> Locale {
        self.settings
            .previous_locale
            .filter(|&prev| prev != self.locale)
            .unwrap_or_else(|| self.locale.default_alternate())
    }

    /// Explicitly switches the active UI language (`follow_system_locale = false`), records the
    /// previous locale for `Cmd+L / Ctrl+L` two-language toggling, and refreshes open windows & menus.
    pub fn set_locale(&mut self, next: Locale, cx: &mut Context<Self>) {
        let changed = self.locale != next || self.settings.follow_system_locale;
        if self.locale != next {
            self.settings.previous_locale = Some(self.locale);
            self.locale = next;
            self.settings.locale = next;
        }
        self.settings.follow_system_locale = false;
        crate::sync_runtime_ui_locale(self.locale, cx);
        if changed {
            self.persist_preferences_async(cx);
            cx.emit(StoreEvent::LocaleChanged(self.locale));
            cx.notify();
            cx.refresh_windows();
        }
    }

    /// Enables `follow_system_locale = true`, resolves the current OS locale immediately, and refreshes UI.
    pub fn set_follow_system_locale(&mut self, cx: &mut Context<Self>) {
        let sys_loc = crate::detect_system_locale();
        let locale_changed = self.locale != sys_loc;
        if locale_changed {
            self.settings.previous_locale = Some(self.locale);
            self.locale = sys_loc;
            self.settings.locale = sys_loc;
        }
        self.settings.follow_system_locale = true;
        crate::sync_runtime_ui_locale(self.locale, cx);
        self.persist_preferences_async(cx);
        if locale_changed {
            cx.emit(StoreEvent::LocaleChanged(self.locale));
        }
        cx.emit(StoreEvent::SettingsUpdated);
        cx.notify();
        cx.refresh_windows();
    }

    /// Hot-switches between the user's two most recently used locales without reloading the window (`Contract 6`).
    pub fn toggle_locale(&mut self, cx: &mut Context<Self>) {
        let next = self.alternate_locale();
        self.set_locale(next, cx);
    }

    /// Hot-switches Dark <-> Light theme by inverting the currently rendered effective appearance
    /// (`TI-BC-05`) while restoring `14px * scale` typography & corner radius (`BC-10` / `TI-BC-02`).
    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.settings.theme = ThemePreference::toggle_from_effective(self.theme_mode.is_dark());
        self.theme_mode = apply_from_settings(&self.settings, self.paths.is_isolated, None, cx);
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.notify();
    }

    /// Re-evaluates the effective theme when macOS/Windows/Linux switches system appearance while
    /// Outspike is configured to `ThemePreference::System` (`TI-BC-05`).
    pub fn on_os_appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.theme != ThemePreference::System {
            return;
        }
        let next_mode =
            apply_from_settings(&self.settings, self.paths.is_isolated, Some(window), cx);
        self.theme_mode = next_mode;
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.notify();
    }

    /// Applies an in-memory live preview of `draft` (appearance, scale, radius, icon slot, locale)
    /// without writing `settings.json` or touching disk (`SettingsDialog` live preview & rollback).
    pub fn preview_settings_in_memory(
        &mut self,
        draft: AppSettings,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let locale_changed = self.locale != draft.locale;
        if locale_changed {
            self.settings.previous_locale = Some(self.locale);
        }
        self.settings.locale = draft.locale;
        self.settings.follow_system_locale = draft.follow_system_locale;
        self.settings.theme = draft.theme;
        self.settings.theme_dark = draft.theme_dark;
        self.settings.theme_light = draft.theme_light;
        self.settings.ui_radius = draft.ui_radius;
        self.settings.ui_scale = draft.ui_scale;
        self.settings.app_icon = draft.app_icon;
        self.locale = draft.locale;

        crate::sync_runtime_ui_locale(self.locale, cx);
        self.theme_mode = apply_from_settings(&self.settings, self.paths.is_isolated, window, cx);

        if locale_changed {
            cx.emit(StoreEvent::LocaleChanged(self.locale));
        }
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.notify();
        cx.refresh_windows();
    }

    /// Atomically commits all SettingsDialog preferences (proxy, API key presence, locale,
    /// appearance mode/theme, radius, scale, app icon) and persists `settings.json`.
    pub fn commit_all_settings(
        &mut self,
        mut next_settings: AppSettings,
        has_api_key: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        next_settings.window = self.settings.window.clone();
        let clean = next_settings.sanitized();
        let locale_changed = self.locale != clean.locale;
        let prev_my_channel = self.settings.my_channel_handle.clone();

        self.proxy_uri = clean.proxy_url.clone().into();
        self.locale = clean.locale;
        self.has_api_key = has_api_key;
        self.settings = clean;

        if self.settings.my_channel_handle != prev_my_channel {
            let next_handle = self.settings.my_channel_handle.trim().to_owned();
            if next_handle.is_empty() {
                for prof in self.channel_dna_profiles.values_mut() {
                    if prof.is_self_channel {
                        Arc::make_mut(prof).is_self_channel = false;
                    }
                }
                self.self_channel_id = None;
                let db_path = self.paths.sqlite_db_path();
                cx.background_executor()
                    .spawn(async move {
                        if let Ok(conn) = open_db(&db_path) {
                            let _ = set_self_channel_dna_flag(&conn, None);
                        }
                    })
                    .detach();
            } else {
                let matched_cid = self
                    .channel_dna_profiles
                    .values()
                    .find(|p| {
                        p.channel_id == next_handle
                            || p.channel_handle.eq_ignore_ascii_case(&next_handle)
                            || p.channel_handle
                                .trim_start_matches('@')
                                .eq_ignore_ascii_case(next_handle.trim_start_matches('@'))
                    })
                    .map(|p| p.channel_id.clone());
                if let Some(cid) = matched_cid {
                    for (id, prof) in &mut self.channel_dna_profiles {
                        Arc::make_mut(prof).is_self_channel = id == &cid;
                    }
                    self.self_channel_id = Some(cid.clone());
                    let db_path = self.paths.sqlite_db_path();
                    cx.background_executor()
                        .spawn(async move {
                            if let Ok(conn) = open_db(&db_path) {
                                let _ = set_self_channel_dna_flag(&conn, Some(&cid));
                            }
                        })
                        .detach();
                } else {
                    self.self_channel_id = None;
                }
            }
            cx.emit(StoreEvent::CreatorLabUpdated);
        }

        crate::sync_runtime_ui_locale(self.locale, cx);
        self.theme_mode = apply_from_settings(&self.settings, self.paths.is_isolated, window, cx);
        self.persist_preferences_async(cx);

        if locale_changed {
            cx.emit(StoreEvent::LocaleChanged(self.locale));
        }
        cx.emit(StoreEvent::ThemeChanged(self.theme_mode));
        cx.emit(StoreEvent::SettingsUpdated);
        cx.notify();
        cx.refresh_windows();
    }

    /// Updates proxy URI & API key presence after `SettingsDialog` save.
    pub fn apply_saved_settings(
        &mut self,
        proxy_uri: &SharedString,
        has_api_key: bool,
        cx: &mut Context<Self>,
    ) {
        self.proxy_uri = proxy_uri.clone();
        self.settings.proxy_url = proxy_uri.to_string();
        self.has_api_key = has_api_key;
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.notify();
    }

    /// Clears transient 24h API cache, unbookmarked scan hits, and local `.jpg` thumbnails while keeping Saved Bookmarks.
    pub fn clear_local_caches_adopted(&mut self, cx: &mut Context<Self>) {
        self.all_cached_outliers.retain(|v| v.is_bookmarked);
        self.current_pack_outliers.retain(|v| v.is_bookmarked);
        for slot in &mut self.all_cached_outliers {
            Arc::make_mut(slot).local_thumb_path = None;
        }
        for slot in &mut self.bookmarked_outliers {
            Arc::make_mut(slot).local_thumb_path = None;
        }
        for prof in self.channel_dna_profiles.values_mut() {
            for upload in &mut Arc::make_mut(prof).recent_uploads {
                upload.local_thumb_path = None;
            }
        }
        self.last_source_was_cache = false;
        self.pack_scan_snapshots.clear();
        self.pool_provenance_by_pack.clear();
        self.session_inspection_cache.clear();
        self.session_inspection_lru.clear();
        self.compare_selected_ids.retain(|id| {
            self.all_cached_outliers.iter().any(|v| v.video_id == *id)
                || self.bookmarked_outliers.iter().any(|v| v.video_id == *id)
        });
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        if !self.selection_in_visible() {
            let first = self.visible_outliers.front().cloned();
            self.apply_selected_video(first, cx);
        }
        cx.emit(StoreEvent::CachesCleared);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    pub fn persist_sidebar_and_inspector_visibility(
        &mut self,
        show_sidebar: bool,
        show_inspector: bool,
        cx: &mut Context<Self>,
    ) {
        self.settings.window.left_sidebar_collapsed = !show_sidebar;
        self.settings.window.right_inspector_open = show_inspector;
        self.persist_preferences_async(cx);
    }

    pub(super) fn persist_preferences_async(&self, cx: &mut Context<Self>) {
        let snapshot = self.settings.clone();
        let path = self.paths.settings_file_path();
        cx.background_executor()
            .spawn(async move {
                let _ = save_settings_to(&path, &snapshot);
            })
            .detach();
    }
}

/// Clears local API cache + unbookmarked scan hits + `.jpg` thumbnail files on background executor.
pub fn clear_all_local_caches_blocking(paths: &AppPaths) -> anyhow::Result<u64> {
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    if db_path.exists() {
        let conn = open_db(&db_path)?;
        let _ = clear_transient_scan_cache(&conn)?;
        let _ = conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
    }
    let _ = clear_thumbnail_cache_dir(&thumb_dir)?;
    let _ = clear_thumbnail_cache_dir(&paths.storyboard_cache_dir())?;
    Ok(outspike_storage::thumb_cache::measure_local_cache_bytes(
        &db_path, &thumb_dir,
    ))
}
