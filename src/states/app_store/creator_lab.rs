use super::{AppStore, DirectInspectBanner, NavTarget, StoreEvent};
use chrono::Utc;
use gpui_kit::{Context, SharedString, component::notification::NotificationType};
use outspike_core::{
    creator_lab::ChannelDnaProfile,
    i18n::{Locale, PRIMARY_MOD},
    models::{QuotaStatus, RecentLookup, RecentLookupKind, VideoOutlier, WatchedChannel},
    scoring::format_compact_views,
    youtube_api::{
        ChannelLookupRef, ChannelScoutResult, QuickSearchTarget, build_proxied_agent,
        clean_channel_handle, fetch_channel_dna_profile, parse_quick_search_target,
    },
};
use outspike_storage::{
    StorageError,
    db::{
        DEFAULT_CACHE_TTL_SECS, DEFAULT_RECENT_LOOKUPS_LIMIT, SqliteApiCache,
        apply_watchlist_batch_with_stub_cleanup, clear_recent_lookups, commit_scan_results,
        delete_recent_lookup, get_channel_dna_profile, open_db, read_today_pt_quota,
        set_self_channel_dna_flag, upsert_channel_dna_profile, upsert_recent_lookup,
    },
    paths::AppPaths,
    secrets::read_youtube_api_key_with_paths,
    thumb_cache::{hydrate_existing_local_thumbnails, populate_outlier_thumbnails},
};
use std::sync::Arc;

enum CreatorLabJobOutcome {
    Loaded {
        profile: Box<ChannelDnaProfile>,
        quota: QuotaStatus,
        from_cache: bool,
    },
    MissingApiKey,
}

impl AppStore {
    /// Topbar `Cmd+K` Enter action (Step 1.3 three-in-one router):
    /// - YouTube video URL / short link / bare 11-char ID -> direct 1--4 unit inspection in Right Inspector;
    /// - YouTube channel URL / `@handle` / `UC...` -> direct 3 unit channel recent uploads scout;
    /// - Normal keyword phrase -> universal all-domain outlier blitz search.
    pub fn scout_custom_keyword(
        &mut self,
        keyword: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let raw: SharedString = keyword.into();
        let Some(target) = parse_quick_search_target(raw.as_ref()) else {
            return;
        };

        match target {
            QuickSearchTarget::VideoId(video_id) => {
                self.inspect_video_by_id(&video_id, false, cx);
            }
            QuickSearchTarget::ChannelHandle(handle) => {
                self.open_creator_lab_by_ref(ChannelLookupRef::Handle(handle), false, false, cx);
            }
            QuickSearchTarget::ChannelId(cid) => {
                self.open_creator_lab_by_ref(ChannelLookupRef::Id(cid), false, false, cx);
            }
            QuickSearchTarget::Keyword(clean) => {
                let clean_kw: SharedString = clean.into();
                self.scout_custom_keyword_inner(&clean_kw, false, cx);
            }
        }
    }

    /// Records a `Cmd+K` video, channel, or keyword lookup into in-memory history and SQLite `recent_lookups`.
    pub fn record_recent_lookup(&mut self, entry: RecentLookup, cx: &mut Context<Self>) {
        self.recent_lookups
            .retain(|existing| existing.lookup_key != entry.lookup_key);
        self.recent_lookups.insert(0, entry.clone());
        if self.recent_lookups.len() > DEFAULT_RECENT_LOOKUPS_LIMIT {
            self.recent_lookups.truncate(DEFAULT_RECENT_LOOKUPS_LIMIT);
        }
        cx.emit(StoreEvent::RecentLookupsUpdated);
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = upsert_recent_lookup(&conn, &entry, DEFAULT_RECENT_LOOKUPS_LIMIT);
                }
            })
            .detach();
    }

    /// Re-opens a recent `Cmd+K` lookup from local memory / 24h SQLite cache at 0 API quota when available.
    pub fn reopen_recent_lookup(&mut self, entry: &RecentLookup, cx: &mut Context<Self>) {
        let mut refreshed = entry.clone();
        refreshed.last_used_unix = Utc::now().timestamp();
        self.record_recent_lookup(refreshed, cx);

        match entry.lookup_kind {
            RecentLookupKind::Video => {
                if let Some(cached) = self
                    .all_cached_outliers
                    .iter()
                    .find(|v| v.video_id == entry.target_value)
                    .cloned()
                {
                    self.last_source_was_cache = true;
                    self.apply_direct_video_result(cached, cx);
                } else {
                    self.inspect_video_by_id(&entry.target_value, false, cx);
                }
            }
            RecentLookupKind::Channel => {
                let is_self = self.self_channel_id.as_deref() == Some(entry.target_value.as_str());
                let lookup_ref = if entry.target_value.starts_with("UC") {
                    ChannelLookupRef::Id(entry.target_value.clone())
                } else {
                    ChannelLookupRef::Handle(entry.target_value.clone())
                };
                self.open_creator_lab_by_ref(lookup_ref, is_self, false, cx);
            }
            RecentLookupKind::Keyword => {
                let kw: SharedString = entry.target_value.clone().into();
                let custom_pack_id = format!("custom:{}", entry.target_value.to_ascii_lowercase());
                let cached_hits: Vec<Arc<VideoOutlier>> = self
                    .all_cached_outliers
                    .iter()
                    .filter(|v| v.pack_id == custom_pack_id)
                    .cloned()
                    .collect();
                if !cached_hits.is_empty() && !self.auto_network_fetch {
                    self.filters.keyword.clear();
                    self.active_direct_banner = None;
                    self.active_custom_query = Some(kw);
                    self.active_nav = NavTarget::AllOutliers;
                    self.current_pack_outliers = cached_hits;
                    self.last_source_was_cache = true;
                    self.recompute_visible_snapshot();
                    let first = self.visible_outliers.front().cloned();
                    self.apply_selected_video(first, cx);
                    cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
                    cx.emit(StoreEvent::OutliersUpdated);
                    cx.notify();
                } else {
                    self.scout_custom_keyword_inner(&kw, false, cx);
                }
            }
        }
    }

    pub fn remove_recent_lookup(&mut self, lookup_key: &str, cx: &mut Context<Self>) {
        let key_owned = lookup_key.to_owned();
        self.recent_lookups
            .retain(|entry| entry.lookup_key != key_owned);
        cx.emit(StoreEvent::RecentLookupsUpdated);
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = delete_recent_lookup(&conn, &key_owned);
                }
            })
            .detach();
    }

    pub fn clear_all_recent_lookups(&mut self, cx: &mut Context<Self>) {
        if self.recent_lookups.is_empty() {
            return;
        }
        self.recent_lookups.clear();
        cx.emit(StoreEvent::RecentLookupsUpdated);
        let msg = self.locale.pick(
            "Cleared recent lookup history.",
            "已清空最近直拆与搜索历史。",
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
                    let _ = clear_recent_lookups(&conn);
                }
            })
            .detach();
    }

    /// Opens the Creator Lab workbench for the user's bound `My Channel` (or onboarding card if unbound).
    pub fn open_my_channel_lab(&mut self, cx: &mut Context<Self>) {
        if let Some(cid) = self.self_channel_id.clone()
            && self.channel_dna_profiles.contains_key(&cid)
        {
            let shared: SharedString = cid.into();
            self.active_creator_channel_id = Some(shared.clone());
            self.active_nav = NavTarget::CreatorLab(shared);
            cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
            cx.emit(StoreEvent::CreatorLabUpdated);
            cx.notify();
            return;
        }

        let configured = self.settings.my_channel_handle.trim().to_owned();
        if !configured.is_empty() && self.auto_network_fetch {
            self.bind_and_open_my_channel(&configured, cx);
            return;
        }

        self.active_creator_channel_id = None;
        self.active_nav = NavTarget::CreatorLab(SharedString::default());
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.notify();
    }

    /// Normalizes a pasted `@handle`, `youtube.com/@handle`, or `UC...` ID, binds it as `My Channel`,
    /// persists `settings.my_channel_handle`, and opens its Creator Lab profile.
    pub fn bind_and_open_my_channel(&mut self, raw_input: &str, cx: &mut Context<Self>) {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            let msg = self.locale.pick(
                "Enter your YouTube @handle, channel URL, or UC... channel ID.",
                "请输入你的 YouTube @handle、频道主页链接或 UC... 频道 ID。",
            );
            cx.emit(StoreEvent::Notify {
                kind: NotificationType::Warning,
                message: msg.into(),
            });
            return;
        }

        let parsed = parse_quick_search_target(trimmed);
        let (lookup_ref, normalized_label) = match parsed {
            Some(QuickSearchTarget::ChannelHandle(h)) => (ChannelLookupRef::Handle(h.clone()), h),
            Some(QuickSearchTarget::ChannelId(cid)) => (ChannelLookupRef::Id(cid.clone()), cid),
            _ => {
                if trimmed.contains(char::is_whitespace) {
                    let msg = self.locale.pick(
                        "Invalid YouTube channel handle or URL.",
                        "无效的 YouTube 频道 @handle 或链接格式。",
                    );
                    cx.emit(StoreEvent::Notify {
                        kind: NotificationType::Warning,
                        message: msg.into(),
                    });
                    return;
                }
                let handle = if trimmed.starts_with('@') {
                    trimmed.to_owned()
                } else {
                    format!("@{trimmed}")
                };
                (ChannelLookupRef::Handle(handle.clone()), handle)
            }
        };

        self.settings.my_channel_handle = normalized_label;
        self.persist_preferences_async(cx);
        self.open_creator_lab_by_ref(lookup_ref, true, false, cx);
    }

    /// Marks an already-loaded Creator Lab profile as `My Channel` and persists to SQLite & `settings.json`.
    pub fn set_channel_as_my_channel(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let Some(target) = self.channel_dna_profiles.get(channel_id).cloned() else {
            return;
        };
        let cid = target.channel_id.clone();
        let handle = target.channel_handle.clone();
        for (id, prof) in &mut self.channel_dna_profiles {
            Arc::make_mut(prof).is_self_channel = id == &cid;
        }
        self.self_channel_id = Some(cid.clone());
        self.settings.my_channel_handle.clone_from(&handle);
        self.persist_preferences_async(cx);

        let msg: SharedString = match self.locale {
            Locale::En => {
                format!("Bound {} ({handle}) as My Channel.", target.channel_title).into()
            }
            Locale::ZhCn => format!(
                "已将 {} ({handle}) 绑定为「我的频道」对标基线。",
                target.channel_title
            )
            .into(),
        };
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Success,
            message: msg,
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = set_self_channel_dna_flag(&conn, Some(&cid));
                }
            })
            .detach();
    }

    /// Unbinds `My Channel` while retaining cached Creator Lab profiles for reference.
    pub fn unbind_my_channel(&mut self, cx: &mut Context<Self>) {
        for prof in self.channel_dna_profiles.values_mut() {
            if prof.is_self_channel {
                Arc::make_mut(prof).is_self_channel = false;
            }
        }
        self.self_channel_id = None;
        self.settings.my_channel_handle.clear();
        self.persist_preferences_async(cx);

        if matches!(&self.active_nav, NavTarget::CreatorLab(cid) if cid.is_empty()) {
            self.active_creator_channel_id = None;
        }
        let msg = self.locale.pick(
            "Unbound My Channel benchmark.",
            "已解除「我的频道」个人对标绑定。",
        );
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::SettingsUpdated);
        cx.emit(StoreEvent::Notify {
            kind: NotificationType::Info,
            message: msg.into(),
        });
        cx.notify();

        let db_path = self.paths.sqlite_db_path();
        cx.background_executor()
            .spawn(async move {
                if let Ok(conn) = open_db(&db_path) {
                    let _ = set_self_channel_dna_flag(&conn, None);
                }
            })
            .detach();
    }

    /// Opens Creator Lab for a channel by `channel_id` (or `@handle` stub if imported offline).
    pub fn open_creator_lab_for_channel_id(
        &mut self,
        channel_id: &str,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let is_self = self.self_channel_id.as_deref() == Some(channel_id);
        let lookup = if let Some(handle) = clean_channel_handle(channel_id) {
            ChannelLookupRef::Handle(handle)
        } else {
            ChannelLookupRef::Id(channel_id.to_owned())
        };
        self.open_creator_lab_by_ref(lookup, is_self, force_refresh, cx);
    }

    /// Opens Creator Lab for a channel by `@handle` or `UC...` channel ID:
    /// hits in-memory/SQLite `channel_dna_profiles` at 0 quota unless `force_refresh` is requested,
    /// otherwise fetches up to 50 recent uploads in 3 quota units on `background_executor`.
    pub fn open_creator_lab_by_ref(
        &mut self,
        channel_ref: ChannelLookupRef,
        is_self: bool,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        // Fast path: already hydrated in memory and no forced refresh requested
        if !force_refresh {
            let cached_match = self
                .channel_dna_profiles
                .values()
                .find(|p| match &channel_ref {
                    ChannelLookupRef::Id(cid) => p.channel_id == *cid,
                    ChannelLookupRef::Handle(h) => p.channel_handle.eq_ignore_ascii_case(h),
                })
                .cloned();
            if let Some(prof) = cached_match {
                let cid = prof.channel_id.clone();
                if is_self && !prof.is_self_channel {
                    self.set_channel_as_my_channel(&cid, cx);
                }
                let shared_cid: SharedString = cid.into();
                self.active_creator_channel_id = Some(shared_cid.clone());
                self.active_nav = NavTarget::CreatorLab(shared_cid);
                self.creator_lab_loading = false;
                self.creator_lab_status = SharedString::default();
                let meta = format!(
                    "{} {} · {} {}",
                    format_compact_views(prof.subs),
                    self.locale.strings().metric_subs,
                    prof.sample_count,
                    self.locale.pick("long-form", "期长片")
                );
                self.record_recent_lookup(
                    RecentLookup::for_channel(
                        prof.channel_id.clone(),
                        prof.channel_title.clone(),
                        &prof.channel_handle,
                        meta,
                        Utc::now().timestamp(),
                    ),
                    cx,
                );
                if let Some(first_vid) = prof.recent_uploads.first() {
                    let chosen = self
                        .all_cached_outliers
                        .iter()
                        .find(|v| v.video_id == first_vid.video_id)
                        .cloned()
                        .unwrap_or_else(|| Arc::new(first_vid.clone()));
                    self.apply_selected_video(Some(chosen), cx);
                }
                cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
                cx.emit(StoreEvent::CreatorLabUpdated);
                cx.notify();
                return;
            }
        }

        let target_label = match &channel_ref {
            ChannelLookupRef::Handle(h) | ChannelLookupRef::Id(h) => h.clone(),
        };
        let initial_cid: SharedString = match &channel_ref {
            ChannelLookupRef::Id(cid) => cid.clone().into(),
            ChannelLookupRef::Handle(_) => SharedString::default(),
        };

        self.active_creator_channel_id = if initial_cid.is_empty() {
            None
        } else {
            Some(initial_cid.clone())
        };
        self.active_nav = NavTarget::CreatorLab(initial_cid);
        self.creator_lab_generation = self.creator_lab_generation.wrapping_add(1);
        let generation = self.creator_lab_generation;
        let locale = self.locale;
        let status_label: SharedString = match locale {
            Locale::En => format!("Analyzing {target_label} (50-upload Creator Lab DNA)...").into(),
            Locale::ZhCn => {
                format!("正在深度建档 {target_label}（拉取近 50 期长片清洗对照）...").into()
            }
        };
        self.creator_lab_loading = true;
        self.creator_lab_status = status_label;
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::CreatorLabUpdated);

        if !self.auto_network_fetch {
            self.creator_lab_loading = false;
            self.creator_lab_status = SharedString::default();
            cx.emit(StoreEvent::CreatorLabUpdated);
            cx.notify();
            return;
        }

        let paths = self.paths.clone();
        let proxy_uri = self.proxy_uri.to_string();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    execute_creator_lab_job(&paths, &channel_ref, is_self, &proxy_uri, force_refresh)
                })
                .await;

            let _ = this.update(cx, |store, cx| {
                if store.creator_lab_generation != generation {
                    return;
                }
                store.creator_lab_loading = false;
                store.creator_lab_status = SharedString::default();

                match outcome {
                    Ok(CreatorLabJobOutcome::Loaded {
                        profile,
                        quota,
                        from_cache,
                    }) => {
                        store.has_api_key = true;
                        store.last_source_was_cache = from_cache;
                        store.quota = quota.clone();
                        let ch_title = profile.channel_title.clone();
                        let sample_cnt = profile.sample_count;
                        let total_wall = profile.recent_uploads.len();
                        store.apply_creator_lab_profile(*profile, true, cx);
                        cx.emit(StoreEvent::QuotaUpdated(quota));
                        let msg: SharedString = match store.locale {
                            Locale::En => format!(
                                "Creator Lab ready for {ch_title}: {sample_cnt} matured long-form ({total_wall} on wall)."
                            )
                            .into(),
                            Locale::ZhCn => format!(
                                "已生成 {ch_title} 作者档案：{sample_cnt} 期成熟样本（视觉墙 {total_wall} 期）。"
                            )
                            .into(),
                        };
                        cx.emit(StoreEvent::Notify {
                            kind: NotificationType::Success,
                            message: msg,
                        });
                    }
                    Ok(CreatorLabJobOutcome::MissingApiKey) => {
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
                cx.emit(StoreEvent::CreatorLabUpdated);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_creator_lab_profile(
        &mut self,
        profile: ChannelDnaProfile,
        record_history: bool,
        cx: &mut Context<Self>,
    ) {
        let cid = profile.channel_id.clone();
        if profile.is_self_channel {
            for existing in self.channel_dna_profiles.values_mut() {
                if existing.is_self_channel && existing.channel_id != cid {
                    Arc::make_mut(existing).is_self_channel = false;
                }
            }
            self.self_channel_id = Some(cid.clone());
            self.settings
                .my_channel_handle
                .clone_from(&profile.channel_handle);
            self.persist_preferences_async(cx);
        }

        // Update matching Watchlist stats (and upgrade any pending `@handle` stub to `UC...`)
        let matched_watched = self
            .watched_channels
            .iter()
            .any(|ch| ch.matches_id_or_handle(&cid, &profile.channel_handle));
        if matched_watched {
            let upgraded = WatchedChannel {
                channel_id: cid.clone(),
                channel_title: profile.channel_title.clone(),
                channel_handle: profile.channel_handle.clone(),
                subs: profile.subs,
                median_views: profile.median_views,
                group_name: String::new(),
                added_at_unix: Utc::now().timestamp(),
            };
            let obsolete_stubs = self.merge_updated_watched_channels(vec![upgraded]);
            let synced_row = self
                .watched_channels
                .iter()
                .find(|ch| ch.channel_id == cid)
                .cloned();
            if let Some(row_to_save) = synced_row {
                let db_path = self.paths.sqlite_db_path();
                cx.background_executor()
                    .spawn(async move {
                        if let Ok(conn) = open_db(&db_path) {
                            let _ = apply_watchlist_batch_with_stub_cleanup(
                                &conn,
                                &obsolete_stubs,
                                &[row_to_save],
                                false,
                            );
                        }
                    })
                    .detach();
            }
        }

        let upload_arcs: Vec<Arc<VideoOutlier>> = profile
            .recent_uploads
            .iter()
            .cloned()
            .map(Arc::new)
            .collect();
        self.merge_scanned_outliers(&upload_arcs);
        self.recompute_pack_counts();

        let shared_cid: SharedString = cid.clone().into();
        let meta = format!(
            "{} {} · {} {}",
            format_compact_views(profile.subs),
            self.locale.strings().metric_subs,
            profile.sample_count,
            self.locale.pick("long-form", "期长片")
        );
        let history_entry = RecentLookup::for_channel(
            cid.clone(),
            profile.channel_title.clone(),
            &profile.channel_handle,
            meta,
            Utc::now().timestamp(),
        );
        let first_upload = upload_arcs.first().cloned();

        self.channel_dna_profiles.insert(cid, Arc::new(profile));
        self.active_creator_channel_id = Some(shared_cid.clone());
        self.active_nav = NavTarget::CreatorLab(shared_cid);

        if record_history {
            self.record_recent_lookup(history_entry, cx);
        }
        if let Some(first) = first_upload {
            self.apply_selected_video(Some(first), cx);
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Applies an already-fetched direct video inspection result into store state, bypassing
    /// strict discovery filters so any pasted reference video opens immediately in the Inspector.
    pub fn apply_direct_video_result(
        &mut self,
        outlier: Arc<VideoOutlier>,
        cx: &mut Context<Self>,
    ) {
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        self.active_direct_banner = Some(DirectInspectBanner::Video {
            video_id: outlier.video_id.clone().into(),
            title: outlier.title.clone().into(),
        });
        let history_entry = RecentLookup::for_video(
            outlier.video_id.clone(),
            outlier.title.clone(),
            format!(
                "{:.1}x · {}",
                outlier.outlier_multiplier, outlier.channel_handle
            ),
            Utc::now().timestamp(),
        );
        self.merge_scanned_outliers(std::slice::from_ref(&outlier));
        self.current_pack_outliers = vec![Arc::clone(&outlier)];
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        self.apply_selected_video(Some(outlier), cx);
        self.record_recent_lookup(history_entry, cx);
        if !self.settings.window.right_inspector_open {
            self.settings.window.right_inspector_open = true;
            self.persist_preferences_async(cx);
        }
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.emit(StoreEvent::OpenInspectorRequested);
        cx.notify();
    }

    /// Applies an already-fetched direct channel scout result into store state, showing all
    /// scored long-form uploads of that creator without discovery max-subs filtering.
    pub fn apply_direct_channel_result(
        &mut self,
        result: ChannelScoutResult,
        cx: &mut Context<Self>,
    ) {
        self.filters.keyword.clear();
        self.active_custom_query = None;
        self.active_nav = NavTarget::AllOutliers;
        let history_entry = RecentLookup::for_channel(
            result.channel_id.clone(),
            result.channel_title.clone(),
            &result.channel_handle,
            format!(
                "{} {} · {} {}",
                format_compact_views(result.subs),
                self.locale.strings().metric_subs,
                result.outliers.len(),
                self.locale.pick("uploads", "期长片")
            ),
            Utc::now().timestamp(),
        );
        self.active_direct_banner = Some(DirectInspectBanner::Channel {
            channel_id: result.channel_id.into(),
            channel_title: result.channel_title.into(),
            channel_handle: result.channel_handle.into(),
            channel_url: result.channel_url.into(),
            subs: result.subs,
            median_views: result.median_views,
            upload_count: result.outliers.len(),
        });
        self.merge_scanned_outliers(&result.outliers);
        self.current_pack_outliers = result.outliers;
        self.recompute_pack_counts();
        self.recompute_visible_snapshot();
        let first = self.visible_outliers.front().cloned();
        self.apply_selected_video(first, cx);
        self.record_recent_lookup(history_entry, cx);
        cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }
}

fn execute_creator_lab_job(
    paths: &AppPaths,
    channel_ref: &ChannelLookupRef,
    is_self: bool,
    proxy_uri: &str,
    force_refresh: bool,
) -> anyhow::Result<CreatorLabJobOutcome> {
    paths.ensure_dirs()?;
    let db_path = paths.sqlite_db_path();
    let thumb_dir = paths.thumb_cache_dir();
    let conn = open_db(&db_path)?;

    // Check SQLite `channel_dna_profiles` first on non-forced ID lookup (0 API quota!)
    if !force_refresh
        && let ChannelLookupRef::Id(cid) = channel_ref
        && let Some(mut cached_prof) = get_channel_dna_profile(&conn, cid)?
        && Utc::now()
            .timestamp()
            .saturating_sub(cached_prof.last_synced_unix)
            <= DEFAULT_CACHE_TTL_SECS
    {
        if is_self && !cached_prof.is_self_channel {
            cached_prof.is_self_channel = true;
            set_self_channel_dna_flag(&conn, Some(cid))?;
        }
        let mut arcs: Vec<Arc<VideoOutlier>> =
            cached_prof.recent_uploads.drain(..).map(Arc::new).collect();
        hydrate_existing_local_thumbnails(&thumb_dir, &mut arcs);
        let missing_top = arcs.iter().take(20).any(|v| v.local_thumb_path.is_none());
        if missing_top && let Ok(agent) = build_proxied_agent(proxy_uri) {
            let mut top_slice: Vec<Arc<VideoOutlier>> = arcs.iter().take(20).cloned().collect();
            let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut top_slice);
            for (slot, updated) in arcs.iter_mut().take(20).zip(top_slice) {
                *slot = updated;
            }
        }
        cached_prof.recent_uploads = arcs.into_iter().map(|a| (*a).clone()).collect();
        let quota = read_today_pt_quota(&conn)?;
        return Ok(CreatorLabJobOutcome::Loaded {
            profile: Box::new(cached_prof),
            quota,
            from_cache: true,
        });
    }

    let api_key = match read_youtube_api_key_with_paths(paths) {
        Ok(key) => key,
        Err(StorageError::SecretNotFound) => return Ok(CreatorLabJobOutcome::MissingApiKey),
        Err(err) => return Err(err.into()),
    };

    let agent = build_proxied_agent(proxy_uri)?;
    let ttl = if force_refresh {
        0
    } else {
        DEFAULT_CACHE_TTL_SECS
    };
    let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);

    let (mut profile, spends) =
        fetch_channel_dna_profile(&agent, &api_key, channel_ref, is_self, &mut sqlite_cache)?;
    let from_cache = spends.is_empty();

    // Preserve existing `is_self_channel` flag if user refreshes their own channel without passing `is_self = true`
    if !is_self
        && let Ok(Some(prev)) = get_channel_dna_profile(&conn, &profile.channel_id)
        && prev.is_self_channel
    {
        profile.is_self_channel = true;
    }

    let mut upload_arcs: Vec<Arc<VideoOutlier>> = profile
        .recent_uploads
        .iter()
        .cloned()
        .map(Arc::new)
        .collect();
    let cache_key = format!("creator_lab:{}", profile.channel_id);
    commit_scan_results(&conn, &cache_key, &upload_arcs, &spends)?;

    // Cache thumbnails for the 20 Packaging Wall covers concurrently over proxy
    if !upload_arcs.is_empty() {
        let mut wall_batch: Vec<Arc<VideoOutlier>> = upload_arcs.iter().take(20).cloned().collect();
        let _ = populate_outlier_thumbnails(&agent, &thumb_dir, &mut wall_batch);
        for (slot, updated) in upload_arcs.iter_mut().take(20).zip(wall_batch) {
            *slot = updated;
        }
        hydrate_existing_local_thumbnails(&thumb_dir, &mut upload_arcs);
    }

    profile.recent_uploads = upload_arcs.into_iter().map(|a| (*a).clone()).collect();
    upsert_channel_dna_profile(&conn, &profile)?;

    // Re-sync bookmark flags from SQLite
    if let Ok(Some(mut persisted)) = get_channel_dna_profile(&conn, &profile.channel_id) {
        let mut synced_arcs: Vec<Arc<VideoOutlier>> =
            persisted.recent_uploads.drain(..).map(Arc::new).collect();
        hydrate_existing_local_thumbnails(&thumb_dir, &mut synced_arcs);
        persisted.recent_uploads = synced_arcs.into_iter().map(|a| (*a).clone()).collect();
        profile = persisted;
    }

    let quota = read_today_pt_quota(&conn)?;
    Ok(CreatorLabJobOutcome::Loaded {
        profile: Box::new(profile),
        quota,
        from_cache,
    })
}
