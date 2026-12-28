use crate::sample_outlier;
use outspike_core::{
    i18n::Locale,
    models::{ContentStyle, FilterSpec, RadarMode, SortBy, UNLIMITED_MAX_SUBS},
    niche_presets::{
        CURATED_PACK_ICONS, DEFAULT_PINNED_BUILTIN_PACKS, builtin_niche_packs,
        contains_forbidden_emoji, fresh_breakout_queries_for_pack, is_default_pinned_builtin_pack,
        starter_niche_templates,
    },
    scoring::apply_local_filters,
};
use std::sync::Arc;

#[test]
fn dual_mode_filters_vph_sorting_and_curated_ai_cs_app_startup_presets() {
    assert!(SortBy::ALL.contains(&SortBy::ViewsPerHour));
    assert!(SortBy::ALL.contains(&SortBy::TotalViews));
    for sort in SortBy::ALL {
        let en = sort.label(Locale::En);
        let zh = sort.label(Locale::ZhCn);
        assert!(!en.is_empty() && !zh.is_empty() && en != zh);
        assert!(!contains_forbidden_emoji(en));
        assert!(!contains_forbidden_emoji(zh));
    }

    let mut v_fresh_big = (*sample_outlier(
        "v_fresh_big",
        "ch_big",
        60_000,
        240_000,
        2.2,
        0.25,
        ContentStyle::Teardown,
    ))
    .clone();
    v_fresh_big.age_hours = 4.0;
    v_fresh_big.age_days = 0.17;
    v_fresh_big.views_per_hour = 15_000;
    v_fresh_big.views_per_day = 360_000;

    let mut v_fresh_mid = (*sample_outlier(
        "v_fresh_mid",
        "ch_mid",
        40_000,
        85_000,
        1.2,
        0.47,
        ContentStyle::Teardown,
    ))
    .clone();
    v_fresh_mid.age_hours = 10.0;
    v_fresh_mid.age_days = 0.42;
    v_fresh_mid.views_per_hour = 4_000;
    v_fresh_mid.views_per_day = 96_000;

    let mut v_outlier_small = (*sample_outlier(
        "v_outlier_small",
        "ch_small",
        420_000,
        9_000,
        55.0,
        46.6,
        ContentStyle::Teardown,
    ))
    .clone();
    v_outlier_small.age_hours = 600.0;
    v_outlier_small.age_days = 25.0;
    v_outlier_small.views_per_hour = 700;
    v_outlier_small.views_per_day = 16_800;

    let pool = vec![
        Arc::new(v_fresh_big),
        Arc::new(v_fresh_mid),
        Arc::new(v_outlier_small),
    ];

    let outlier_hits = apply_local_filters(&pool, &RadarMode::Outlier.default_filter_spec());
    assert_eq!(outlier_hits.len(), 1);
    assert_eq!(outlier_hits[0].video_id, "v_outlier_small");

    let fresh_hits = apply_local_filters(&pool, &RadarMode::FreshBreakout.default_filter_spec());
    assert_eq!(fresh_hits.len(), 2);
    assert_eq!(fresh_hits[0].video_id, "v_fresh_big");
    assert_eq!(fresh_hits[1].video_id, "v_fresh_mid");

    let open_24h = FilterSpec {
        max_subs: UNLIMITED_MAX_SUBS,
        min_views: 5_000,
        min_multiplier: 0.0,
        min_views_to_subs: 0.0,
        max_age_days: 1,
        sort_by: SortBy::ViewsPerHour,
        ..FilterSpec::default()
    };
    let vph_sorted = apply_local_filters(&pool, &open_24h);
    assert_eq!(vph_sorted.len(), 2);
    assert_eq!(vph_sorted[0].video_id, "v_fresh_big");
    assert_eq!(vph_sorted[1].video_id, "v_fresh_mid");

    let cap_100k = FilterSpec {
        max_subs: 100_000,
        min_views: 5_000,
        min_multiplier: 0.0,
        min_views_to_subs: 0.0,
        max_age_days: 30,
        sort_by: SortBy::TotalViews,
        ..FilterSpec::default()
    };
    let total_sorted = apply_local_filters(&pool, &cap_100k);
    assert_eq!(total_sorted.len(), 2);
    assert_eq!(total_sorted[0].video_id, "v_outlier_small");
    assert_eq!(total_sorted[1].video_id, "v_fresh_mid");

    let builtins = builtin_niche_packs();
    let pinned_builtin_ids: Vec<&str> = builtins
        .iter()
        .filter(|p| p.is_pinned)
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(pinned_builtin_ids.as_slice(), DEFAULT_PINNED_BUILTIN_PACKS);
    for pack in &builtins {
        assert_eq!(pack.is_pinned, is_default_pinned_builtin_pack(&pack.id));
        let fresh_qs = fresh_breakout_queries_for_pack(&pack.id);
        assert!(
            fresh_qs.is_some_and(|qs| !qs.is_empty()),
            "missing Fresh Breakout queries for built-in pack {}",
            pack.id
        );
        if let Some(qs) = fresh_qs {
            for q in qs {
                assert_ne!(q.trim(), "");
                assert!(!contains_forbidden_emoji(q));
            }
        }
    }

    let templates = starter_niche_templates();
    assert_eq!(templates.len(), 8);
    for tpl in &templates {
        assert!(
            CURATED_PACK_ICONS.contains(&tpl.icon.as_str()),
            "starter template {} icon `{}` must be registered in CURATED_PACK_ICONS",
            tpl.id,
            tpl.icon
        );
        for loc in Locale::ALL {
            let localized = tpl.display_name(loc);
            assert_ne!(localized, "");
            assert!(!contains_forbidden_emoji(localized));
        }
        assert!(!contains_forbidden_emoji(&tpl.name_en));
        assert!(!contains_forbidden_emoji(&tpl.name_zh));
        assert_eq!(tpl.queries.len(), 5);
        assert_eq!(tpl.fresh_queries.len(), 5);
        for q in tpl.queries.iter().chain(tpl.fresh_queries.iter()) {
            assert!(!contains_forbidden_emoji(q));
        }
    }
}

#[test]
fn chrono_overflow_bounds_case_sensitive_url_dedup_and_handle_quota_errors_are_safe() {
    use chrono::Utc;
    use outspike_core::{
        CoreError,
        dossier::extract_description_references,
        models::{VideoOutlier, WatchedChannel, WatchlistDurationMode},
        scoring::derive_snapshot_reference_utc,
        youtube_api::{
            MemoryApiCache, YouTubeApiClient, build_proxied_agent, build_published_after_rfc3339,
            refresh_watchlist_channels_with_client,
        },
    };
    use std::{
        io::{Read as _, Write as _},
        net::TcpListener,
    };

    // 1. Extreme finite `age_hours` in JSON wire payload or `u32::MAX` days must never panic
    assert!(derive_snapshot_reference_utc("2026-12-01T00:00:00Z", 1.0e15).is_some());
    let far_cutoff = build_published_after_rfc3339(Utc::now(), u32::MAX);
    assert_ne!(far_cutoff, "");

    let sample = crate::sample_outlier(
        "vid_huge_age",
        "UC1234567890123456789012",
        50_000,
        5_000,
        5.0,
        10.0,
        outspike_core::models::ContentStyle::Teardown,
    );
    let mut extreme_val =
        serde_json::to_value(sample.as_ref()).unwrap_or_else(|e| panic!("to_value: {e}"));
    extreme_val["age_days"] = serde_json::json!(1.0e12);
    extreme_val["age_hours"] = serde_json::json!(2.4e13);
    let parsed: VideoOutlier = serde_json::from_value(extreme_val)
        .unwrap_or_else(|e| panic!("deserialize extreme age VideoOutlier: {e}"));
    assert_eq!(parsed.video_id, "vid_huge_age");

    // 2. Case-sensitive Base62 short links must NOT collide in `extract_description_references`
    let refs = extract_description_references(
        "Download A: https://bit.ly/3AbCdEf\nDownload B: https://bit.ly/3abcdef",
    );
    assert_eq!(
        refs.len(),
        2,
        "distinct Base62 short links differing by path case must both be retained"
    );

    // 3. Global 403 `quotaExceeded` on `@handle`-only Watchlist must propagate `Err` instead of silent empty `Ok`
    let listener =
        TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("bind mock server: {e}"));
    let addr = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("local_addr: {e}"));
    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0_u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r#"{"error":{"code":403,"message":"Quota exceeded","errors":[{"reason":"quotaExceeded"}]}}"#;
            let resp = format!(
                "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });

    let agent = build_proxied_agent("none").unwrap_or_else(|e| panic!("agent: {e}"));
    let api_base = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")
        .unwrap_or_else(|e| panic!("client: {e}"))
        .with_base_url(&api_base);
    let stubs = vec![WatchedChannel {
        channel_id: "@stub_only_creator".to_owned(),
        channel_title: "@stub_only_creator".to_owned(),
        channel_handle: "@stub_only_creator".to_owned(),
        subs: 0,
        median_views: 0,
        group_name: "AI".to_owned(),
        added_at_unix: 1_766_000_000,
    }];
    let mut mem_cache = MemoryApiCache::default();
    let refresh_outcome = refresh_watchlist_channels_with_client(
        &client,
        &stubs,
        15,
        WatchlistDurationMode::LongformOnly,
        Utc::now(),
        &mut mem_cache,
    );
    let _ = server.join();
    assert!(matches!(
        refresh_outcome,
        Err(CoreError::YoutubeApi {
            status: 403,
            ref reason,
            ..
        }) if reason == "quotaExceeded"
    ));
}
