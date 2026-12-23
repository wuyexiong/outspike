use super::forensics::{
    ForensicsJobOutcome, TranscriptJobOutcome, reconcile_forensics_with_materials,
};
use super::{AppStore, NavTarget, PoolScanProvenance, StoreEvent};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    CoreError,
    i18n::{Locale, PRIMARY_MOD},
    models::{
        FilterSpec, HotComment, NichePack, QuotaStatus, RadarMode, RecentLookup, ScanParams,
        TranscriptSegment, VideoOutlier,
    },
    niche_presets::effective_pack_for_mode,
    retention::{
        build_video_forensics_ext, extract_watch_page_signals_from_html, fetch_sponsor_segments,
        fetch_video_forensics_ext,
    },
    transcript::fetch_video_transcript_with_watch_html,
    youtube_api::{
        ChannelLookupRef, ChannelScoutResult, ScanStage, build_proxied_agent, inspect_single_video,
        run_four_stage_funnel_with_progress, scout_channel_uploads,
    },
};
use outspike_storage::{
    StorageError,
    db::{
        SqliteApiCache, commit_scan_results, get_video_forensics_ext,
        list_pack_scan_cache_timestamps, load_cached_pack_outliers, load_cached_pack_outliers_at,
        load_cached_teardown_record, open_db, read_today_pt_quota, save_transcript,
        upsert_video_forensics_ext,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    thumb_cache::{hydrate_existing_local_thumbnails, populate_outlier_thumbnails},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

enum DirectVideoOutcome {
    Loaded {
        outlier: Arc<VideoOutlier>,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

enum DirectChannelOutcome {
    Loaded {
        result: ChannelScoutResult,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

enum ScanOutcome {
    Loaded {
        outliers: Vec<Arc<VideoOutlier>>,
        quota: QuotaStatus,
        from_cache: bool,
        cache_pack_key: String,
        fetched_at_unix: i64,
        params: ScanParams,
    },
    MissingApiKey,
}

impl AppStore {
    /// Fetches a single pasted YouTube video ID + its channel's recent 15-upload baseline
    /// on `background_executor` (2--4 quota units) and opens it directly in the Inspector.
    pub fn inspect_video_by_id(
        &mut self,
        video_id: &str,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let vid = video_id.trim().to_owned();
        if vid.is_empty() {
            return;
        }
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let locale = self.locale;
        let progress_msg: SharedString = match locale {
            Locale::En => format!("Inspecting video {vid} + 15-upload baseline...").into(),
            Locale::ZhCn => format!("正在直拆视频 {vid} 与频道近 15 期基线...").into(),
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_direct_video_job(&paths, &vid, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.scan_generation != generation {
                    return;
                }
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(DirectVideoOutcome::Loaded {
                        outlier,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        let title = outlier.title.clone();
                        let mult = outlier.outlier_multiplier;
                        store.apply_direct_video_result(outlier, cx);
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        let msg: SharedString = match store.locale {
                            Locale::En => {
                                format!("Direct inspect ready ({mult:.1}x median): {title}").into()
                            }
                            Locale::ZhCn => {
                                format!("已直达拆解（频道中位数 {mult:.1}x）：{title}").into()
                            }
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(DirectVideoOutcome::MissingApiKey) => {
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

    /// Fetches a specific creator's recent long-form uploads by `@handle` or `UC...` channel ID
    /// on `background_executor` (3 quota units) and displays them in the center grid.
    pub fn scout_channel_direct(
        &mut self,
        channel_ref: ChannelLookupRef,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));

        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let locale = self.locale;
        let label = match &channel_ref {
            ChannelLookupRef::Handle(h) | ChannelLookupRef::Id(h) => h.clone(),
        };
        let progress_msg: SharedString = match locale {
            Locale::En => format!("Scouting channel {label} recent long-form uploads...").into(),
            Locale::ZhCn => format!("正在拉取频道 {label} 近期长视频基线...").into(),
        };
        self.scanning = true;
        self.scan_progress_label = progress_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: progress_msg,
        });

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_direct_channel_job(&paths, &channel_ref, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.scan_generation != generation {
                    return;
                }
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(DirectChannelOutcome::Loaded {
                        result,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        let ch_title = result.channel_title.clone();
                        let count = result.outliers.len();
                        store.apply_direct_channel_result(result, cx);
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        let msg: SharedString = match store.locale {
                            Locale::En => {
                                format!("Loaded {count} long-form uploads from {ch_title}.").into()
                            }
                            Locale::ZhCn => {
                                format!("已拉取 {ch_title} 近期 {count} 期长视频并按倍数排序。")
                                    .into()
                            }
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(DirectChannelOutcome::MissingApiKey) => {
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

    pub(super) fn spawn_scan_pipeline(
        &mut self,
        pack: NichePack,
        force_refresh: bool,
        user_initiated: bool,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let initial_msg: SharedString = locale.strings().status_scanning.into();
        self.scanning = true;
        self.scan_progress_label = initial_msg.clone();
        cx.emit(StoreEvent::ScanStateChanged {
            scanning: true,
            progress_label: initial_msg.clone(),
        });

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        let search_lang = self.search_lang.to_string();
        let radar_mode = self.radar_mode;
        let scan_filters = self.filters.clone();
        let allow_network = self.auto_network_fetch;
        let progress_slot: Arc<Mutex<SharedString>> = Arc::new(Mutex::new(initial_msg));
        let finished_flag = Arc::new(AtomicBool::new(false));

        let progress_writer = Arc::clone(&progress_slot);
        let finished_writer = Arc::clone(&finished_flag);

        // Poll shared stage progress every 80ms while background job runs so the CTA button & StatusBar update live.
        let progress_reader = Arc::clone(&progress_slot);
        let finished_reader = Arc::clone(&finished_flag);
        cx.spawn(async move |this, cx| {
            while !finished_reader.load(Ordering::Acquire) {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                if finished_reader.load(Ordering::Acquire) {
                    break;
                }
                let latest = progress_reader
                    .lock()
                    .ok()
                    .map_or_else(SharedString::default, |g| g.clone());
                let should_stop = this
                    .update(cx, |store, cx| {
                        if store.scan_generation != generation || !store.scanning {
                            return true;
                        }
                        if store.scan_progress_label != latest && !latest.is_empty() {
                            store.scan_progress_label = latest.clone();
                            cx.emit(StoreEvent::ScanStateChanged {
                                scanning: true,
                                progress_label: latest,
                            });
                            cx.notify();
                        }
                        false
                    })
                    .unwrap_or(true);
                if should_stop {
                    break;
                }
            }
        })
        .detach();

        let scanned_pack_id = pack.id.clone();
        let is_custom_blitz = scanned_pack_id.starts_with("custom:");
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let res = execute_scan_job(
                        &paths,
                        &pack,
                        &proxy_uri,
                        &search_lang,
                        radar_mode,
                        &scan_filters,
                        force_refresh,
                        allow_network,
                        locale,
                        &progress_writer,
                    );
                    finished_writer.store(true, Ordering::Release);
                    res
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.scan_generation != generation {
                    return;
                }
                store.scanning = false;
                store.scan_progress_label = SharedString::default();
                cx.emit(StoreEvent::ScanStateChanged {
                    scanning: false,
                    progress_label: SharedString::default(),
                });

                match outcome {
                    Ok(ScanOutcome::Loaded {
                        outliers,
                        quota,
                        from_cache,
                        cache_pack_key,
                        fetched_at_unix,
                        params,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        store
                            .pack_scan_snapshots
                            .insert(cache_pack_key.clone(), fetched_at_unix);
                        store.pool_provenance_by_pack.insert(
                            scanned_pack_id.clone(),
                            PoolScanProvenance {
                                pack_id: scanned_pack_id.clone(),
                                mode: radar_mode,
                                days: params.days,
                                search_order: params.search_order,
                                include_long: params.include_long,
                                cache_key: cache_pack_key,
                                fetched_at_unix,
                                from_cache,
                            },
                        );
                        store.merge_scanned_outliers(&outliers);
                        if is_custom_blitz
                            && let Some(ref custom_kw) = store.active_custom_query
                        {
                            let kw_str = custom_kw.to_string();
                            let meta = match store.locale {
                                Locale::En => format!("{} outlier hits", outliers.len()),
                                Locale::ZhCn => format!("命中 {} 条黑马", outliers.len()),
                            };
                            store.record_recent_lookup(
                                RecentLookup::for_keyword(kw_str, meta, Utc::now().timestamp()),
                                cx,
                            );
                        }
                        if is_custom_blitz {
                            store.current_pack_outliers = outliers;
                        } else if store.active_pack_id.as_ref() == scanned_pack_id {
                            store.current_pack_outliers = store
                                .all_cached_outliers
                                .iter()
                                .filter(|v| v.pack_id == scanned_pack_id)
                                .cloned()
                                .collect();
                        }
                        store.recompute_pack_counts();
                        store.recompute_visible_snapshot();
                        if !store.selection_in_visible() {
                            let first = store.visible_outliers.front().cloned();
                            store.apply_selected_video(first, cx);
                        }
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        cx.emit(StoreEvent::OutliersUpdated);
                    }
                    Ok(ScanOutcome::MissingApiKey) => {
                        store.has_api_key = false;
                        if user_initiated {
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
    }
}

fn format_stage_progress(stage: ScanStage, locale: Locale) -> SharedString {
    match stage {
        ScanStage::SearchingSeeds { current, total } => match locale {
            Locale::En => format!("1/5 Searching seeds ({current}/{total})...").into(),
            Locale::ZhCn => format!("1/5 检索种子句式 ({current}/{total})...").into(),
        },
        ScanStage::AuditingVideos { candidate_count } => match locale {
            Locale::En => format!("2/5 Auditing {candidate_count} videos...").into(),
            Locale::ZhCn => format!("2/5 批量核验 {candidate_count} 条候选长片...").into(),
        },
        ScanStage::FilteringChannels { channel_count } => match locale {
            Locale::En => format!("3/5 Filtering {channel_count} channels...").into(),
            Locale::ZhCn => format!("3/5 筛选 {channel_count} 个低粉频道...").into(),
        },
        ScanStage::MiningBaselines {
            small_channel_count,
        } => match locale {
            Locale::En => format!("4/5 Mining {small_channel_count} channel medians...").into(),
            Locale::ZhCn => format!("4/5 穿透 {small_channel_count} 个小号近15期中位数...").into(),
        },
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Background scan job explicitly captures isolated paths, pack config, dual-mode params, proxy, and progress slot without borrowing AppStore."
)]
fn execute_scan_job(
    paths: &AppPaths,
    pack: &NichePack,
    proxy_uri: &str,
    search_lang: &str,
    radar_mode: RadarMode,
    scan_filters: &FilterSpec,
    force_refresh: bool,
    allow_network: bool,
    locale: Locale,
    progress_slot: &Arc<Mutex<SharedString>>,
) -> anyhow::Result<ScanOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();

    let conn = open_db(&db_path)?;
    let norm_lang = search_lang.trim().to_ascii_lowercase();
    let effective_lang = if norm_lang.is_empty() {
        pack.default_lang.clone()
    } else {
        norm_lang
    };

    let params = ScanParams::for_pack_with_mode(pack, radar_mode, scan_filters, &effective_lang);
    let cache_pack_key = params.pack_scan_cache_key(pack, radar_mode, &effective_lang);
    let cache_ttl_secs = params.pack_scan_cache_ttl_secs();
    let now_unix = Utc::now().timestamp();

    if !force_refresh
        && let Some(mut cached) =
            load_cached_pack_outliers_at(&conn, &cache_pack_key, now_unix, cache_ttl_secs)?
    {
        hydrate_existing_local_thumbnails(&thumb_dir, &mut cached);
        let missing_thumbs = cached.iter().any(|v| v.local_thumb_path.is_none());
        if allow_network
            && missing_thumbs
            && let Ok(agent) = build_proxied_agent(proxy_uri)
        {
            let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut cached);
        }
        let fetched_at_unix = list_pack_scan_cache_timestamps(&conn)
            .ok()
            .and_then(|m| m.get(&cache_pack_key).copied())
            .unwrap_or(now_unix);
        let quota = read_today_pt_quota(&conn)?;
        return Ok(ScanOutcome::Loaded {
            outliers: cached,
            quota,
            from_cache: true,
            cache_pack_key,
            fetched_at_unix,
            params,
        });
    }

    if !allow_network {
        return Ok(ScanOutcome::MissingApiKey);
    }

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(ScanOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    // In Fresh Breakout mode on built-in packs, switch to 1--3 word high-recall topic seeds
    // tailored for `order=viewCount` while keeping pack.id / display names intact.
    let effective_pack = effective_pack_for_mode(pack, radar_mode);

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh { 0 } else { cache_ttl_secs };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut outliers, spent_entries) = run_four_stage_funnel_with_progress(
        &agent,
        &api_key,
        &effective_pack,
        &params,
        &mut sqlite_cache,
        |stage| {
            if let Ok(mut guard) = progress_slot.lock() {
                *guard = format_stage_progress(stage, locale);
            }
        },
    )?;

    commit_scan_results(&conn, &cache_pack_key, &outliers, &spent_entries)?;

    if !outliers.is_empty() {
        if let Ok(mut guard) = progress_slot.lock() {
            *guard = match locale {
                Locale::En => format!("5/5 Caching {} HD thumbnails...", outliers.len()).into(),
                Locale::ZhCn => format!("5/5 并发缓存 {} 张高清封面...", outliers.len()).into(),
            };
        }
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut outliers);
    }

    // Re-load from SQLite pack cache so existing bookmark flags on previously saved videos are preserved.
    if let Some(mut synced) = load_cached_pack_outliers_at(
        &conn,
        &cache_pack_key,
        Utc::now().timestamp(),
        cache_ttl_secs,
    )? {
        hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
        outliers = synced;
    }

    let quota = read_today_pt_quota(&conn)?;
    let fetched_at_unix = Utc::now().timestamp();
    Ok(ScanOutcome::Loaded {
        outliers,
        quota,
        from_cache: false,
        cache_pack_key,
        fetched_at_unix,
        params,
    })
}

fn execute_direct_video_job(
    paths: &AppPaths,
    video_id: &str,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<DirectVideoOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(DirectVideoOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh { 0 } else { 86_400 };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (outlier, spends) = inspect_single_video(&agent, &api_key, video_id, &mut sqlite_cache)?;
    let from_cache = spends.is_empty();
    let cache_key = format!("direct_video:{video_id}");
    let mut list = vec![outlier];
    commit_scan_results(&conn, &cache_key, &list, &spends)?;
    let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut list);

    if let Some(mut synced) = load_cached_pack_outliers(&conn, &cache_key)?
        && let Some(first) = synced.pop()
    {
        let mut arr = vec![first];
        hydrate_existing_local_thumbnails(&thumb_dir, &mut arr);
        list = arr;
    }

    let quota = read_today_pt_quota(&conn)?;
    let Some(final_outlier) = list.into_iter().next() else {
        anyhow::bail!("Direct video inspect returned empty record");
    };
    Ok(DirectVideoOutcome::Loaded {
        outlier: final_outlier,
        quota,
        from_cache,
    })
}

fn execute_direct_channel_job(
    paths: &AppPaths,
    channel_ref: &ChannelLookupRef,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<DirectChannelOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(DirectChannelOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh { 0 } else { 86_400 };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut result, spends) =
        scout_channel_uploads(&agent, &api_key, channel_ref, 20, &mut sqlite_cache)?;
    let from_cache = spends.is_empty();
    let cache_key = format!("direct_channel:{}", result.channel_id);
    commit_scan_results(&conn, &cache_key, &result.outliers, &spends)?;
    if !result.outliers.is_empty() {
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut result.outliers);
        if let Some(mut synced) = load_cached_pack_outliers(&conn, &cache_key)? {
            hydrate_existing_local_thumbnails(&thumb_dir, &mut synced);
            result.outliers = synced;
        }
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(DirectChannelOutcome::Loaded {
        result,
        quota,
        from_cache,
    })
}

pub(super) fn execute_transcript_job(
    paths: &AppPaths,
    video: &VideoOutlier,
    comments: &[HotComment],
    preferred_lang: &str,
    proxy_uri: &str,
    force_refresh: bool,
    also_extract_forensics: bool,
) -> anyhow::Result<TranscriptJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh
        && let Some(rec) = load_cached_teardown_record(&conn, &video.video_id)?
        && let Some(cached_transcript) = rec.transcript
    {
        let cached_forensics = if also_extract_forensics {
            get_video_forensics_ext(&conn, &video.video_id)?.map(|mut ext| {
                reconcile_forensics_with_materials(&mut ext, video, comments, &cached_transcript);
                ForensicsJobOutcome::Loaded {
                    forensics: Box::new(ext),
                    from_cache: true,
                }
            })
        } else {
            None
        };
        if cached_transcript.is_empty() {
            return Ok(TranscriptJobOutcome::Unavailable {
                reason: "No public captions (SQLite cached · click Retry Extract to re-check)"
                    .to_owned(),
                forensics: cached_forensics,
            });
        }
        return Ok(TranscriptJobOutcome::Loaded {
            segments: cached_transcript,
            from_cache: true,
            forensics: cached_forensics,
        });
    }

    let agent = build_proxied_agent(proxy_uri)?;
    let bundle = fetch_video_transcript_with_watch_html(
        &agent,
        &video.video_id,
        preferred_lang,
        proxy_uri,
        true,
    );

    let resolved_segments = match &bundle.transcript {
        Ok(segs) if !segs.is_empty() => {
            save_transcript(&conn, &video.video_id, segs)?;
            segs.as_slice()
        }
        Ok(_) | Err(CoreError::TranscriptUnavailable(_)) if bundle.watch_html.is_some() => {
            // Negative-cache confirmed captionless uploads when YouTube watch page was reachable
            // so switching back to this video never loops on repeated network requests.
            save_transcript(&conn, &video.video_id, &[])?;
            &[]
        }
        _ => &[],
    };

    let forensics_outcome = if also_extract_forensics {
        if let Some(ref html) = bundle.watch_html {
            let signals = extract_watch_page_signals_from_html(html, Some(video.duration_sec));
            let sponsor_segments = fetch_sponsor_segments(&agent, &video.video_id);
            let ext = build_video_forensics_ext(
                video,
                comments,
                resolved_segments,
                Some(signals),
                sponsor_segments,
                Utc::now().timestamp(),
            );
            upsert_video_forensics_ext(&conn, &ext)?;
            Some(ForensicsJobOutcome::Loaded {
                forensics: Box::new(ext),
                from_cache: false,
            })
        } else {
            let offline = build_video_forensics_ext(
                video,
                comments,
                resolved_segments,
                None,
                Vec::new(),
                Utc::now().timestamp(),
            );
            Some(ForensicsJobOutcome::Degraded {
                offline_forensics: Box::new(offline),
                reason: bundle
                    .watch_page_error
                    .unwrap_or_else(|| "Watch page unavailable".to_owned()),
            })
        }
    } else {
        None
    };

    match bundle.transcript {
        Ok(segments) if !segments.is_empty() => Ok(TranscriptJobOutcome::Loaded {
            segments,
            from_cache: false,
            forensics: forensics_outcome,
        }),
        Ok(_) => Ok(TranscriptJobOutcome::Unavailable {
            reason: "Video caption track contained zero spoken lines.".to_owned(),
            forensics: forensics_outcome,
        }),
        Err(CoreError::TranscriptUnavailable(msg)) => Ok(TranscriptJobOutcome::Unavailable {
            reason: msg,
            forensics: forensics_outcome,
        }),
        Err(err) => Ok(TranscriptJobOutcome::Unavailable {
            reason: err.to_string(),
            forensics: forensics_outcome,
        }),
    }
}

pub(super) fn execute_forensics_job(
    paths: &AppPaths,
    video: &VideoOutlier,
    comments: &[HotComment],
    transcript: &[TranscriptSegment],
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<ForensicsJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let conn = open_db(&db_path)?;

    if !force_refresh && let Some(mut cached) = get_video_forensics_ext(&conn, &video.video_id)? {
        reconcile_forensics_with_materials(&mut cached, video, comments, transcript);
        return Ok(ForensicsJobOutcome::Loaded {
            forensics: Box::new(cached),
            from_cache: true,
        });
    }

    let agent = build_proxied_agent(proxy_uri)?;
    let report = fetch_video_forensics_ext(&agent, video, comments, transcript);
    if report.watch_page_fetched {
        upsert_video_forensics_ext(&conn, &report.forensics)?;
        Ok(ForensicsJobOutcome::Loaded {
            forensics: Box::new(report.forensics),
            from_cache: false,
        })
    } else {
        Ok(ForensicsJobOutcome::Degraded {
            offline_forensics: Box::new(report.forensics),
            reason: report
                .watch_page_error
                .unwrap_or_else(|| "Watch page unavailable".to_owned()),
        })
    }
}
