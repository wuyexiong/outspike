//! Domain tests for the 4-stage YouTube outlier funnel, 24h Fresh Breakout mode,
//! `SearchOrder` (`relevance` vs `viewCount`) cache isolation, `include_long`, and `velocity_multiplier`.

use crate::TestResult;
use chrono::{TimeZone, Utc};
use outspike_core::{
    models::{FilterSpec, NichePack, ScanParams, SortBy, SourceMode},
    niche_presets::{PACK_INDIE_SAAS, PACK_TECH_AI, builtin_niche_packs},
    youtube_api::{
        MemoryApiCache, YouTubeApiClient, build_api_cache_key, build_proxied_agent,
        run_four_stage_funnel_with_client,
    },
};

#[test]
fn four_stage_funnel_executes_deep_mining_and_filters_offline() -> TestResult {
    let now_utc = Utc
        .with_ymd_and_hms(2026, 12, 17, 12, 0, 0)
        .single()
        .ok_or("valid timestamp")?;

    let pack = NichePack {
        id: PACK_INDIE_SAAS.to_owned(),
        name_en: "Indie SaaS & Apps".to_owned(),
        name_zh: "独立开发与赚钱应用".to_owned(),
        icon: "Rocket".to_owned(),
        queries: vec!["boring app makes month".to_owned()],
        disabled_queries: Vec::new(),
        default_lang: "en".to_owned(),
        default_max_subs: 50_000,
        is_builtin: true,
        sort_order: 10,
    };
    let params = ScanParams::for_pack(&pack);
    let published_after = "2026-09-18T00:00:00Z";

    let mut cache = MemoryApiCache::default();

    // Stage 1 cache: returns 4 candidate IDs (1 valid outlier, 1 short <180s, 1 paid ad, 1 big channel)
    let search_key = build_api_cache_key(
        "search",
        &[
            ("part", "id"),
            ("q", "boring app makes month"),
            ("type", "video"),
            ("videoDuration", "medium"),
            ("relevanceLanguage", "en"),
            ("publishedAfter", published_after),
            ("maxResults", "50"),
            ("order", "relevance"),
        ],
    );
    cache.entries.insert(
        search_key,
        r#"{
            "items": [
                {"id": {"videoId": "vid_hit"}},
                {"id": {"videoId": "vid_short"}},
                {"id": {"videoId": "vid_paid_ad"}},
                {"id": {"videoId": "vid_big_ch"}}
            ]
        }"#
        .to_owned(),
    );

    // Stage 2 cache: batch videos.list
    let stage2_key = build_api_cache_key(
        "videos",
        &[
            ("part", "snippet,contentDetails,statistics"),
            ("id", "vid_hit,vid_short,vid_paid_ad,vid_big_ch"),
        ],
    );
    cache.entries.insert(
        stage2_key,
        r#"{
            "items": [
                {
                    "id": "vid_hit",
                    "snippet": {
                        "publishedAt": "2026-12-05T10:00:00Z",
                        "channelId": "UC_SMALL",
                        "title": "How This Boring SaaS App Makes $45K/Month",
                        "description": "Solo developer micro-saas breakdown.",
                        "channelTitle": "Small Indie Lab",
                        "defaultAudioLanguage": "en"
                    },
                    "contentDetails": {"duration": "PT14M20S"},
                    "statistics": {"viewCount": "120000", "likeCount": "5200", "commentCount": "310"}
                },
                {
                    "id": "vid_short",
                    "snippet": {
                        "publishedAt": "2026-12-06T10:00:00Z",
                        "channelId": "UC_SMALL",
                        "title": "Quick SaaS Short",
                        "description": "Short video",
                        "channelTitle": "Small Indie Lab"
                    },
                    "contentDetails": {"duration": "PT1M10S"},
                    "statistics": {"viewCount": "90000", "likeCount": "3000", "commentCount": "40"}
                },
                {
                    "id": "vid_paid_ad",
                    "snippet": {
                        "publishedAt": "2026-12-07T10:00:00Z",
                        "channelId": "UC_SMALL",
                        "title": "Buy Our Enterprise Cloud Software Platform Today",
                        "description": "Cloud software app",
                        "channelTitle": "Small Indie Lab"
                    },
                    "contentDetails": {"duration": "PT5M00S"},
                    "statistics": {"viewCount": "200000", "likeCount": "50", "commentCount": "2"}
                },
                {
                    "id": "vid_big_ch",
                    "snippet": {
                        "publishedAt": "2026-12-05T10:00:00Z",
                        "channelId": "UC_MEGA",
                        "title": "How This App Makes Millions",
                        "description": "Big channel video",
                        "channelTitle": "Mega Tech"
                    },
                    "contentDetails": {"duration": "PT12M00S"},
                    "statistics": {"viewCount": "500000", "likeCount": "20000", "commentCount": "900"}
                }
            ]
        }"#
        .to_owned(),
    );

    // Stage 3 cache: channels.list (UC_SMALL = 6,000 subs <= 50K; UC_MEGA = 950,000 subs > 50K)
    let stage3_key = build_api_cache_key(
        "channels",
        &[
            ("part", "snippet,statistics,contentDetails"),
            ("id", "UC_SMALL,UC_MEGA"),
        ],
    );
    cache.entries.insert(
        stage3_key,
        r#"{
            "items": [
                {
                    "id": "UC_SMALL",
                    "snippet": {"title": "Small Indie Lab", "customUrl": "@smallindielab"},
                    "statistics": {"subscriberCount": "6000", "hiddenSubscriberCount": false, "videoCount": "22"},
                    "contentDetails": {"relatedPlaylists": {"uploads": "UU_SMALL"}}
                },
                {
                    "id": "UC_MEGA",
                    "snippet": {"title": "Mega Tech", "customUrl": "@megatech"},
                    "statistics": {"subscriberCount": "950000", "hiddenSubscriberCount": false, "videoCount": "400"},
                    "contentDetails": {"relatedPlaylists": {"uploads": "UU_MEGA"}}
                }
            ]
        }"#
        .to_owned(),
    );

    // Stage 4 cache: playlistItems.list includes baseline uploads + 1 unsearched sibling monster hit!
    let pl_key = build_api_cache_key(
        "playlistItems",
        &[
            ("part", "contentDetails"),
            ("playlistId", "UU_SMALL"),
            ("maxResults", "15"),
        ],
    );
    cache.entries.insert(
        pl_key,
        r#"{
            "items": [
                {"contentDetails": {"videoId": "vid_hit"}},
                {"contentDetails": {"videoId": "vid_base_1"}},
                {"contentDetails": {"videoId": "vid_base_2"}},
                {"contentDetails": {"videoId": "vid_base_3"}},
                {"contentDetails": {"videoId": "vid_sibling_gem"}}
            ]
        }"#
        .to_owned(),
    );

    let stage4_vids_key = build_api_cache_key(
        "videos",
        &[
            ("part", "snippet,contentDetails,statistics"),
            ("id", "vid_base_1,vid_base_2,vid_base_3,vid_sibling_gem"),
        ],
    );
    cache.entries.insert(
        stage4_vids_key,
        r#"{
            "items": [
                {
                    "id": "vid_base_1",
                    "snippet": {"publishedAt": "2026-11-01T10:00:00Z", "channelId": "UC_SMALL", "title": "Devlog 1", "channelTitle": "Small Indie Lab"},
                    "contentDetails": {"duration": "PT8M00S"},
                    "statistics": {"viewCount": "3000", "likeCount": "120"}
                },
                {
                    "id": "vid_base_2",
                    "snippet": {"publishedAt": "2026-11-10T10:00:00Z", "channelId": "UC_SMALL", "title": "Devlog 2", "channelTitle": "Small Indie Lab"},
                    "contentDetails": {"duration": "PT9M00S"},
                    "statistics": {"viewCount": "4000", "likeCount": "160"}
                },
                {
                    "id": "vid_base_3",
                    "snippet": {"publishedAt": "2026-11-20T10:00:00Z", "channelId": "UC_SMALL", "title": "Devlog 3", "channelTitle": "Small Indie Lab"},
                    "contentDetails": {"duration": "PT10M00S"},
                    "statistics": {"viewCount": "5000", "likeCount": "210"}
                },
                {
                    "id": "vid_sibling_gem",
                    "snippet": {
                        "publishedAt": "2026-10-15T10:00:00Z",
                        "channelId": "UC_SMALL",
                        "title": "The Hidden Business Model of a $2M Chrome Extension",
                        "description": "Software micro-saas teardown",
                        "channelTitle": "Small Indie Lab",
                        "defaultAudioLanguage": "en"
                    },
                    "contentDetails": {"duration": "PT16M45S"},
                    "statistics": {"viewCount": "240000", "likeCount": "9800", "commentCount": "540"}
                }
            ]
        }"#
        .to_owned(),
    );

    let agent = build_proxied_agent("none")?;
    let client = YouTubeApiClient::new(&agent, "TEST_FAKE_KEY")?;
    let (outliers, spent) =
        run_four_stage_funnel_with_client(&client, &pack, &params, now_utc, &mut cache)?;

    // 100% cache hit -> 0 quota spent!
    assert_eq!(spent.len(), 0);
    // Should surface `vid_sibling_gem` (deep-mined!) and `vid_hit` (search), while dropping short, paid-ad, and mega-channel
    assert_eq!(outliers.len(), 2);
    assert_eq!(outliers[0].video_id, "vid_sibling_gem");
    assert_eq!(outliers[0].source_mode, SourceMode::Mined);
    assert_eq!(outliers[1].video_id, "vid_hit");
    assert_eq!(outliers[1].source_mode, SourceMode::Search);
    assert_eq!(outliers[1].channel_handle, "@smallindielab");
    assert_eq!(outliers[1].recent_uploads.len(), 5);
    Ok(())
}

#[test]
fn short_window_published_after_and_fresh_breakout_funnel_unlock_caps() -> TestResult {
    use outspike_core::models::{RadarMode, UNLIMITED_MAX_SUBS};
    use outspike_core::youtube_api::build_published_after_rfc3339;

    let now_utc = Utc
        .with_ymd_and_hms(2026, 12, 22, 15, 37, 0)
        .single()
        .ok_or("valid timestamp")?;

    // 24h keeps exact rolling hour precision; 5d/7d/14d/90d snap to UTC midnight for cache reuse
    assert_eq!(
        build_published_after_rfc3339(now_utc, 1),
        "2026-12-21T15:00:00Z"
    );
    assert_eq!(
        build_published_after_rfc3339(now_utc, 5),
        "2026-12-17T00:00:00Z"
    );
    assert_eq!(
        build_published_after_rfc3339(now_utc, 7),
        "2026-12-15T00:00:00Z"
    );
    assert_eq!(
        build_published_after_rfc3339(now_utc, 14),
        "2026-12-08T00:00:00Z"
    );
    assert_eq!(
        build_published_after_rfc3339(now_utc, 90),
        "2026-09-23T00:00:00Z"
    );

    let pack = NichePack {
        id: PACK_TECH_AI.to_owned(),
        name_en: "Tech, AI & Coding".to_owned(),
        name_zh: "科技 AI 与开源工程".to_owned(),
        icon: "Cpu".to_owned(),
        queries: vec!["ai coding agent workflow tested".to_owned()],
        disabled_queries: Vec::new(),
        default_lang: "en".to_owned(),
        default_max_subs: 50_000,
        is_builtin: true,
        sort_order: 20,
    };

    // Outlier mode preserves canonical 90d / 50K / 3.5x defaults
    let outlier_params =
        ScanParams::for_pack_with_mode(&pack, RadarMode::Outlier, &FilterSpec::default(), "en");
    assert_eq!(outlier_params.days, 90);
    assert_eq!(outlier_params.max_subs, 50_000);
    assert!((outlier_params.min_multiplier - 3.5).abs() < 0.01);

    // Fresh Breakout 24h mode propagates days=1, unlimited subs, 0.0 multiplier, and ViewCount order
    let mut fresh_filters = RadarMode::FreshBreakout.default_filter_spec();
    fresh_filters.max_age_days = 1;
    let fresh_params =
        ScanParams::for_pack_with_mode(&pack, RadarMode::FreshBreakout, &fresh_filters, "en");
    assert_eq!(fresh_params.days, 1);
    assert_eq!(fresh_params.mine_days, 1);
    assert_eq!(fresh_params.max_subs, UNLIMITED_MAX_SUBS);
    assert!(fresh_params.min_multiplier.abs() < 0.01);
    assert_eq!(
        fresh_params.search_order,
        outspike_core::models::SearchOrder::ViewCount
    );

    // Offline 4-stage funnel proves 24h publishedAfter + order=viewCount + unlimited subs + real <24h VPH
    let mut cache = MemoryApiCache::default();
    let search_key = build_api_cache_key(
        "search",
        &[
            ("part", "id"),
            ("q", "ai coding agent workflow tested"),
            ("type", "video"),
            ("videoDuration", "medium"),
            ("relevanceLanguage", "en"),
            ("publishedAfter", "2026-12-21T15:00:00Z"),
            ("maxResults", "50"),
            ("order", "viewCount"),
        ],
    );
    cache.entries.insert(
        search_key,
        r#"{"items":[{"id":{"videoId":"vid_fresh_4h"}}]}"#.to_owned(),
    );

    let stage2_key = build_api_cache_key(
        "videos",
        &[
            ("part", "snippet,contentDetails,statistics"),
            ("id", "vid_fresh_4h"),
        ],
    );
    cache.entries.insert(
        stage2_key,
        r#"{
            "items": [{
                "id": "vid_fresh_4h",
                "snippet": {
                    "publishedAt": "2026-12-22T11:37:00Z",
                    "channelId": "UC_BIG_AI",
                    "title": "New AI Coding Agent Benchmark Breakdown",
                    "description": "Testing local coding agents on real repos.",
                    "channelTitle": "Big AI Engineering",
                    "defaultAudioLanguage": "en"
                },
                "contentDetails": {"duration": "PT14M10S"},
                "statistics": {"viewCount": "40000", "likeCount": "2200", "commentCount": "310"}
            }]
        }"#
        .to_owned(),
    );

    let stage3_key = build_api_cache_key(
        "channels",
        &[
            ("part", "snippet,statistics,contentDetails"),
            ("id", "UC_BIG_AI"),
        ],
    );
    cache.entries.insert(
        stage3_key,
        r#"{
            "items": [{
                "id": "UC_BIG_AI",
                "snippet": {"title": "Big AI Engineering", "customUrl": "@bigaieng"},
                "statistics": {"subscriberCount": "320000", "hiddenSubscriberCount": false, "videoCount": "95"},
                "contentDetails": {"relatedPlaylists": {"uploads": "UU_BIG_AI"}}
            }]
        }"#
        .to_owned(),
    );

    let pl_key = build_api_cache_key(
        "playlistItems",
        &[
            ("part", "contentDetails"),
            ("playlistId", "UU_BIG_AI"),
            ("maxResults", "15"),
        ],
    );
    cache.entries.insert(
        pl_key,
        r#"{
            "items": [
                {"contentDetails": {"videoId": "vid_fresh_4h"}},
                {"contentDetails": {"videoId": "vid_old_base1"}},
                {"contentDetails": {"videoId": "vid_old_base2"}}
            ]
        }"#
        .to_owned(),
    );

    let stage4_vids_key = build_api_cache_key(
        "videos",
        &[
            ("part", "snippet,contentDetails,statistics"),
            ("id", "vid_old_base1,vid_old_base2"),
        ],
    );
    cache.entries.insert(
        stage4_vids_key,
        r#"{
            "items": [
                {
                    "id": "vid_old_base1",
                    "snippet": {"publishedAt": "2026-12-10T10:00:00Z", "channelId": "UC_BIG_AI", "title": "Older AI Tool Review", "description": "AI benchmark", "channelTitle": "Big AI Engineering", "defaultAudioLanguage": "en"},
                    "contentDetails": {"duration": "PT11M00S"},
                    "statistics": {"viewCount": "20000", "likeCount": "900", "commentCount": "50"}
                },
                {
                    "id": "vid_old_base2",
                    "snippet": {"publishedAt": "2026-12-01T10:00:00Z", "channelId": "UC_BIG_AI", "title": "Older Coding Setup", "description": "Developer workflow", "channelTitle": "Big AI Engineering", "defaultAudioLanguage": "en"},
                    "contentDetails": {"duration": "PT12M00S"},
                    "statistics": {"viewCount": "20000", "likeCount": "850", "commentCount": "45"}
                }
            ]
        }"#
        .to_owned(),
    );

    let agent = build_proxied_agent("none")?;
    let client = YouTubeApiClient::new(&agent, "fake-key")?;
    let (hits, spends) =
        run_four_stage_funnel_with_client(&client, &pack, &fresh_params, now_utc, &mut cache)?;

    assert!(
        spends.is_empty(),
        "all mock calls served from MemoryApiCache"
    );
    // Only the 4h-old video qualifies; 12d/21d baseline uploads are NOT deep-mined into a 24h scan
    assert_eq!(hits.len(), 1);
    let fresh_hit = &hits[0];
    assert_eq!(fresh_hit.video_id, "vid_fresh_4h");
    assert_eq!(fresh_hit.subs, 320_000);
    assert!((fresh_hit.age_hours - 4.0).abs() < 0.01);
    assert_eq!(fresh_hit.views_per_hour, 10_000);
    assert_eq!(fresh_hit.views_per_day, 240_000);
    assert!((fresh_hit.outlier_multiplier - 2.0).abs() < 0.01);
    assert!(fresh_hit.is_fresh_hot_video());

    Ok(())
}

#[test]
fn step_5_1_search_order_cache_isolation_include_long_and_dual_layer_presets() -> TestResult {
    use outspike_core::models::{
        RadarMode, STAGE4_MAX_BASELINE_CHANNELS, SearchOrder, UNLIMITED_MAX_SUBS,
    };
    use outspike_core::niche_presets::{
        contains_forbidden_emoji, effective_pack_for_mode, find_builtin_pack,
        fresh_breakout_queries_for_pack,
    };

    assert_eq!(STAGE4_MAX_BASELINE_CHANNELS, 45);
    assert_eq!(ScanParams::default().search_order, SearchOrder::Relevance);

    // Legacy ScanParams JSON without `search_order` deserializes cleanly to Relevance
    let legacy_params_json = r#"{
        "days": 90,
        "mine_days": 180,
        "max_subs": 50000,
        "min_views": 15000,
        "min_multiplier": 3.5,
        "min_views_to_subs": 3.0,
        "min_duration_sec": 180,
        "per_query": 50,
        "include_long": false,
        "lang": "en",
        "allow_non_en": false,
        "enforce_domain_anchor": true
    }"#;
    let parsed_legacy_params: ScanParams = serde_json::from_str(legacy_params_json)?;
    assert_eq!(parsed_legacy_params.search_order, SearchOrder::Relevance);

    // Built-in packs: Outlier uses dual-layer mixed queries; FreshBreakout uses 1..=3 word topic queries
    for pack in builtin_niche_packs() {
        assert_eq!(
            pack.queries.len(),
            6,
            "expected 6 dual-layer mixed Outlier queries for {}",
            pack.id
        );
        for q in &pack.queries {
            assert!(!contains_forbidden_emoji(q));
            assert!(q.split_whitespace().count() >= 3);
        }

        let fresh_qs =
            fresh_breakout_queries_for_pack(&pack.id).ok_or("missing fresh breakout queries")?;
        assert!(fresh_qs.len() >= 5);
        for fq in fresh_qs {
            assert!(!contains_forbidden_emoji(fq));
            let wc = fq.split_whitespace().count();
            assert!(
                (1..=3).contains(&wc),
                "FreshBreakout viewCount query `{fq}` in {} must be 1..=3 words (got {wc})",
                pack.id
            );
        }

        let eff_outlier = effective_pack_for_mode(&pack, RadarMode::Outlier);
        assert_eq!(eff_outlier.queries, pack.queries);
        let eff_fresh = effective_pack_for_mode(&pack, RadarMode::FreshBreakout);
        assert_ne!(eff_fresh.queries, pack.queries);
        assert_eq!(eff_fresh.queries.len(), fresh_qs.len());
    }

    // Custom Niche Pack falls back cleanly to its own `queries` in FreshBreakout mode
    let custom_pack = NichePack {
        id: "user_rust_gpu".to_owned(),
        name_en: "Rust GPU".to_owned(),
        name_zh: "Rust 图形渲染".to_owned(),
        icon: "Code".to_owned(),
        queries: vec![
            "wgpu compute shader".to_owned(),
            "gpui native ui".to_owned(),
        ],
        disabled_queries: Vec::new(),
        default_lang: "en".to_owned(),
        default_max_subs: 30_000,
        is_builtin: false,
        sort_order: 120,
    };
    assert_eq!(
        effective_pack_for_mode(&custom_pack, RadarMode::FreshBreakout).queries,
        custom_pack.queries
    );

    let tech_pack = find_builtin_pack(PACK_TECH_AI).ok_or("tech_ai builtin")?;

    // Outlier 7d keeps SearchOrder::Relevance; FreshBreakout <=14d uses ViewCount; FreshBreakout 30d uses Relevance
    let mut outlier_7d_f = RadarMode::Outlier.default_filter_spec();
    outlier_7d_f.max_age_days = 7;
    let outlier_7d_p =
        ScanParams::for_pack_with_mode(&tech_pack, RadarMode::Outlier, &outlier_7d_f, "en");
    assert_eq!(outlier_7d_p.search_order, SearchOrder::Relevance);

    for short_d in [1_u32, 5, 7, 14] {
        let mut f = RadarMode::FreshBreakout.default_filter_spec();
        f.max_age_days = short_d;
        let p = ScanParams::for_pack_with_mode(&tech_pack, RadarMode::FreshBreakout, &f, "en");
        assert_eq!(p.search_order, SearchOrder::ViewCount);
        assert!(p.min_multiplier.abs() < 0.001);
        assert_eq!(p.max_subs, UNLIMITED_MAX_SUBS);
    }

    let mut fresh_30d_f = RadarMode::FreshBreakout.default_filter_spec();
    fresh_30d_f.max_age_days = 30;
    fresh_30d_f.include_long = true;
    let fresh_30d_p =
        ScanParams::for_pack_with_mode(&tech_pack, RadarMode::FreshBreakout, &fresh_30d_f, "en");
    assert_eq!(fresh_30d_p.search_order, SearchOrder::Relevance);
    assert!(fresh_30d_p.include_long);

    // Pack scan cache keys isolate SearchOrder and include_long while preserving legacy default key
    let default_outlier_p = ScanParams::for_pack_with_mode(
        &tech_pack,
        RadarMode::Outlier,
        &FilterSpec::default(),
        "en",
    );
    assert_eq!(
        default_outlier_p.pack_scan_cache_key(&tech_pack, RadarMode::Outlier, "en"),
        "tech_ai"
    );
    let mut outlier_long_p = default_outlier_p.clone();
    outlier_long_p.include_long = true;
    let key_long = outlier_long_p.pack_scan_cache_key(&tech_pack, RadarMode::Outlier, "en");
    assert!(key_long.ends_with(":long"));
    assert_ne!(key_long, "tech_ai");

    let mut fresh_vc = ScanParams::for_pack_with_mode(
        &tech_pack,
        RadarMode::FreshBreakout,
        &RadarMode::FreshBreakout.default_filter_spec(),
        "en",
    );
    let key_vc = fresh_vc.pack_scan_cache_key(&tech_pack, RadarMode::FreshBreakout, "en");
    fresh_vc.search_order = SearchOrder::Relevance;
    let key_rel = fresh_vc.pack_scan_cache_key(&tech_pack, RadarMode::FreshBreakout, "en");
    assert_ne!(
        key_vc, key_rel,
        "pack_scan_cache_key must isolate relevance vs viewCount"
    );

    // API cache key isolation + include_long (>20min videoDuration=long) in 4-stage offline funnel
    let now_utc = Utc
        .with_ymd_and_hms(2026, 12, 22, 15, 0, 0)
        .single()
        .ok_or("valid timestamp")?;
    let single_seed_pack = NichePack {
        queries: vec!["ai coding".to_owned()],
        ..tech_pack
    };
    let mut cache = MemoryApiCache::default();
    let key_search_rel = build_api_cache_key(
        "search",
        &[
            ("part", "id"),
            ("q", "ai coding"),
            ("type", "video"),
            ("videoDuration", "medium"),
            ("relevanceLanguage", "en"),
            ("publishedAfter", "2026-12-15T00:00:00Z"),
            ("maxResults", "50"),
            ("order", "relevance"),
        ],
    );
    let key_search_vc_med = build_api_cache_key(
        "search",
        &[
            ("part", "id"),
            ("q", "ai coding"),
            ("type", "video"),
            ("videoDuration", "medium"),
            ("relevanceLanguage", "en"),
            ("publishedAfter", "2026-12-15T00:00:00Z"),
            ("maxResults", "50"),
            ("order", "viewCount"),
        ],
    );
    let key_search_vc_long = build_api_cache_key(
        "search",
        &[
            ("part", "id"),
            ("q", "ai coding"),
            ("type", "video"),
            ("videoDuration", "long"),
            ("relevanceLanguage", "en"),
            ("publishedAfter", "2026-12-15T00:00:00Z"),
            ("maxResults", "50"),
            ("order", "viewCount"),
        ],
    );
    assert_ne!(key_search_rel, key_search_vc_med);
    assert_ne!(key_search_vc_med, key_search_vc_long);

    // Seed DIFFERENT video IDs under relevance vs viewCount medium vs viewCount long to prove zero cross-reads
    cache.entries.insert(
        key_search_rel,
        r#"{"items":[{"id":{"videoId":"vid_rel_only"}}]}"#.to_owned(),
    );
    cache.entries.insert(
        key_search_vc_med,
        r#"{"items":[{"id":{"videoId":"vid_vc_med"}}]}"#.to_owned(),
    );
    cache.entries.insert(
        key_search_vc_long,
        r#"{"items":[{"id":{"videoId":"vid_vc_32m"}}]}"#.to_owned(),
    );

    let stage2_vc_key = build_api_cache_key(
        "videos",
        &[
            ("part", "snippet,contentDetails,statistics"),
            ("id", "vid_vc_med,vid_vc_32m"),
        ],
    );
    cache.entries.insert(
        stage2_vc_key,
        r#"{
            "items": [
                {
                    "id": "vid_vc_med",
                    "snippet": {
                        "publishedAt": "2026-12-22T09:00:00Z",
                        "channelId": "UC_AI_STAGE5",
                        "title": "AI Coding Agents Real Benchmark",
                        "description": "Testing AI coding workflows.",
                        "channelTitle": "Systems AI Lab",
                        "defaultAudioLanguage": "en"
                    },
                    "contentDetails": {"duration": "PT12M00S"},
                    "statistics": {"viewCount": "36000", "likeCount": "2100", "commentCount": "180"}
                },
                {
                    "id": "vid_vc_32m",
                    "snippet": {
                        "publishedAt": "2026-12-21T15:00:00Z",
                        "channelId": "UC_AI_STAGE5",
                        "title": "Deep Software Engineering Architecture Breakdown",
                        "description": "32-minute deep dive into compiler and LLM architecture.",
                        "channelTitle": "Systems AI Lab",
                        "defaultAudioLanguage": "en"
                    },
                    "contentDetails": {"duration": "PT32M15S"},
                    "statistics": {"viewCount": "60000", "likeCount": "3900", "commentCount": "410"}
                }
            ]
        }"#
        .to_owned(),
    );
    cache.entries.insert(
        build_api_cache_key(
            "channels",
            &[
                ("part", "snippet,statistics,contentDetails"),
                ("id", "UC_AI_STAGE5"),
            ],
        ),
        r#"{
            "items": [{
                "id": "UC_AI_STAGE5",
                "snippet": {"title": "Systems AI Lab", "customUrl": "@systemsailab"},
                "statistics": {"subscriberCount": "350000", "hiddenSubscriberCount": false, "videoCount": "120"},
                "contentDetails": {"relatedPlaylists": {"uploads": "UU_AI_STAGE5"}}
            }]
        }"#
        .to_owned(),
    );
    cache.entries.insert(
        build_api_cache_key(
            "playlistItems",
            &[
                ("part", "contentDetails"),
                ("playlistId", "UU_AI_STAGE5"),
                ("maxResults", "15"),
            ],
        ),
        r#"{
            "items": [
                {"contentDetails": {"videoId": "vid_vc_med"}},
                {"contentDetails": {"videoId": "vid_vc_32m"}},
                {"contentDetails": {"videoId": "vid_hist_1"}},
                {"contentDetails": {"videoId": "vid_hist_2"}}
            ]
        }"#
        .to_owned(),
    );
    cache.entries.insert(
        build_api_cache_key(
            "videos",
            &[
                ("part", "snippet,contentDetails,statistics"),
                ("id", "vid_hist_1,vid_hist_2"),
            ],
        ),
        r#"{
            "items": [
                {
                    "id": "vid_hist_1",
                    "snippet": {"publishedAt": "2026-11-27T15:00:00Z", "channelId": "UC_AI_STAGE5", "title": "Prior AI Video 1", "description": "AI", "channelTitle": "Systems AI Lab", "defaultAudioLanguage": "en"},
                    "contentDetails": {"duration": "PT15M00S"},
                    "statistics": {"viewCount": "120000", "likeCount": "5000", "commentCount": "300"}
                },
                {
                    "id": "vid_hist_2",
                    "snippet": {"publishedAt": "2026-11-27T15:00:00Z", "channelId": "UC_AI_STAGE5", "title": "Prior AI Video 2", "description": "AI", "channelTitle": "Systems AI Lab", "defaultAudioLanguage": "en"},
                    "contentDetails": {"duration": "PT16M00S"},
                    "statistics": {"viewCount": "120000", "likeCount": "4800", "commentCount": "290"}
                }
            ]
        }"#
        .to_owned(),
    );

    let mut fresh_long_filters = RadarMode::FreshBreakout.default_filter_spec();
    fresh_long_filters.include_long = true;
    let fresh_long_params = ScanParams::for_pack_with_mode(
        &single_seed_pack,
        RadarMode::FreshBreakout,
        &fresh_long_filters,
        "en",
    );

    let agent = build_proxied_agent("none")?;
    let client = YouTubeApiClient::new(&agent, "fake-key")?;
    let (hits, spends) = run_four_stage_funnel_with_client(
        &client,
        &single_seed_pack,
        &fresh_long_params,
        now_utc,
        &mut cache,
    )?;
    assert_eq!(spends.len(), 0);
    assert_eq!(hits.len(), 2);
    // Must never cross-read `vid_rel_only` from the relevance cache entry!
    assert!(hits.iter().all(|v| v.video_id != "vid_rel_only"));

    // Verify <7d (6h old) high-VPH video (`36K` views vs `120K` cumulative median -> `0.30x` cumulative!)
    // survives `min_multiplier = 0.0` AND receives high `velocity_multiplier`!
    let hit_6h = hits
        .iter()
        .find(|v| v.video_id == "vid_vc_med")
        .ok_or("6h fresh hit survived")?;
    assert!((hit_6h.outlier_multiplier - 0.30).abs() < 0.02);
    assert_eq!(hit_6h.views_per_hour, 6_000);
    // Sibling baseline: vid_vc_32m (60K / 24h = 2500 VPH), vid_hist_1 (120K / 600h = 200 VPH), vid_hist_2 (200 VPH) -> median = 200 VPH -> 6000 / 200 = 30.0x!
    assert!(
        (hit_6h.velocity_multiplier - 30.0).abs() < 0.05,
        "expected 30.0x velocity_multiplier, got {}",
        hit_6h.velocity_multiplier
    );

    let hit_32m = hits
        .iter()
        .find(|v| v.video_id == "vid_vc_32m")
        .ok_or(">20min long hit captured")?;
    assert_eq!(hit_32m.duration_sec, 1_935);
    assert!((hit_32m.velocity_multiplier - 12.5).abs() < 0.05);

    // SortBy::VelocityMultiplier orders 30.0x ahead of 12.5x even though 32m video has higher cumulative views
    let mut by_vel_mult = hits;
    outspike_core::scoring::sort_outliers(&mut by_vel_mult, SortBy::VelocityMultiplier);
    assert_eq!(by_vel_mult[0].video_id, "vid_vc_med");
    assert_eq!(by_vel_mult[1].video_id, "vid_vc_32m");

    Ok(())
}
