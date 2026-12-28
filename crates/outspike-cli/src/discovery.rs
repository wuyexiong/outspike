//! Discovery & local knowledge-base command executors (`watchlist hot`, `scan`, `atoms search`).

use super::{
    CliError, GlobalOptions, RuntimeEnv,
    output::{write_atom_search, write_scan_discovery, write_watchlist_hot},
};
use chrono::Utc;
use outspike_core::{
    briefing::{
        AtomSearchFilters, AtomSearchReport, AtomSearchScope, ScanDiscoveryReport,
        WatchlistHotReport,
    },
    models::{
        NichePack, PLATFORM_YOUTUBE, RadarMode, ScanParams, SortBy, StudyWorkflowStatus,
        UNLIMITED_MAX_SUBS, VideoOutlier, WatchlistDurationMode,
    },
    niche_presets::effective_pack_for_mode,
    scoring::{apply_local_filters, contains_case_insensitive_fast, sort_outliers},
    youtube_api::{
        build_proxied_agent, fast_scan_watchlist_rss, refresh_watchlist_channels,
        run_four_stage_funnel_with_params,
    },
};
use outspike_storage::{
    db::{
        SqliteApiCache, commit_non_discovery_results, commit_scan_results_for_mode,
        list_all_cached_outliers, list_cached_outliers_for_channels, list_cached_outliers_for_mode,
        list_channel_dna_uploads_for_channels, list_hidden_video_ids, list_niche_packs,
        list_watched_channels, load_cached_pack_outliers_at, open_db, search_swipe_atoms,
        search_video_study_notes, sync_watched_channels_resolving_stubs,
    },
    secrets::read_youtube_api_key_with_paths,
};
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    sync::Arc,
};

pub(super) struct WatchlistHotParams<'a> {
    pub(super) days: u32,
    pub(super) group: Option<&'a str>,
    pub(super) duration: WatchlistDurationMode,
    pub(super) sort: SortBy,
    pub(super) rss_fast: bool,
    pub(super) limit: usize,
}

pub(super) struct ScanCommandParams<'a> {
    pub(super) target: &'a str,
    pub(super) days: u32,
    pub(super) mode: RadarMode,
    pub(super) search_lang: Option<&'a str>,
    pub(super) include_long: bool,
    pub(super) limit: usize,
}

pub(super) struct AtomsSearchParams<'a> {
    pub(super) kind: Option<&'a str>,
    pub(super) tag: Option<&'a str>,
    pub(super) status: Option<StudyWorkflowStatus>,
    pub(super) query: Option<&'a str>,
    pub(super) limit: usize,
}

pub(super) fn run_watchlist_hot<WOut: Write, WErr: Write>(
    global: &GlobalOptions,
    params: &WatchlistHotParams<'_>,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global);
    let conn = open_db(&env.paths.sqlite_db_path())
        .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

    let all_watched = list_watched_channels(&conn)
        .map_err(|e| CliError::Runtime(format!("failed to load Watchlist channels: {e}")))?;
    if all_watched.is_empty() {
        return Err(CliError::Runtime(
            "no tracked Watchlist channels found in local SQLite. Add channels in Outspike first."
                .to_owned(),
        ));
    }

    let targets: Vec<_> = match params.group {
        None => all_watched,
        Some(raw_group) => {
            let g = raw_group.trim();
            all_watched
                .into_iter()
                .filter(|ch| {
                    ch.normalized_group().eq_ignore_ascii_case(g)
                        || (g.eq_ignore_ascii_case("ungrouped") && ch.normalized_group().is_empty())
                })
                .collect()
        }
    };
    if targets.is_empty() {
        return Err(CliError::Runtime(format!(
            "no tracked Watchlist channels matched group '{}'",
            params.group.unwrap_or("")
        )));
    }

    let target_id_vec: Vec<String> = targets.iter().map(|c| c.channel_id.clone()).collect();

    // Gather locally cached videos strictly for these tracked channels via `idx_saved_outliers_channel`
    // and primary-key `channel_dna_profiles(channel_id)`, skipping stale preloads on `--refresh`.
    let mut by_video_id: HashMap<String, Arc<VideoOutlier>> = HashMap::new();
    if !global.refresh {
        for item in list_cached_outliers_for_channels(&conn, &target_id_vec)
            .map_err(|e| CliError::Runtime(format!("failed to read cached outliers: {e}")))?
        {
            by_video_id.entry(item.video_id.clone()).or_insert(item);
        }
        if let Ok(uploads) = list_channel_dna_uploads_for_channels(&conn, &target_id_vec) {
            for upload in uploads {
                by_video_id
                    .entry(upload.video_id.clone())
                    .or_insert_with(|| Arc::new(upload));
            }
        }
    }

    let mut quota_units_spent = 0_u32;
    let mut rss_probed_channels = 0_usize;
    let mut rss_failed_channels: Vec<String> = Vec::new();

    let use_rss_live =
        params.rss_fast || (!global.offline && !global.refresh && by_video_id.is_empty());

    let data_source: String = if use_rss_live {
        let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
            CliError::Runtime(format!(
                "YouTube API Key required for live Watchlist RSS scan: {e} (configure in Outspike Settings or set OUTSPIKE_YOUTUBE_API_KEY)"
            ))
        })?;
        let agent = build_proxied_agent(&env.proxy_setting)
            .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
        let mut live_cache = SqliteApiCache::new(&conn).with_ttl_secs(0);
        let (result, spends) = fast_scan_watchlist_rss(
            &agent,
            &api_key,
            &targets,
            params.duration,
            Some(params.days),
            &mut live_cache,
        )
        .map_err(|e| CliError::Runtime(format!("Watchlist RSS fast scan failed: {e}")))?;

        if let Err(err) =
            sync_watched_channels_resolving_stubs(&conn, &targets, &result.updated_channels)
        {
            let _ = writeln!(stderr, "note: watchlist stub sync warning: {err}");
        }
        commit_non_discovery_results(
            &conn,
            "watchlist_rss_fast_radar",
            &result.recent_outliers,
            &spends,
        )
        .map_err(|e| CliError::Runtime(format!("failed to persist RSS results: {e}")))?;

        quota_units_spent = spends.iter().map(|s| s.units).sum();
        rss_probed_channels = result.rss_probed_channels;
        rss_failed_channels = result
            .rss_failed_channels
            .into_iter()
            .map(|f| format!("{} ({}): {}", f.channel_title, f.channel_id, f.error))
            .collect();
        if !rss_failed_channels.is_empty() {
            let _ = writeln!(
                stderr,
                "note: skipped {} RSS channel(s) due to 429/timeout: {}",
                rss_failed_channels.len(),
                rss_failed_channels.join(", ")
            );
        }
        for item in result.recent_outliers {
            by_video_id.insert(item.video_id.clone(), item);
        }
        "rss_fast".to_owned()
    } else if global.refresh {
        let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
            CliError::Runtime(format!(
                "YouTube API Key required for Watchlist --refresh: {e} (configure in Outspike Settings or set OUTSPIKE_YOUTUBE_API_KEY)"
            ))
        })?;
        let agent = build_proxied_agent(&env.proxy_setting)
            .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
        let mut live_cache = SqliteApiCache::new(&conn).with_ttl_secs(0);
        let (result, spends) = refresh_watchlist_channels(
            &agent,
            &api_key,
            &targets,
            50,
            params.duration,
            &mut live_cache,
        )
        .map_err(|e| CliError::Runtime(format!("Watchlist deep refresh failed: {e}")))?;

        if let Err(err) =
            sync_watched_channels_resolving_stubs(&conn, &targets, &result.updated_channels)
        {
            let _ = writeln!(stderr, "note: watchlist stub sync warning: {err}");
        }
        commit_non_discovery_results(
            &conn,
            "watchlist_weekly_radar",
            &result.recent_outliers,
            &spends,
        )
        .map_err(|e| CliError::Runtime(format!("failed to persist Watchlist refresh: {e}")))?;

        quota_units_spent = spends.iter().map(|s| s.units).sum();
        for item in result.recent_outliers {
            by_video_id.insert(item.video_id.clone(), item);
        }
        "deep_refresh".to_owned()
    } else if global.offline {
        "cache_offline".to_owned()
    } else {
        "cache".to_owned()
    };

    let hidden_ids: HashSet<String> = list_hidden_video_ids(&conn)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let max_hours = f64::from(params.days) * 24.0;
    let mut filtered: Vec<Arc<VideoOutlier>> = by_video_id
        .into_values()
        .filter(|v| !hidden_ids.contains(&v.video_id))
        .filter(|v| params.duration.matches_video(v.duration_sec, &v.title))
        .filter(|v| v.effective_age_hours() <= max_hours)
        .collect();
    sort_outliers(&mut filtered, params.sort);
    filtered.truncate(params.limit);

    let videos: Vec<VideoOutlier> = filtered.into_iter().map(Arc::unwrap_or_clone).collect();
    let report = WatchlistHotReport {
        platform: PLATFORM_YOUTUBE.to_owned(),
        data_source,
        days: params.days,
        group: params.group.map(str::to_owned),
        duration_mode: params.duration,
        sort_by: params.sort,
        tracked_channel_count: targets.len(),
        video_count: videos.len(),
        quota_units_spent,
        rss_probed_channels,
        rss_failed_channels,
        videos,
        generated_at_unix: Utc::now().timestamp(),
    };
    write_watchlist_hot(&report, global.format, env.locale, stdout)
}

pub(super) fn run_scan<WOut: Write>(
    global: &GlobalOptions,
    cmd: &ScanCommandParams<'_>,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global);
    let conn = open_db(&env.paths.sqlite_db_path())
        .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

    let packs = list_niche_packs(&conn)
        .map_err(|e| CliError::Runtime(format!("failed to load Niche Packs: {e}")))?;
    let matched_pack = packs.into_iter().find(|p| {
        p.id.eq_ignore_ascii_case(cmd.target)
            || p.name_en.eq_ignore_ascii_case(cmd.target)
            || p.name_zh.eq_ignore_ascii_case(cmd.target)
            || outspike_core::i18n::Locale::ALL
                .into_iter()
                .any(|loc| p.display_name(loc).eq_ignore_ascii_case(cmd.target))
    });

    let (pack, target_kind) = if let Some(found) = matched_pack {
        (found, "pack".to_owned())
    } else {
        let norm_lang = cmd.search_lang.unwrap_or("en").to_ascii_lowercase();
        let adhoc = NichePack {
            id: format!("custom:{}", cmd.target.to_ascii_lowercase()),
            name_en: cmd.target.to_owned(),
            name_zh: cmd.target.to_owned(),
            icon: "Search".to_owned(),
            queries: vec![cmd.target.to_owned()],
            disabled_queries: Vec::new(),
            fresh_queries: Vec::new(),
            disabled_fresh_queries: Vec::new(),
            default_lang: norm_lang,
            default_max_subs: if cmd.mode == RadarMode::FreshBreakout {
                UNLIMITED_MAX_SUBS
            } else {
                50_000
            },
            is_builtin: false,
            is_pinned: false,
            sort_order: 999,
        };
        (adhoc, "query".to_owned())
    };

    let mut filters = cmd.mode.default_filter_spec();
    filters.max_age_days = cmd.days;
    filters.include_long = cmd.include_long;
    let effective_lang = cmd
        .search_lang
        .map_or_else(|| pack.default_lang.to_ascii_lowercase(), str::to_owned);
    let params = ScanParams::for_pack_with_mode(&pack, cmd.mode, &filters, &effective_lang);
    let cache_pack_key = params.pack_scan_cache_key(&pack, cmd.mode, &effective_lang);
    let base_cache_key = if effective_lang.eq_ignore_ascii_case("en") {
        pack.id.clone()
    } else {
        format!("{}:{effective_lang}", pack.id)
    };
    let cache_ttl_secs = params.pack_scan_cache_ttl_secs();
    let now_unix = Utc::now().timestamp();

    let exact_cached = if global.refresh {
        None
    } else {
        let ttl = if global.offline {
            i64::MAX
        } else {
            cache_ttl_secs
        };
        let direct = load_cached_pack_outliers_at(&conn, &cache_pack_key, now_unix, ttl)
            .map_err(|e| CliError::Runtime(format!("SQLite pack cache lookup failed: {e}")))?;
        if direct.is_some()
            || cmd.mode != RadarMode::Outlier
            || cmd.days > 90
            || cmd.include_long
            || target_kind != "pack"
        {
            direct
        } else {
            // Reuse warm 24h Desktop UI canonical `pack_outliers:<pack_id>` (`90d/180d`) superset snapshot
            // without burning ~660 duplicate quota units, then filter locally to `cmd.days`.
            load_cached_pack_outliers_at(&conn, &base_cache_key, now_unix, ttl)
                .map_err(|e| CliError::Runtime(format!("SQLite base cache lookup failed: {e}")))?
        }
    };

    let (mut result_arcs, from_cache, data_source, quota_units_spent) = if let Some(cached) =
        exact_cached
    {
        let filtered = apply_local_filters(&cached, &filters);
        let src = if global.offline {
            "cache_offline"
        } else {
            "cache"
        };
        (filtered, true, src.to_owned(), 0_u32)
    } else if global.offline {
        // Offline fallback: inspect base pack snapshot (Outlier mode only) or mode-isolated saved_outliers.
        let mut fallback_pool: Vec<Arc<VideoOutlier>> = if cmd.mode == RadarMode::Outlier {
            load_cached_pack_outliers_at(&conn, &base_cache_key, now_unix, i64::MAX)
                .map_err(|e| CliError::Runtime(format!("SQLite base cache lookup failed: {e}")))?
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        if fallback_pool.is_empty() {
            let needle = if cmd.target.is_ascii() {
                cmd.target.to_ascii_lowercase()
            } else {
                cmd.target.to_lowercase()
            };
            let candidates = if target_kind == "pack" {
                list_cached_outliers_for_mode(&conn, cmd.mode)
            } else {
                list_all_cached_outliers(&conn)
            }
            .map_err(|e| CliError::Runtime(format!("SQLite cached outliers lookup failed: {e}")))?;
            fallback_pool = candidates
                .into_iter()
                .filter(|v| {
                    if target_kind == "pack" {
                        v.pack_id.eq_ignore_ascii_case(&pack.id)
                    } else {
                        v.pack_id.eq_ignore_ascii_case(&pack.id)
                            || contains_case_insensitive_fast(&v.matched_query, &needle)
                            || contains_case_insensitive_fast(&v.title, &needle)
                            || contains_case_insensitive_fast(&v.channel_title, &needle)
                    }
                })
                .collect();
        }

        if fallback_pool.is_empty() {
            return Err(CliError::Runtime(format!(
                "no cached scan results found for '{}' in local SQLite (running in --offline mode). Re-run without --offline to fetch.",
                cmd.target
            )));
        }

        let filtered = apply_local_filters(&fallback_pool, &filters);
        (filtered, true, "cache_offline".to_owned(), 0_u32)
    } else {
        let api_key = read_youtube_api_key_with_paths(&env.paths).map_err(|e| {
            CliError::Runtime(format!(
                "YouTube API Key required to scan '{}': {e} (configure in Outspike Settings or set OUTSPIKE_YOUTUBE_API_KEY)",
                cmd.target
            ))
        })?;
        let agent = build_proxied_agent(&env.proxy_setting)
            .map_err(|e| CliError::Runtime(format!("proxy configuration failed: {e}")))?;
        let effective_pack = effective_pack_for_mode(&pack, cmd.mode);
        let ttl = if global.refresh { 0 } else { cache_ttl_secs };
        let mut sqlite_cache = SqliteApiCache::new(&conn).with_ttl_secs(ttl);
        let (scanned, spends) = run_four_stage_funnel_with_params(
            &agent,
            &api_key,
            &effective_pack,
            &params,
            &mut sqlite_cache,
        )
        .map_err(|e| CliError::Runtime(format!("scan failed for '{}': {e}", cmd.target)))?;

        commit_scan_results_for_mode(&conn, &cache_pack_key, cmd.mode, &scanned, &spends)
            .map_err(|e| CliError::Runtime(format!("failed to persist scan results: {e}")))?;
        let spent_units: u32 = spends.iter().map(|s| s.units).sum();
        let filtered = apply_local_filters(&scanned, &filters);
        drop(scanned);
        let src = if global.refresh {
            "live_refresh"
        } else {
            "live_api"
        };
        (filtered, false, src.to_owned(), spent_units)
    };

    let hidden_ids: HashSet<String> = list_hidden_video_ids(&conn)
        .unwrap_or_default()
        .into_iter()
        .collect();
    if !hidden_ids.is_empty() {
        result_arcs.retain(|v| !hidden_ids.contains(&v.video_id));
    }
    result_arcs.truncate(cmd.limit);
    let videos: Vec<VideoOutlier> = result_arcs.into_iter().map(Arc::unwrap_or_clone).collect();
    let report = ScanDiscoveryReport {
        platform: PLATFORM_YOUTUBE.to_owned(),
        target_input: cmd.target.to_owned(),
        target_kind,
        pack_id: pack.id.clone(),
        pack_name: pack.display_name(env.locale).to_owned(),
        mode: cmd.mode,
        days: cmd.days,
        search_order: params.search_order,
        include_long: params.include_long,
        sort_by: filters.sort_by,
        from_cache,
        data_source,
        quota_units_spent,
        video_count: videos.len(),
        videos,
        generated_at_unix: now_unix,
    };
    write_scan_discovery(&report, global.format, env.locale, stdout)
}

pub(super) fn run_atoms_search<WOut: Write>(
    global: &GlobalOptions,
    params: &AtomsSearchParams<'_>,
    stdout: &mut WOut,
) -> Result<(), CliError> {
    let env = RuntimeEnv::resolve(global);
    let conn = open_db(&env.paths.sqlite_db_path())
        .map_err(|e| CliError::Runtime(format!("failed to open SQLite database: {e}")))?;

    let scope = match params.kind {
        Some(raw) => AtomSearchScope::parse(raw).map_err(|e| CliError::Usage(e.to_string()))?,
        None => AtomSearchScope::All,
    };

    let hidden_ids: HashSet<String> = list_hidden_video_ids(&conn)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let fetch_limit = params.limit.saturating_add(hidden_ids.len());

    let (mut atoms, mut study_notes) = match scope {
        AtomSearchScope::All => {
            let notes = search_video_study_notes(
                &conn,
                params.status,
                params.tag,
                params.query,
                fetch_limit,
            )
            .map_err(|e| CliError::Runtime(format!("study note search failed: {e}")))?;
            // If user filtered explicitly by workflow --status without --kind, focus on study notes.
            let atoms = if params.status.is_some() {
                Vec::new()
            } else {
                search_swipe_atoms(&conn, None, params.tag, params.query, fetch_limit)
                    .map_err(|e| CliError::Runtime(format!("swipe_atoms search failed: {e}")))?
            };
            (atoms, notes)
        }
        AtomSearchScope::NotesOnly => {
            let notes = search_video_study_notes(
                &conn,
                params.status,
                params.tag,
                params.query,
                fetch_limit,
            )
            .map_err(|e| CliError::Runtime(format!("study note search failed: {e}")))?;
            (Vec::new(), notes)
        }
        AtomSearchScope::AtomKind(atom_kind) => {
            let atoms = search_swipe_atoms(
                &conn,
                Some(atom_kind),
                params.tag,
                params.query,
                fetch_limit,
            )
            .map_err(|e| CliError::Runtime(format!("swipe_atoms search failed: {e}")))?;
            (atoms, Vec::new())
        }
    };

    if !hidden_ids.is_empty() {
        study_notes.retain(|n| !hidden_ids.contains(&n.video_id));
        atoms.retain(|a| {
            a.source_video_id
                .as_deref()
                .is_none_or(|vid| !hidden_ids.contains(vid))
        });
    }
    study_notes.truncate(params.limit);
    atoms.truncate(params.limit);

    let report = AtomSearchReport {
        platform: PLATFORM_YOUTUBE.to_owned(),
        filters: AtomSearchFilters {
            kind: params.kind.map(str::to_owned),
            tag: params.tag.map(str::to_owned),
            status: params.status,
            query: params.query.map(str::to_owned),
            limit: params.limit,
        },
        total_matches: atoms.len() + study_notes.len(),
        atoms,
        study_notes,
        generated_at_unix: Utc::now().timestamp(),
    };

    write_atom_search(&report, global.format, env.locale, stdout)
}
