use super::{AppStore, StoreEvent};
use crate::theme::apply_from_settings;
use gpui_kit::{Context, SharedString, Window};
use outspike_core::i18n::Locale;
use outspike_storage::{
    db::{clear_transient_scan_cache, open_db, set_self_channel_dna_flag},
    paths::AppPaths,
    settings::{AppSettings, ThemePreference, save_settings_to},
    thumb_cache::clear_thumbnail_cache_dir,
};
use std::sync::{Arc, atomic::Ordering};

impl AppStore {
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
        next_settings.outlier_view_mode = self.outlier_view_mode;
        next_settings.fresh_view_mode = self.fresh_view_mode;
        let clean = next_settings.sanitized();
        let locale_changed = self.locale != clean.locale;
        let prev_my_channel = self.settings.my_channel_handle.clone();

        self.proxy_uri = clean.proxy_url.clone().into();
        self.locale = clean.locale;
        self.has_api_key = has_api_key;
        self.credentials_epoch = self.credentials_epoch.wrapping_add(1);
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

    pub const fn credentials_epoch(&self) -> u64 {
        self.credentials_epoch
    }

    /// Reverts optimistic `has_api_key` state if an asynchronous credential vault write/delete
    /// failed without any newer user credential edit intervening.
    pub fn revert_failed_api_key_commit(
        &mut self,
        expected_epoch: u64,
        fallback_has_key: bool,
        cx: &mut Context<Self>,
    ) {
        if self.credentials_epoch == expected_epoch && self.has_api_key != fallback_has_key {
            self.has_api_key = fallback_has_key;
            cx.emit(StoreEvent::SettingsUpdated);
            cx.notify();
        }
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
        self.credentials_epoch = self.credentials_epoch.wrapping_add(1);
        self.persist_preferences_async(cx);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.notify();
    }

    /// Advances `cache_clear_epoch` and cancels all active scan/watchlist/forensics generations
    /// immediately before `clear_all_local_caches_blocking` starts so in-flight background workers
    /// discard stale writes and cannot resurrect cleared entries.
    pub fn begin_cache_clear(&mut self, cx: &mut Context<Self>) -> u64 {
        let next_epoch = self.cache_clear_epoch.fetch_add(1, Ordering::AcqRel) + 1;
        self.scan_generation = self.scan_generation.wrapping_add(1);
        self.materials_generation = self.materials_generation.wrapping_add(1);
        self.creator_lab_generation = self.creator_lab_generation.wrapping_add(1);
        let was_scanning = self.scanning;
        self.pack_scanning = false;
        self.watchlist_refreshing = false;
        self.watchlist_rss_refreshing = false;
        self.watchlist_importing = false;
        self.pending_watchlist_resolves.clear();
        self.creator_lab_loading = false;
        self.creator_lab_status = SharedString::default();
        self.sync_scanning_flag();
        if was_scanning {
            self.scan_progress_label = SharedString::default();
            cx.emit(StoreEvent::ScanStateChanged {
                scanning: false,
                progress_label: SharedString::default(),
            });
        }
        cx.notify();
        next_epoch
    }

    /// Clears transient 24h API cache, unbookmarked scan hits, and local `.jpg` thumbnails while keeping Saved Bookmarks.
    pub fn clear_local_caches_adopted(&mut self, cx: &mut Context<Self>) {
        let _ = self.begin_cache_clear(cx);
        self.finish_cache_clear_adopted(cx);
    }

    /// Adopts completed background disk cache clear into `AppStore` RAM without double-bumping
    /// `cache_clear_epoch` (preserving any user actions initiated while `VACUUM` was running).
    pub fn finish_cache_clear_adopted(&mut self, cx: &mut Context<Self>) {
        self.outlier_pool.retain(|v| v.is_bookmarked);
        self.fresh_pool.retain(|v| v.is_bookmarked);
        self.current_pack_outliers.retain(|v| v.is_bookmarked);
        self.known_outliers.retain(|v| v.is_bookmarked);
        for pool in [
            &mut self.outlier_pool,
            &mut self.fresh_pool,
            &mut self.current_pack_outliers,
            &mut self.known_outliers,
            &mut self.bookmarked_outliers,
        ] {
            for slot in pool {
                Arc::make_mut(slot).local_thumb_path = None;
            }
        }
        for prof in self.channel_dna_profiles.values_mut() {
            for upload in &mut Arc::make_mut(prof).recent_uploads {
                upload.local_thumb_path = None;
            }
        }
        self.last_source_was_cache = false;
        self.pack_scan_snapshots.clear();
        self.pool_provenance_by_mode_pack.clear();
        self.session_inspection_cache.clear();
        self.session_inspection_lru.clear();
        self.compare_selected_ids.retain(|id| {
            self.known_outliers.iter().any(|v| v.video_id == *id)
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

    pub fn persist_sidebar_visibility(&mut self, show_sidebar: bool, cx: &mut Context<Self>) {
        self.settings.window.left_sidebar_collapsed = !show_sidebar;
        self.persist_preferences_async(cx);
    }

    pub fn record_window_bounds(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        if !width.is_finite() || !height.is_finite() {
            return;
        }
        let clamped_w = width.clamp(1120.0, 8192.0);
        let clamped_h = height.clamp(640.0, 8192.0);
        if (self.settings.window.width - clamped_w).abs() < 1.0
            && (self.settings.window.height - clamped_h).abs() < 1.0
        {
            return;
        }
        self.settings.window.width = clamped_w;
        self.settings.window.height = clamped_h;
        if !self.paths.is_isolated {
            self.persist_preferences_with_debounce(true, cx);
        }
    }

    pub(super) fn persist_preferences_async(&self, cx: &mut Context<Self>) {
        self.persist_preferences_with_debounce(false, cx);
    }

    fn persist_preferences_with_debounce(&self, debounce_resize: bool, cx: &mut Context<Self>) {
        let should_spawn = {
            let mut q = self
                .settings_save_queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            q.pending = Some(self.settings.clone());
            q.debounce_next |= debounce_resize;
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
        let queue = std::sync::Arc::clone(&self.settings_save_queue);
        let path = self.paths.settings_file_path();
        let bg_exec = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                loop {
                    let wait_debounce = {
                        let mut q = queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let wait = q.debounce_next;
                        q.debounce_next = false;
                        wait
                    };
                    if wait_debounce {
                        bg_exec.timer(std::time::Duration::from_millis(180)).await;
                    }
                    let next_snapshot = {
                        let mut q = queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if let Some(snap) = q.pending.take() {
                            snap
                        } else {
                            q.draining = false;
                            break;
                        }
                    };
                    let _ = save_settings_to(&path, &next_snapshot);
                }
            })
            .detach();
    }
}

#[derive(Default)]
pub(super) struct SettingsSaveQueue {
    pending: Option<outspike_storage::settings::AppSettings>,
    debounce_next: bool,
    draining: bool,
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
    Ok(outspike_storage::thumb_cache::measure_app_cache_bytes(
        paths,
    ))
}
