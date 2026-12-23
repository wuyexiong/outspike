use super::{AppStore, NavTarget, StoreEvent};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD},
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
        commit_scan_results, load_cached_pack_outliers, open_db, read_today_pt_quota,
        record_quota_spend_at, sync_watched_channels_resolving_stubs,
        upsert_watched_channels_batch,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    thumb_cache::{hydrate_existing_local_thumbnails, populate_outlier_thumbnails},
    watchlist_io::{WatchlistImportEntry, plan_watchlist_import_merge},
};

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
    /// Zero-quota RSS Today Fast Scan: probes YouTube's official channel Atom RSS feeds (`0` quota)
    /// for tracked channels in the active group (or all tracked channels) and batch-queries `videos.list`
    /// (`1` unit per 50 videos) for live views, VPH, and channel multiplier.
    pub fn fast_scan_watchlist_rss_now(&mut self, cx: &mut Context<Self>) {
        if self.watchlist_refreshing || self.watchlist_rss_refreshing {
            return;
        }
        let targets = self.watchlist_filtered_channels();
        if targets.is_empty() {
            let msg = self.locale.pick(
                "Add or select at least one tracked creator before running RSS Fast Scan.",
                "请先添加或选择至少一位关注频道后再执行 RSS 今日快扫。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg.into(),
            });
            return;
        }

        self.watchlist_rss_refreshing = true;
        let locale = self.locale;
        let count = targets.len();
        let progress_msg: SharedString = match locale {
            Locale::En => {
                format!("RSS fast-scanning {count} tracked channels (0-quota probe)...").into()
            }
            Locale::ZhCn => format!("正在 0 配额 RSS 快扫 {count} 个追踪频道最新视频...").into(),
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        if !self.auto_network_fetch {
            self.watchlist_rss_refreshing = false;
            self.scanning = false;
            self.scan_progress_label = SharedString::default();
            cx.emit(StoreEvent::ScanStateChanged {
                scanning: false,
                progress_label: SharedString::default(),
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
                store.watchlist_rss_refreshing = false;
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(WatchlistRefreshOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store.merge_updated_watched_channels(result.updated_channels);
                        let total_cnt = result.recent_outliers.len();
                        let fresh_24h_cnt = result
                            .recent_outliers
                            .iter()
                            .filter(|v| v.effective_age_hours() <= 24.0)
                            .count();
                        let probed = result.rss_probed_channels;
                        let failed = result.rss_failed_channels.len();
                        store.merge_scanned_outliers(&result.recent_outliers);
                        store.watchlist_sort = SortBy::ViewsPerHour;
                        store.recompute_pack_counts();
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
                        let msg: SharedString = match (store.locale, failed > 0) {
                            (Locale::En, false) => format!(
                                "RSS Fast Scan ready: {total_cnt} videos ({fresh_24h_cnt} in 24h) across {probed} channels."
                            )
                            .into(),
                            (Locale::En, true) => format!(
                                "RSS Fast Scan: {total_cnt} videos ({fresh_24h_cnt} in 24h) from {probed} channels ({failed} RSS failed/429, skipped safely)."
                            )
                            .into(),
                            (Locale::ZhCn, false) => format!(
                                "RSS 今日快扫完成：{probed} 个频道捕获 {total_cnt} 条视频（24h 内 {fresh_24h_cnt} 条）。"
                            )
                            .into(),
                            (Locale::ZhCn, true) => format!(
                                "RSS 今日快扫完成：{probed} 个频道成功获取 {total_cnt} 条视频（24h 内 {fresh_24h_cnt} 条，{failed} 个频道 RSS 429/超时已跳过）。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify { kind, message: msg });
                    }
                    Ok(WatchlistRefreshOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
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
            let msg = self.locale.pick(
                "Add at least one creator to Watchlist first.",
                "请先将至少一位对标作者加入追踪列表。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Info,
                message: msg.into(),
            });
            return;
        }

        self.watchlist_refreshing = true;
        let locale = self.locale;
        let count = targets.len();
        let progress_msg: SharedString = match locale {
            Locale::En => format!(
                "Deep-refreshing {count} tracked Watchlist creators (up to 50 uploads/ch)..."
            )
            .into(),
            Locale::ZhCn => {
                format!("正在深度强刷 {count} 位关注作者（单频道最多 50 期）...").into()
            }
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        if !self.auto_network_fetch {
            self.watchlist_refreshing = false;
            self.scanning = false;
            self.scan_progress_label = SharedString::default();
            cx.emit(StoreEvent::ScanStateChanged {
                scanning: false,
                progress_label: SharedString::default(),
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
                store.watchlist_refreshing = false;
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(WatchlistRefreshOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store.merge_updated_watched_channels(result.updated_channels);
                        let fresh_30d_cnt = result
                            .recent_outliers
                            .iter()
                            .filter(|v| v.age_days <= 30.0)
                            .count();
                        let total_cnt = result.recent_outliers.len();
                        store.merge_scanned_outliers(&result.recent_outliers);
                        if fresh_30d_cnt > 0 && store.watchlist_window_days.is_none() {
                            store.watchlist_window_days = Some(30);
                        }
                        store.recompute_pack_counts();
                        store.recompute_visible_snapshot();
                        if !store.selection_in_visible() {
                            let first = store.visible_outliers.front().cloned();
                            store.apply_selected_video(first, cx);
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "Deep Watchlist sync ready: {fresh_30d_cnt} uploads in 30d ({total_cnt} total refreshed)."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "深度强刷完成：近 30 天新增 {fresh_30d_cnt} 条视频（共刷新 {total_cnt} 条）。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(WatchlistRefreshOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "YouTube Data API v3 Key not configured. Open Settings ({PRIMARY_MOD}+,) to save your key."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "尚未配置 YouTube Data API v3 密钥，请按 {PRIMARY_MOD}+, 打开设置填入密钥。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Warning,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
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
            return Err(locale
                .pick(
                    "No valid Watchlist channels to import.",
                    "没有可导入的有效频道。",
                )
                .into());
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
            let db_path = self.paths.sqlite_db_path();
            cx.background_executor()
                .spawn(async move {
                    if let Ok(conn) = open_db(&db_path) {
                        let _ = upsert_watched_channels_batch(&conn, &batch_to_save);
                    }
                })
                .detach();
        }

        let can_resolve_online =
            !plan.to_resolve_online.is_empty() && self.auto_network_fetch && self.has_api_key;
        if !can_resolve_online {
            let added_or_grouped = plan.newly_added_count + plan.upgraded_ungrouped_count;
            let preserved = plan.preserved_existing_count;
            let msg: SharedString = match (locale, preserved > 0) {
                (Locale::En, false) => {
                    format!("Imported {added_or_grouped} channels into Watchlist.").into()
                }
                (Locale::En, true) => format!(
                    "Imported {added_or_grouped} new/grouped channels ({preserved} existing channels preserved)."
                )
                .into(),
                (Locale::ZhCn, false) => {
                    format!("已导入 {added_or_grouped} 个频道至追踪列表。").into()
                }
                (Locale::ZhCn, true) => format!(
                    "已导入/归组 {added_or_grouped} 个频道（{preserved} 个已有频道保留原分组与统计基线）。"
                )
                .into(),
            };
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Success,
                message: msg,
            });
            cx.notify();
            return Ok(total_processed.max(1));
        }

        if self.watchlist_importing {
            cx.notify();
            return Ok(total_processed.max(1));
        }

        self.watchlist_importing = true;
        let to_resolve = plan.to_resolve_online;
        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let pending_cnt = to_resolve.len();
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: match locale {
                Locale::En => format!("Resolving {pending_cnt} YouTube channels...").into(),
                Locale::ZhCn => format!("正在解析 {pending_cnt} 个 YouTube 频道信息...").into(),
            },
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
                store.watchlist_importing = false;
                match outcome {
                    Ok(WatchlistImportResolveOutcome::Resolved { result, quota }) => {
                        store.has_api_key = true;
                        store.quota = quota.clone();
                        let imported_cnt = result.resolved.len();
                        let failed_cnt = result.failed_inputs.len();
                        let obsolete_stubs = store.merge_updated_watched_channels(result.resolved);
                        let snapshot_rows = store.watched_channels.clone();
                        let db_path = store.paths.sqlite_db_path();
                        cx.background_executor()
                            .spawn(async move {
                                if let Ok(conn) = open_db(&db_path) {
                                    let _ = apply_watchlist_batch_with_stub_cleanup(
                                        &conn,
                                        &obsolete_stubs,
                                        &snapshot_rows,
                                        false,
                                    );
                                }
                            })
                            .detach();
                        if matches!(store.active_nav, NavTarget::ChannelWatchlist) {
                            store.recompute_visible_snapshot();
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                        let msg: SharedString = match (store.locale, failed_cnt > 0) {
                            (Locale::En, false) => {
                                format!("Imported {imported_cnt} channels into Watchlist.").into()
                            }
                            (Locale::En, true) => format!(
                                "Imported {imported_cnt} channels ({failed_cnt} could not be resolved)."
                            )
                            .into(),
                            (Locale::ZhCn, false) => {
                                format!("已批量导入 {imported_cnt} 个频道至追踪列表。").into()
                            }
                            (Locale::ZhCn, true) => format!(
                                "已批量导入 {imported_cnt} 个频道（{failed_cnt} 条未能解析）。"
                            )
                            .into(),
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
                        store.has_api_key = false;
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "Saved channels locally; configure YouTube Data API v3 Key in Settings ({PRIMARY_MOD}+,) to resolve @handles."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "频道已存入本地分组；按 {PRIMARY_MOD}+, 配置 YouTube API 密钥后即可联网解析 @handle。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Info,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Error,
                            message: format!("{err:#}").into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();

        Ok(total_processed.max(1))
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

    let _ = sync_watched_channels_resolving_stubs(&conn, watched, &result.updated_channels);
    commit_scan_results(
        &conn,
        "watchlist_weekly_radar",
        &result.recent_outliers,
        &spends,
    )?;

    if !result.recent_outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.recent_outliers);
        if let Some(mut synced) = load_cached_pack_outliers(&conn, "watchlist_weekly_radar")? {
            hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
            result.recent_outliers = synced;
        }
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

    let _ = sync_watched_channels_resolving_stubs(&conn, watched, &result.updated_channels);
    commit_scan_results(
        &conn,
        "watchlist_rss_fast_radar",
        &result.recent_outliers,
        &spends,
    )?;

    if !result.recent_outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.recent_outliers);
        if let Some(mut synced) = load_cached_pack_outliers(&conn, "watchlist_rss_fast_radar")? {
            hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
            result.recent_outliers = synced;
        }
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

    if !result.resolved.is_empty() {
        upsert_watched_channels_batch(&conn, &result.resolved)?;
    }
    let now_utc = Utc::now();
    for entry in &spends {
        let _ = record_quota_spend_at(&conn, &entry.endpoint, entry.units, now_utc);
    }
    let quota = read_today_pt_quota(&conn)?;
    Ok(WatchlistImportResolveOutcome::Resolved { result, quota })
}
