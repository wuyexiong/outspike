use super::{AppStore, NavTarget, StoreEvent};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    i18n::{
        PRIMARY_MOD,
        tr::{radar, watchlist as tr_wl},
    },
    models::{QuotaStatus, SortBy, WatchedChannel, WatchlistDurationMode},
    youtube_api::{
        BatchResolveChannelsResult, ChannelLookupRef, WatchlistRefreshResult, build_proxied_agent,
        fast_scan_watchlist_rss, refresh_watchlist_channels, resolve_channels_for_watchlist,
    },
};
use outspike_storage::{
    StorageError,
    db::{
        DEFAULT_CACHE_TTL_SECS, SqliteApiCache, apply_watchlist_batch_with_stub_cleanup,
        commit_non_discovery_results, open_db, read_today_pt_quota, record_quota_spend_entry_at,
        remove_watched_channel, remove_watched_channels_batch, rename_watchlist_group,
        update_watched_channel_group, upsert_watched_channel, upsert_watched_channels_batch,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    thumb_cache::populate_outlier_thumbnails,
    watchlist_io::{WatchlistImportEntry, plan_watchlist_import_merge},
};
use std::{collections::VecDeque, sync::Arc};

pub(super) enum WatchlistDbOp {
    UpsertOne(WatchedChannel),
    UpsertBatch(Vec<WatchedChannel>),
    ApplyBatchWithStubCleanup {
        obsolete_stubs: Vec<String>,
        channels: Vec<WatchedChannel>,
        overwrite_group: bool,
    },
    UpdateGroup {
        channel_id: String,
        group_name: String,
    },
    RenameGroup {
        old_group: String,
        new_group: String,
    },
    RemoveOne(String),
    RemoveBatch(Vec<String>),
}

#[derive(Default)]
pub(super) struct WatchlistDbQueue {
    ops: VecDeque<WatchlistDbOp>,
    draining: bool,
}

enum WatchlistRefreshOutcome {
    Loaded {
        result: WatchlistRefreshResult,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

enum WatchlistImportResolveOutcome {
    Resolved {
        result: BatchResolveChannelsResult,
        quota: QuotaStatus,
    },
    MissingApiKey,
}

impl AppStore {
    /// Serializes Watchlist SQLite mutations in strict causal FIFO order on a single background
    /// drainer so rapid add/import/prune bursts never race out of order across worker threads.
    pub(super) fn enqueue_watchlist_db_op(&self, op: WatchlistDbOp, cx: &mut Context<Self>) {
        let should_spawn = {
            let mut q = self
                .watchlist_db_queue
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
        let queue = Arc::clone(&self.watchlist_db_queue);
        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                let conn = match open_db(&db_path) {
                    Ok(c) => c,
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "WatchlistDbQueue failed to open SQLite; retaining queued mutations"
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
                        WatchlistDbOp::UpsertOne(entry) => {
                            let _ = upsert_watched_channel(&conn, &entry);
                        }
                        WatchlistDbOp::UpsertBatch(batch) => {
                            let _ = upsert_watched_channels_batch(&conn, &batch);
                        }
                        WatchlistDbOp::ApplyBatchWithStubCleanup {
                            obsolete_stubs,
                            channels,
                            overwrite_group,
                        } => {
                            let _ = apply_watchlist_batch_with_stub_cleanup(
                                &conn,
                                &obsolete_stubs,
                                &channels,
                                overwrite_group,
                            );
                        }
                        WatchlistDbOp::UpdateGroup {
                            channel_id,
                            group_name,
                        } => {
                            let _ = update_watched_channel_group(&conn, &channel_id, &group_name);
                        }
                        WatchlistDbOp::RenameGroup {
                            old_group,
                            new_group,
                        } => {
                            let _ = rename_watchlist_group(&conn, &old_group, &new_group);
                        }
                        WatchlistDbOp::RemoveOne(cid) => {
                            let _ = remove_watched_channel(&conn, &cid);
                        }
                        WatchlistDbOp::RemoveBatch(ids) => {
                            let _ = remove_watched_channels_batch(&conn, &ids);
                        }
                    }
                }
            })
            .detach();
    }

    /// Zero-quota RSS Today Fast Scan: probes YouTube's official channel Atom RSS feeds (`0` quota)
    /// for tracked channels in the active group (or all tracked channels) and batch-queries `videos.list`
    /// (`1` unit per 50 videos) for live views, VPH, and channel multiplier.
    pub fn fast_scan_watchlist_rss_now(&mut self, cx: &mut Context<Self>) {
        if self.watchlist_refreshing || self.watchlist_rss_refreshing {
            return;
        }
        let targets = self.watchlist_filtered_channels();
        if targets.is_empty() {
            let msg = SharedString::new_static(tr_wl::toast_need_channel_for_rss(self.locale));
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg,
            });
            return;
        }

        self.watchlist_rss_refreshing = true;
        self.sync_scanning_flag();
        let locale = self.locale;
        let cred_epoch = self.credentials_epoch;
        let clear_epoch = self.current_cache_clear_epoch();
        let count = targets.len();
        let progress_msg: SharedString = tr_wl::job_rss_fast_scanning(locale, count).into();
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        if !self.auto_network_fetch {
            self.watchlist_rss_refreshing = false;
            self.sync_scanning_flag();
            if !self.scanning {
                self.scan_progress_label = SharedString::default();
            }
            cx.emit(StoreEvent::ScanStateChanged {
                scanning: self.scanning,
                progress_label: self.scan_progress_label.clone(),
            });
            cx.notify();
            return;
        }

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let duration_mode = self.watchlist_duration_mode;
        let max_age_days = self.watchlist_window_days;

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_watchlist_rss_job(
                        &paths,
                        &targets,
                        duration_mode,
                        max_age_days,
                        &proxy_uri,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.current_cache_clear_epoch() != clear_epoch {
                    return;
                }
                store.watchlist_rss_refreshing = false;
                store.sync_scanning_flag();
                if !store.scanning {
                    store.scan_progress_label = SharedString::default();
                }
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: store.scanning,
                    progress_label: store.scan_progress_label.clone(),
                });

                match outcome {
                    Ok(WatchlistRefreshOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = true;
                        }
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store.merge_existing_watched_channels_after_sync(
                            result.updated_channels,
                            cx,
                        );
                        let total_cnt = result.recent_outliers.len();
                        let fresh_24h_cnt = result
                            .recent_outliers
                            .iter()
                            .filter(|v| v.effective_age_hours() <= 24.0)
                            .count();
                        let probed = result.rss_probed_channels;
                        let failed = result.rss_failed_channels.len();
                        store.merge_known_outliers(&result.recent_outliers);
                        store.watchlist_sort = SortBy::ViewsPerHour;
                        store.recompute_visible_snapshot();
                        if !store.selection_in_visible() {
                            let first = store.visible_outliers.front().cloned();
                            store.apply_selected_video(first, cx);
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let kind = if probed == 0 && failed > 0 {
                            NotificationType::Warning
                        } else {
                            NotificationType::Success
                        };
                        let msg: SharedString = if failed > 0 {
                            tr_wl::toast_rss_ready_with_failed(
                                store.locale,
                                total_cnt,
                                fresh_24h_cnt,
                                probed,
                                failed,
                            )
                            .into()
                        } else {
                            tr_wl::toast_rss_ready_ok(
                                store.locale,
                                total_cnt,
                                fresh_24h_cnt,
                                probed,
                            )
                            .into()
                        };
                        cx.emit(StoreEvent::Notify { kind, message: msg });
                    }
                    Ok(WatchlistRefreshOutcome::MissingApiKey) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = false;
                        }
                        let msg: SharedString =
                            radar::toast_missing_api_key(store.locale, PRIMARY_MOD).into();
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        let message = store.resolve_background_job_error(&err, cred_epoch);
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Deep-refreshes tracked Watchlist channels in the active group (or all tracked channels)
    /// using `playlistItems.list(50)` (`1` unit/ch) + batched `videos.list`, updating subscriber &
    /// median baselines and pulling up to 50 uploads per channel according to `watchlist_duration_mode`.
    pub fn refresh_watchlist_now(&mut self, force_refresh: bool, cx: &mut Context<Self>) {
        if self.watchlist_refreshing || self.watchlist_rss_refreshing {
            return;
        }
        let targets = self.watchlist_filtered_channels();
        if targets.is_empty() {
            let msg = SharedString::new_static(tr_wl::toast_need_channel_for_refresh(self.locale));
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg,
            });
            return;
        }

        self.watchlist_refreshing = true;
        self.sync_scanning_flag();
        let locale = self.locale;
        let cred_epoch = self.credentials_epoch;
        let clear_epoch = self.current_cache_clear_epoch();
        let count = targets.len();
        let progress_msg: SharedString = tr_wl::job_deep_refreshing(locale, count).into();
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        if !self.auto_network_fetch {
            self.watchlist_refreshing = false;
            self.sync_scanning_flag();
            if !self.scanning {
                self.scan_progress_label = SharedString::default();
            }
            cx.emit(StoreEvent::ScanStateChanged {
                scanning: self.scanning,
                progress_label: self.scan_progress_label.clone(),
            });
            cx.notify();
            return;
        }

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let duration_mode = self.watchlist_duration_mode;

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_watchlist_refresh_job(
                        &paths,
                        &targets,
                        duration_mode,
                        &proxy_uri,
                        force_refresh,
                    )
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.current_cache_clear_epoch() != clear_epoch {
                    return;
                }
                store.watchlist_refreshing = false;
                store.sync_scanning_flag();
                if !store.scanning {
                    store.scan_progress_label = SharedString::default();
                }
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: store.scanning,
                    progress_label: store.scan_progress_label.clone(),
                });

                match outcome {
                    Ok(WatchlistRefreshOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = true;
                        }
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store.merge_existing_watched_channels_after_sync(
                            result.updated_channels,
                            cx,
                        );
                        let fresh_30d_cnt = result
                            .recent_outliers
                            .iter()
                            .filter(|v| v.age_days <= 30.0)
                            .count();
                        let total_cnt = result.recent_outliers.len();
                        store.merge_known_outliers(&result.recent_outliers);
                        if fresh_30d_cnt > 0 && store.watchlist_window_days.is_none() {
                            store.watchlist_window_days = Some(30);
                        }
                        store.recompute_visible_snapshot();
                        if !store.selection_in_visible() {
                            let first = store.visible_outliers.front().cloned();
                            store.apply_selected_video(first, cx);
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let msg: SharedString =
                            tr_wl::toast_deep_sync_ready(store.locale, fresh_30d_cnt, total_cnt)
                                .into();
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(WatchlistRefreshOutcome::MissingApiKey) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = false;
                        }
                        let msg: SharedString =
                            radar::toast_missing_api_key(store.locale, PRIMARY_MOD).into();
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        let message = store.resolve_background_job_error(&err, cred_epoch);
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Shared baseline-preserving Watchlist batch import engine.
    pub fn import_watchlist_entries(
        &mut self,
        entries: &[WatchlistImportEntry],
        cx: &mut Context<Self>,
    ) -> Result<usize, SharedString> {
        let locale = self.locale;
        if entries.is_empty() {
            return Err(SharedString::new_static(tr_wl::err_no_valid_to_import(
                locale,
            )));
        }

        let plan =
            plan_watchlist_import_merge(&self.watched_channels, entries, Utc::now().timestamp());
        let total_processed =
            plan.newly_added_count + plan.upgraded_ungrouped_count + plan.preserved_existing_count;

        if !plan.immediate_channels.is_empty() {
            let batch_to_save = plan.immediate_channels.clone();
            let _ = self.merge_updated_watched_channels(plan.immediate_channels);
            if matches!(self.active_nav, NavTarget::ChannelWatchlist) {
                self.recompute_visible_snapshot();
            }
            cx.emit(StoreEvent::OutliersUpdated);
            self.enqueue_watchlist_db_op(WatchlistDbOp::UpsertBatch(batch_to_save), cx);
        }

        let can_resolve_online =
            !plan.to_resolve_online.is_empty() && self.auto_network_fetch && self.has_api_key;
        if !can_resolve_online {
            let added_or_grouped = plan.newly_added_count + plan.upgraded_ungrouped_count;
            let preserved = plan.preserved_existing_count;
            let msg: SharedString = if preserved > 0 {
                tr_wl::toast_imported_offline_preserved(locale, added_or_grouped, preserved).into()
            } else {
                tr_wl::toast_imported_offline_new(locale, added_or_grouped).into()
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Success,
                message: msg,
            });
            cx.notify();
            return Ok(total_processed.max(1));
        }

        for req in plan.to_resolve_online {
            if !self.pending_watchlist_resolves.contains(&req) {
                self.pending_watchlist_resolves.push(req);
            }
        }
        if self.watchlist_importing {
            cx.notify();
        } else {
            self.spawn_next_watchlist_resolve_batch(cx);
        }

        Ok(total_processed.max(1))
    }

    fn spawn_next_watchlist_resolve_batch(&mut self, cx: &mut Context<Self>) {
        if self.watchlist_importing || self.pending_watchlist_resolves.is_empty() {
            return;
        }
        if !self.auto_network_fetch || !self.has_api_key {
            self.pending_watchlist_resolves.clear();
            return;
        }

        self.watchlist_importing = true;
        let to_resolve = std::mem::take(&mut self.pending_watchlist_resolves);
        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let cred_epoch = self.credentials_epoch;
        let clear_epoch = self.current_cache_clear_epoch();
        let pending_cnt = to_resolve.len();
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: tr_wl::toast_resolving_channels(self.locale, pending_cnt).into(),
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_watchlist_import_resolve_job(&paths, &to_resolve, &proxy_uri)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.current_cache_clear_epoch() != clear_epoch {
                    return;
                }
                store.watchlist_importing = false;
                match outcome {
                    Ok(WatchlistImportResolveOutcome::Resolved { result, quota }) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = true;
                        }
                        store.quota = quota.clone();
                        let imported_cnt = result.resolved.len();
                        let failed_cnt = result.failed_inputs.len();
                        store.merge_existing_watched_channels_after_sync(result.resolved, cx);
                        if matches!(store.active_nav, NavTarget::ChannelWatchlist) {
                            store.recompute_visible_snapshot();
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let msg: SharedString = if failed_cnt > 0 {
                            tr_wl::toast_imported_online_with_failed(
                                store.locale,
                                imported_cnt,
                                failed_cnt,
                            )
                            .into()
                        } else {
                            tr_wl::toast_imported_online_ok(store.locale, imported_cnt).into()
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: if imported_cnt > 0 {
                                NotificationType::Success
                            } else {
                                NotificationType::Warning
                            },
                            message: msg,
                        });
                    }
                    Ok(WatchlistImportResolveOutcome::MissingApiKey) => {
                        if store.credentials_epoch == cred_epoch {
                            store.has_api_key = false;
                        }
                        store.pending_watchlist_resolves.clear();
                        let msg: SharedString =
                            tr_wl::toast_saved_locally_need_api_key(store.locale, PRIMARY_MOD)
                                .into();
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Info,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        let message = store.resolve_background_job_error(&err, cred_epoch);
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message,
                        });
                    }
                }
                if !store.pending_watchlist_resolves.is_empty() {
                    store.spawn_next_watchlist_resolve_batch(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn execute_watchlist_refresh_job(
    paths: &AppPaths,
    watched: &[WatchedChannel],
    duration_mode: WatchlistDurationMode,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<WatchlistRefreshOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(WatchlistRefreshOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh {
        0
    } else {
        DEFAULT_CACHE_TTL_SECS
    };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut result, spends) = refresh_watchlist_channels(
        &agent,
        &api_key,
        watched,
        50,
        duration_mode,
        &mut sqlite_cache,
    )?;
    let from_cache = spends.is_empty();

    commit_non_discovery_results(
        &conn,
        "watchlist_weekly_radar",
        &result.recent_outliers,
        &spends,
    )?;

    if !result.recent_outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.recent_outliers);
        outspike_storage::db::sync_bookmark_flags_arcs(&conn, &mut result.recent_outliers)?;
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(WatchlistRefreshOutcome::Loaded {
        result,
        quota,
        from_cache,
    })
}

fn execute_watchlist_rss_job(
    paths: &AppPaths,
    watched: &[WatchedChannel],
    duration_mode: WatchlistDurationMode,
    max_age_days: Option<u32>,
    proxy_uri: &str,
) -> anyhow::Result<WatchlistRefreshOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(WatchlistRefreshOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    // Bypass stale 24h read cache on `videos.list` so RSS Fast Scan always fetches live views & VPH
    // (1 quota unit per 50 videos; 0 units when RSS finds no in-window video IDs).
    let mut live_cache = SqliteApiCache::new(&conn).with_ttl_secs(0);

    let (mut result, spends) = fast_scan_watchlist_rss(
        &agent,
        &api_key,
        watched,
        duration_mode,
        max_age_days,
        &mut live_cache,
    )?;
    let from_cache = spends.is_empty();

    commit_non_discovery_results(
        &conn,
        "watchlist_rss_fast_radar",
        &result.recent_outliers,
        &spends,
    )?;

    if !result.recent_outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.recent_outliers);
        outspike_storage::db::sync_bookmark_flags_arcs(&conn, &mut result.recent_outliers)?;
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(WatchlistRefreshOutcome::Loaded {
        result,
        quota,
        from_cache,
    })
}

fn execute_watchlist_import_resolve_job(
    paths: &AppPaths,
    requests: &[(ChannelLookupRef, String)],
    proxy_uri: &str,
) -> anyhow::Result<WatchlistImportResolveOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => {
            return Ok(WatchlistImportResolveOutcome::MissingApiKey);
        }
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(DEFAULT_CACHE_TTL_SECS);
    let (result, spends) =
        resolve_channels_for_watchlist(&agent, &api_key, requests, &mut sqlite_cache)?;

    let now_utc = Utc::now();
    for entry in &spends {
        let _ = record_quota_spend_entry_at(&conn, entry, now_utc);
    }
    let quota = read_today_pt_quota(&conn)?;
    Ok(WatchlistImportResolveOutcome::Resolved { result, quota })
}
