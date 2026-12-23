//! Domain tests for the 4 bilingual AI prompt templates, full chaptered transcript & comment signal injection,
//! legacy `VideoOutlier` / `NichePack` JSON deserialization fallbacks, Top-45 VPH quota guardrail, and pure quota estimator.

use crate::{TestResult, sample_outlier};
use chrono::{TimeZone, Utc};
use outspike_core::{
    i18n::Locale,
    models::{
        ContentStyle, FilterSpec, HotComment, NichePack, PromptTemplateKind, ScanParams,
        TeardownMaterials, TranscriptSegment, VideoOutlier,
    },
    niche_presets::PACK_TECH_AI,
    prompt_builder::{PromptContext, build_forensic_prompt},
    youtube_api::{
        MemoryApiCache, YouTubeApiClient, build_api_cache_key, build_proxied_agent,
        run_four_stage_funnel_with_client,
    },
};
use std::sync::Arc;

#[test]
fn bilingual_prompt_builder_renders_all_four_templates_cleanly() {
    let outlier = sample_outlier(
        "vid_demo",
        "UC_DEMO",
        1_890_000,
        10_500,
        246.7,
        180.0,
        ContentStyle::Teardown,
    );
    let materials = TeardownMaterials {
        video_id: "vid_demo".to_owned(),
        comments: vec![HotComment {
            comment_id: "c1".to_owned(),
            author: "BuilderJane".to_owned(),
            text: "The cancellation fee breakdown at 02:15 blew my mind.".to_owned(),
            like_count: 1_420,
            reply_count: 34,
            published_at: "2026-12-08".to_owned(),
        }],
        transcript: vec![
            TranscriptSegment::new(0.0, 5.0, "Adobe charged him $290 to cancel his plan."),
            TranscriptSegment::new(60.0, 6.0, "Let us inspect the exact unit economics."),
        ],
        fetched_at_unix: 1_765_000_000,
    };

    for locale in [Locale::En, Locale::ZhCn] {
        let ctx = PromptContext::new(&outlier, locale)
            .with_materials(&materials)
            .with_target_niche("AI Developer Tools");

        for kind in PromptTemplateKind::ALL {
            let prompt = build_forensic_prompt(kind, &ctx);
            assert!(prompt.contains("1.89M"));
            assert!(prompt.contains("246.7x"));
            assert!(prompt.contains("BuilderJane"));
            assert!(prompt.contains("Adobe charged him $290"));
            assert!(prompt.contains("AI Developer Tools"));
        }
    }
}

#[test]
fn prompt_builder_embeds_full_chaptered_transcript_and_comment_insights_without_4200_truncation() {
    use outspike_core::prompt_builder::TranscriptBudget;

    let mut outlier = (*sample_outlier(
        "vid_long_1",
        "UC_LONG",
        820_000,
        14_200,
        78.5,
        57.7,
        ContentStyle::Teardown,
    ))
    .clone();
    outlier.duration_sec = 1_200;
    outlier.duration_fmt = "20:00".to_owned();
    outlier.description = "\
Full teardown dossier.
0:00 Hook & The Pricing Shock
02:00 Chapter Two Deep Math
08:00 Chapter Three Payoff & Outro
"
    .to_owned();

    // Build a realistic long transcript (> 15,000 chars) that previously would have been cut at 4,200 chars.
    let mut transcript = vec![TranscriptSegment::new(
        0.0,
        6.0,
        "First five seconds validate the click immediately.",
    )];
    for i in 0..160_u32 {
        let sec = f64::from(50 + i * 5);
        transcript.push(TranscriptSegment::new(
            sec,
            4.5,
            format!(
                "Segment #{i:03}: detailed forensic evidence explaining unit margins, retention mechanics, and conversion funnel math."
            ),
        ));
    }
    transcript.push(TranscriptSegment::new(
        960.0,
        6.0,
        "FINAL_PAYOFF_MARKER: This closing loop ties back to the very first question.",
    ));

    let materials = TeardownMaterials {
        video_id: "vid_long_1".to_owned(),
        comments: vec![
            HotComment {
                comment_id: "cm_hot_1".to_owned(),
                author: "ViewerPro".to_owned(),
                text: "At 02:00 when the chart dropped, everything clicked.".to_owned(),
                like_count: 950,
                reply_count: 9,
                published_at: "2026-12-10".to_owned(),
            },
            HotComment {
                comment_id: "cm_hot_2".to_owned(),
                author: "BuilderKai".to_owned(),
                text: "Can you make a video breaking down annual vs monthly churn next?".to_owned(),
                like_count: 420,
                reply_count: 14,
                published_at: "2026-12-11".to_owned(),
            },
        ],
        transcript,
        fetched_at_unix: 1_765_000_000,
    };

    // 1. Default Full budget: ZERO 4,200-char truncation, official chapters injected, comment signals embedded
    for locale in [Locale::En, Locale::ZhCn] {
        let full_ctx = PromptContext::new(&outlier, locale).with_materials(&materials);
        let full_prompt =
            build_forensic_prompt(PromptTemplateKind::FullForensicTeardown, &full_ctx);

        assert!(full_prompt.contains("FINAL_PAYOFF_MARKER"));
        assert!(full_prompt.contains("#### [02:00] Chapter Two Deep Math"));
        assert!(full_prompt.contains("#### [08:00] Chapter Three Payoff & Outro"));
        assert!(full_prompt.contains("[02:00]"));
        assert!(full_prompt.contains("BuilderKai"));
        assert!(full_prompt.contains("Segment #014"));
        assert!(!full_prompt.contains("12K"));
    }

    // 2. Compact 12K budget: keeps Golden Hook intact, caps body around 12K with clean notice
    let compact_ctx = PromptContext::new(&outlier, Locale::En)
        .with_materials(&materials)
        .with_transcript_budget(TranscriptBudget::Compact12k);
    let compact_prompt =
        build_forensic_prompt(PromptTemplateKind::FullForensicTeardown, &compact_ctx);
    assert!(compact_prompt.contains("First five seconds validate the click immediately."));
    assert!(compact_prompt.contains("12K compact budget"));
    assert!(!compact_prompt.contains("FINAL_PAYOFF_MARKER"));
}

#[test]
fn legacy_video_outlier_json_deserializes_with_hourly_vph_fallbacks() -> TestResult {
    // Legacy v1.0 cached JSON omitting `age_hours` and `views_per_hour` completely
    let legacy_json = r#"{
        "video_id": "legacy_v1_01",
        "url": "https://www.youtube.com/watch?v=legacy_v1_01",
        "title": "Legacy Cached Outlier",
        "description": "Older cached record",
        "channel_id": "UC_LEGACY",
        "channel_title": "Legacy Lab",
        "channel_handle": "@legacylab",
        "channel_url": "https://www.youtube.com/@legacylab",
        "published_at": "2026-12-01",
        "age_days": 10.0,
        "duration_sec": 780,
        "duration_fmt": "13:00",
        "views": 240000,
        "likes": 9600,
        "comments": 410,
        "views_per_day": 24000,
        "thumbnail_url": "https://i.ytimg.com/vi/legacy_v1_01/hqdefault.jpg",
        "pack_id": "indie_saas",
        "lane_label": "Indie SaaS & Apps",
        "matched_query": "boring app makes month",
        "source_mode": "search",
        "content_style": "teardown",
        "subs": 8000,
        "channel_video_count": 14,
        "median_views": 6000,
        "recent_longform_count": 10,
        "outlier_multiplier": 40.0,
        "views_to_subs": 30.0,
        "is_consistent_winner": false,
        "effective_outlier_score": 40.0,
        "teardown_priority_score": 46.0
    }"#;

    let decoded: VideoOutlier = serde_json::from_str(legacy_json)?;
    assert_eq!(decoded.video_id, "legacy_v1_01");
    assert!((decoded.age_hours - 240.0).abs() < 0.01);
    assert_eq!(decoded.views_per_hour, 1_000);
    assert_eq!(decoded.effective_views_per_hour(), 1_000);

    // Legacy record with zeroed age_days falls back from published_at and views_per_day
    let fallback_pub_json = legacy_json.replace("\"age_days\": 10.0", "\"age_days\": 0.0");
    let decoded_pub: VideoOutlier = serde_json::from_str(&fallback_pub_json)?;
    assert!(decoded_pub.age_hours >= 1.0);
    assert_eq!(decoded_pub.views_per_hour, 1_000);

    // New JSON with explicit sub-day age_hours & views_per_hour round-trips verbatim
    let mut modern = decoded;
    modern.age_days = 0.25;
    modern.age_hours = 6.0;
    modern.views_per_hour = 8_500;
    let reserialized = serde_json::to_string(&modern)?;
    let roundtripped: VideoOutlier = serde_json::from_str(&reserialized)?;
    assert!((roundtripped.age_hours - 6.0).abs() < 0.01);
    assert_eq!(roundtripped.views_per_hour, 8_500);
    assert!(roundtripped.is_fresh_hot_video());

    Ok(())
}

#[test]
fn step_5_1_legacy_outlier_deserialization_derives_velocity_multiplier_and_top_45_guardrail_caps_quota()
-> TestResult {
    use outspike_core::models::{
        RadarMode, STAGE4_MAX_BASELINE_CHANNELS, SearchOrder, UNLIMITED_MAX_SUBS,
    };

    // 1. Legacy SQLite JSON without `velocity_multiplier` derives deterministic velocity multiplier from `recent_uploads`
    let legacy_with_uploads_json = r#"{
        "video_id": "vid_legacy_6h",
        "url": "https://www.youtube.com/watch?v=vid_legacy_6h",
        "title": "Legacy Cached Fresh Hit",
        "description": "Cached before Step 5.1",
        "channel_id": "UC_LEGACY_CH",
        "channel_title": "Legacy AI",
        "channel_handle": "@legacyai",
        "channel_url": "https://www.youtube.com/@legacyai",
        "published_at": "2026-12-20",
        "age_days": 0.5,
        "age_hours": 12.0,
        "duration_sec": 780,
        "duration_fmt": "13:00",
        "views": 48000,
        "likes": 2400,
        "comments": 190,
        "views_per_day": 96000,
        "views_per_hour": 4000,
        "thumbnail_url": "https://i.ytimg.com/vi/vid_legacy_6h/hqdefault.jpg",
        "local_thumb_path": null,
        "pack_id": "tech_ai",
        "lane_label": "Tech, AI & Coding",
        "matched_query": "ai coding",
        "source_mode": "search",
        "content_style": "teardown",
        "subs": 200000,
        "channel_video_count": 60,
        "median_views": 96000,
        "recent_longform_count": 3,
        "outlier_multiplier": 0.5,
        "views_to_subs": 0.24,
        "is_consistent_winner": false,
        "effective_outlier_score": 0.5,
        "teardown_priority_score": 0.58,
        "recent_uploads": [
            {"video_id": "u_prev_1", "title": "Prev 1", "views": 96000, "duration_sec": 700, "published_at": "2026-12-01"},
            {"video_id": "u_prev_2", "title": "Prev 2", "views": 96000, "duration_sec": 720, "published_at": "2026-12-01"}
        ],
        "is_bookmarked": true
    }"#;
    let hydrated: VideoOutlier = serde_json::from_str(legacy_with_uploads_json)?;
    assert!(
        hydrated.velocity_multiplier > 15.0,
        "legacy JSON must derive high velocity_multiplier from recent_uploads (got {})",
        hydrated.velocity_multiplier
    );

    // Legacy JSON with empty `recent_uploads` falls back cleanly to `outlier_multiplier`
    let legacy_empty_uploads = legacy_with_uploads_json.replace(
        r#""outlier_multiplier": 0.5"#,
        r#""outlier_multiplier": 4.25"#,
    );
    let legacy_no_uploads: serde_json::Value = serde_json::from_str(&legacy_empty_uploads)?;
    let mut obj = legacy_no_uploads;
    if let Some(map) = obj.as_object_mut() {
        map.insert("recent_uploads".to_owned(), serde_json::json!([]));
    }
    let hydrated_fallback: VideoOutlier = serde_json::from_value(obj)?;
    assert!((hydrated_fallback.velocity_multiplier - 4.25).abs() < 0.01);

    // 2. Stage 4 Top-45 High-VPH Channel Quota Guardrail under local mock HTTP server:
    // 6 seeds (600 units) returning 60 distinct qualifying channels -> Stage 4 MUST cap playlistItems.list at 45 channels,
    // locking total scan spend squarely inside ~650..=700 units and dropping only the 15 lowest-VPH tail channels!
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let playlist_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let playlist_calls_srv = Arc::clone(&playlist_calls);

    let server = std::thread::spawn(move || {
        use std::io::{Read, Write};
        while let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0_u8; 8_192];
            let Ok(n) = stream.read(&mut buf) else {
                break;
            };
            if n == 0 {
                break;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            if first_line.contains("/__stop__") {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
                break;
            }

            let body = if first_line.contains("/youtube/v3/search?") {
                assert!(
                    first_line.contains("order=viewCount"),
                    "FreshBreakout short window must pass order=viewCount: {first_line}"
                );
                // Extract seed index 0..6 from `q=seed_N` so each of the 6 seeds contributes 10 unique channels (60 total)
                let seed_idx: usize = (0..6)
                    .find(|i| first_line.contains(&format!("seed_{i}")))
                    .unwrap_or(0);
                let items: Vec<serde_json::Value> = (0..10)
                    .map(|j| {
                        let idx = seed_idx * 10 + j;
                        serde_json::json!({ "id": { "videoId": format!("vid_c_{idx:02}") } })
                    })
                    .collect();
                serde_json::json!({ "items": items }).to_string()
            } else if first_line.contains("/youtube/v3/videos?") {
                // Parse requested comma-separated (%2C) video IDs
                let ids_param = first_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .split("id=")
                    .nth(1)
                    .unwrap_or("")
                    .split('&')
                    .next()
                    .unwrap_or("");
                let decoded = ids_param.replace("%2C", ",");
                let items: Vec<serde_json::Value> = decoded
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(|vid| {
                        if let Some(num_s) = vid.strip_prefix("vid_c_") {
                            let idx = num_s.parse::<u64>().unwrap_or(0);
                            // Channel idx 0..60 gets increasing views `(idx + 1) * 10_000` published 5h ago -> VPH = (idx + 1) * 2_000
                            let views = (idx + 1) * 10_000;
                            serde_json::json!({
                                "id": vid,
                                "snippet": {
                                    "publishedAt": "2026-12-22T10:00:00Z",
                                    "channelId": format!("UC_GUARD_{idx:02}"),
                                    "title": format!("AI Agent Architecture Breakdown #{idx}"),
                                    "description": "AI agent developer benchmark",
                                    "channelTitle": format!("AI Channel {idx}"),
                                    "defaultAudioLanguage": "en"
                                },
                                "contentDetails": { "duration": "PT12M00S" },
                                "statistics": {
                                    "viewCount": views.to_string(),
                                    "likeCount": (views / 20).to_string(),
                                    "commentCount": "80"
                                }
                            })
                        } else {
                            // Historical baseline video (20 days old, 24,000 views -> 50 VPH)
                            let cid_idx = vid
                                .trim_start_matches("base1_")
                                .trim_start_matches("base2_");
                            serde_json::json!({
                                "id": vid,
                                "snippet": {
                                    "publishedAt": "2026-12-02T15:00:00Z",
                                    "channelId": format!("UC_GUARD_{cid_idx}"),
                                    "title": "Historical AI Upload",
                                    "description": "AI developer tool",
                                    "channelTitle": format!("AI Channel {cid_idx}"),
                                    "defaultAudioLanguage": "en"
                                },
                                "contentDetails": { "duration": "PT11M00S" },
                                "statistics": {
                                    "viewCount": "24000",
                                    "likeCount": "1100",
                                    "commentCount": "40"
                                }
                            })
                        }
                    })
                    .collect();
                serde_json::json!({ "items": items }).to_string()
            } else if first_line.contains("/youtube/v3/channels?") {
                let ids_param = first_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .split("id=")
                    .nth(1)
                    .unwrap_or("")
                    .split('&')
                    .next()
                    .unwrap_or("");
                let decoded = ids_param.replace("%2C", ",");
                let items: Vec<serde_json::Value> = decoded
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(|cid| {
                        let suffix = cid.trim_start_matches("UC_GUARD_");
                        serde_json::json!({
                            "id": cid,
                            "snippet": { "title": format!("AI Channel {suffix}"), "customUrl": format!("@aich{suffix}") },
                            "statistics": { "subscriberCount": "180000", "hiddenSubscriberCount": false, "videoCount": "45" },
                            "contentDetails": { "relatedPlaylists": { "uploads": format!("UU_GUARD_{suffix}") } }
                        })
                    })
                    .collect();
                serde_json::json!({ "items": items }).to_string()
            } else if first_line.contains("/youtube/v3/playlistItems?") {
                playlist_calls_srv.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let pl_param = first_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .split("playlistId=")
                    .nth(1)
                    .unwrap_or("")
                    .split('&')
                    .next()
                    .unwrap_or("");
                let suffix = pl_param.trim_start_matches("UU_GUARD_");
                serde_json::json!({
                    "items": [
                        { "contentDetails": { "videoId": format!("vid_c_{suffix}") } },
                        { "contentDetails": { "videoId": format!("base1_{suffix}") } },
                        { "contentDetails": { "videoId": format!("base2_{suffix}") } }
                    ]
                })
                .to_string()
            } else {
                r#"{"items":[]}"#.to_owned()
            };

            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let agent = build_proxied_agent("none")?;
    let api_base = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&api_base);
    let now_utc = Utc
        .with_ymd_and_hms(2026, 12, 22, 15, 0, 0)
        .single()
        .ok_or("valid timestamp")?;

    let six_seed_pack = NichePack {
        id: PACK_TECH_AI.to_owned(),
        name_en: "Tech, AI & Coding".to_owned(),
        name_zh: "科技 AI 与开源工程".to_owned(),
        icon: "Cpu".to_owned(),
        queries: (0..6).map(|i| format!("seed_{i}")).collect(),
        default_lang: "en".to_owned(),
        default_max_subs: 50_000,
        is_builtin: true,
        sort_order: 20,
        ..NichePack::default()
    };
    let fresh_params = ScanParams::for_pack_with_mode(
        &six_seed_pack,
        RadarMode::FreshBreakout,
        &RadarMode::FreshBreakout.default_filter_spec(),
        "en",
    );
    assert_eq!(fresh_params.search_order, SearchOrder::ViewCount);
    assert_eq!(fresh_params.max_subs, UNLIMITED_MAX_SUBS);

    let mut live_cache = MemoryApiCache::default();
    let (outliers, spends) = run_four_stage_funnel_with_client(
        &client,
        &six_seed_pack,
        &fresh_params,
        now_utc,
        &mut live_cache,
    )?;

    let _ = agent.get(&format!("http://{addr}/__stop__")).call();
    let _ = server.join();

    // Verify Top-45 channel guardrail strictly capped playlistItems.list at 45 calls and total spend to ~650..=700!
    assert_eq!(
        playlist_calls.load(std::sync::atomic::Ordering::Relaxed),
        STAGE4_MAX_BASELINE_CHANNELS
    );
    let total_units: u32 = spends.iter().map(|s| s.units).sum();
    assert!(
        (645..=700).contains(&total_units),
        "expected single unlimited FreshBreakout scan quota in 645..=700 units, got {total_units}"
    );
    assert_eq!(outliers.len(), 45);
    // Lowest 15 VPH channels (`00..14`) were skipped; highest 45 VPH channels (`15..59`) all got verified medians!
    for item in &outliers {
        assert_eq!(item.median_views, 24_000);
        assert!(item.velocity_multiplier >= 60.0);
        let idx: usize = item
            .video_id
            .trim_start_matches("vid_c_")
            .parse()
            .unwrap_or(0);
        assert!(
            idx >= 15,
            "expected tail channel #{idx} (<15) to be excluded by Top-45 high-VPH guardrail"
        );
    }

    Ok(())
}

#[test]
fn step_5_3_disabled_queries_filtering_cache_key_isolation_and_pure_quota_estimator() -> TestResult
{
    use outspike_core::models::{
        QuotaStatus, RadarMode, RadarViewMode, estimate_pack_scan_quota,
        estimate_pack_scan_quota_for_filters,
    };
    use outspike_core::niche_presets::{
        contains_forbidden_emoji, effective_pack_for_mode, find_builtin_pack,
        raw_queries_for_pack_mode, resolve_queries_for_pack_mode,
    };
    use outspike_core::youtube_api::ApiCacheStore as _;

    // 1. Legacy NichePack JSON without `disabled_queries` deserializes cleanly with empty disabled list
    let legacy_json = r#"{
        "id": "user_legacy_ai",
        "name_en": "Legacy AI",
        "name_zh": "旧版 AI",
        "icon": "Cpu",
        "queries": ["seed alpha", "seed beta", "seed gamma"],
        "default_lang": "en",
        "default_max_subs": 50000,
        "is_builtin": false,
        "sort_order": 110
    }"#;
    let mut pack: NichePack = serde_json::from_str(legacy_json)?;
    assert_eq!(pack.disabled_queries.len(), 0);
    assert_eq!(pack.enabled_query_count(), 3);

    // 2. Per-seed enable/pause preserves `pack.queries` without losing original phrases
    assert!(!pack.toggle_query_enabled("  SEED BETA "));
    assert_eq!(
        pack.queries.len(),
        3,
        "pausing a seed must keep original query"
    );
    assert!(pack.is_query_disabled("seed beta"));
    assert_eq!(
        pack.enabled_queries(),
        vec!["seed alpha".to_owned(), "seed gamma".to_owned()]
    );
    assert_eq!(
        raw_queries_for_pack_mode(&pack, RadarMode::Outlier).len(),
        3
    );
    assert_eq!(
        resolve_queries_for_pack_mode(&pack, RadarMode::Outlier),
        vec!["seed alpha".to_owned(), "seed gamma".to_owned()]
    );
    assert_eq!(
        effective_pack_for_mode(&pack, RadarMode::FreshBreakout).queries,
        vec!["seed alpha".to_owned(), "seed gamma".to_owned()]
    );

    // 3. Cache key isolates active seed sets while strictly ignoring disabled queries
    let params_custom =
        ScanParams::for_pack_with_mode(&pack, RadarMode::Outlier, &FilterSpec::default(), "en");
    let key_two_active = params_custom.pack_scan_cache_key(&pack, RadarMode::Outlier, "en");

    let mut pack_with_extra_paused = pack.clone();
    pack_with_extra_paused.queries.push("seed delta".to_owned());
    pack_with_extra_paused.set_query_enabled("seed delta", false);
    let key_with_extra_paused =
        params_custom.pack_scan_cache_key(&pack_with_extra_paused, RadarMode::Outlier, "en");
    assert_eq!(
        key_two_active, key_with_extra_paused,
        "disabled queries must not participate in cache key calculation"
    );

    let mut pack_two_direct = pack.clone();
    pack_two_direct.queries = vec!["seed alpha".to_owned(), "seed gamma".to_owned()];
    pack_two_direct.disabled_queries.clear();
    assert_eq!(
        key_two_active,
        params_custom.pack_scan_cache_key(&pack_two_direct, RadarMode::Outlier, "en")
    );

    assert!(pack.toggle_query_enabled("seed beta"));
    assert_eq!(pack.enabled_query_count(), 3);
    let key_all_three = params_custom.pack_scan_cache_key(&pack, RadarMode::Outlier, "en");
    assert_ne!(
        key_two_active, key_all_three,
        "re-enabling a seed phrase must switch to a distinct scan cache key"
    );

    // 4. 4-stage funnel skips disabled queries completely (0 units spent on paused seeds)
    let now_utc = Utc
        .with_ymd_and_hms(2026, 12, 23, 10, 0, 0)
        .single()
        .ok_or("valid utc")?;
    let mut funnel_pack = pack.clone();
    funnel_pack.set_query_enabled("seed alpha", false);
    funnel_pack.set_query_enabled("seed gamma", false);
    // Only `seed beta` is enabled; `seed alpha` and `seed gamma` are uncached so any call to them would fail offline
    let mut mem_cache = MemoryApiCache::default();
    let beta_search_key = build_api_cache_key(
        "search",
        &[
            ("part", "id"),
            ("q", "seed beta"),
            ("type", "video"),
            ("videoDuration", "medium"),
            ("relevanceLanguage", "en"),
            ("publishedAfter", "2026-09-24T00:00:00Z"),
            ("maxResults", "50"),
            ("order", "relevance"),
        ],
    );
    mem_cache.put_cached(&beta_search_key, "search", r#"{"items":[]}"#);
    let agent = build_proxied_agent("none")?;
    let client = YouTubeApiClient::new(&agent, "TEST_OFFLINE_KEY")?
        .with_base_url("http://127.0.0.1:9/youtube/v3");
    let (hits, spends) = run_four_stage_funnel_with_client(
        &client,
        &funnel_pack,
        &params_custom,
        now_utc,
        &mut mem_cache,
    )?;
    assert_eq!(hits.len(), 0);
    assert_eq!(spends.len(), 0);

    // 5. Pure scan quota estimator covers Fresh Top-45 guardrail (~660), include_long, Outlier low-sub, paused seeds, and 0-unit cache hit
    let tech_pack = find_builtin_pack(PACK_TECH_AI).ok_or("tech_ai builtin")?;
    let quota = QuotaStatus {
        pt_date: "2026-12-22".to_owned(),
        used_units: 660,
        daily_limit: 10_000,
        seconds_until_reset: 18_000,
    };

    let fresh_filters = RadarMode::FreshBreakout.default_filter_spec();
    let est_fresh = estimate_pack_scan_quota_for_filters(
        &tech_pack,
        RadarMode::FreshBreakout,
        &fresh_filters,
        "en",
        false,
        &quota,
    );
    assert_eq!(est_fresh.total_seed_count, 6);
    assert_eq!(est_fresh.enabled_seed_count, 6);
    assert_eq!(est_fresh.duration_buckets, 1);
    assert!(est_fresh.top45_guardrail_active);
    assert_eq!(est_fresh.estimated_baseline_channels, 45);
    assert_eq!(est_fresh.search_units, 600);
    assert_eq!(est_fresh.estimated_units, 660);
    assert_eq!(est_fresh.remaining_before, 9_340);
    assert_eq!(est_fresh.projected_remaining_after, 8_680);
    assert!(!est_fresh.exceeds_remaining_quota);
    assert_eq!(est_fresh.format_compact_cost(Locale::ZhCn), "~660 点");
    assert_eq!(
        est_fresh.format_with_remaining(Locale::ZhCn),
        "~660 点 · 剩余 9,340 点"
    );

    let mut fresh_long_filters = fresh_filters.clone();
    fresh_long_filters.include_long = true;
    let est_fresh_long = estimate_pack_scan_quota_for_filters(
        &tech_pack,
        RadarMode::FreshBreakout,
        &fresh_long_filters,
        "en",
        false,
        &quota,
    );
    assert_eq!(est_fresh_long.duration_buckets, 2);
    assert_eq!(est_fresh_long.search_calls, 12);
    assert_eq!(est_fresh_long.search_units, 1_200);
    assert_eq!(
        est_fresh_long.estimated_baseline_channels, 45,
        "Top-45 guardrail must still cap baseline channels at 45 when include_long is enabled"
    );
    assert!(est_fresh_long.estimated_units > est_fresh.estimated_units);

    let est_cached = estimate_pack_scan_quota_for_filters(
        &tech_pack,
        RadarMode::FreshBreakout,
        &fresh_filters,
        "en",
        true,
        &quota,
    );
    assert!(est_cached.cache_hit);
    assert_eq!(est_cached.estimated_units, 0);
    assert_eq!(est_cached.format_compact_cost(Locale::ZhCn), "0 点缓存命中");
    assert_eq!(
        est_cached.format_compact_cost(Locale::En),
        "0 units (cache hit)"
    );

    let outlier_filters = RadarMode::Outlier.default_filter_spec();
    let est_outlier_full = estimate_pack_scan_quota_for_filters(
        &tech_pack,
        RadarMode::Outlier,
        &outlier_filters,
        "en",
        false,
        &quota,
    );
    assert!(!est_outlier_full.top45_guardrail_active);
    assert!(est_outlier_full.estimated_units < est_fresh.estimated_units);

    let mut half_paused_pack = tech_pack.clone();
    for q in tech_pack.queries.iter().take(3) {
        half_paused_pack.set_query_enabled(q, false);
    }
    let est_half = estimate_pack_scan_quota_for_filters(
        &half_paused_pack,
        RadarMode::Outlier,
        &outlier_filters,
        "en",
        false,
        &quota,
    );
    assert_eq!(est_half.enabled_seed_count, 3);
    assert_eq!(est_half.search_units, 300);
    assert!(est_half.estimated_units < est_outlier_full.estimated_units);

    let low_quota = QuotaStatus {
        pt_date: "2026-12-22".to_owned(),
        used_units: 9_600,
        daily_limit: 10_000,
        seconds_until_reset: 3_600,
    };
    let est_exceeds = estimate_pack_scan_quota(
        &tech_pack,
        RadarMode::FreshBreakout,
        &ScanParams::for_pack_with_mode(&tech_pack, RadarMode::FreshBreakout, &fresh_filters, "en"),
        false,
        &low_quota,
    );
    assert!(est_exceeds.exceeds_remaining_quota);

    for locale in [Locale::En, Locale::ZhCn] {
        for mode_view in RadarViewMode::ALL {
            assert!(!contains_forbidden_emoji(mode_view.label(locale)));
        }
        for est in [&est_fresh, &est_cached, &est_half, &est_exceeds] {
            assert!(!contains_forbidden_emoji(&est.format_compact_cost(locale)));
            assert!(!contains_forbidden_emoji(
                &est.format_with_remaining(locale)
            ));
            assert!(!contains_forbidden_emoji(
                &est.format_tooltip_breakdown(locale)
            ));
        }
    }

    // 6. V1 explicit dual-track `fresh_queries`, `disabled_fresh_queries`, `is_pinned` defaults & cache key invalidation
    let builtins = outspike_core::niche_presets::builtin_niche_packs();
    let pinned_ids: Vec<String> = builtins
        .iter()
        .filter(|p| p.is_pinned)
        .map(|p| p.id.clone())
        .collect();
    assert_eq!(
        pinned_ids,
        vec![
            "indie_saas".to_owned(),
            "tech_ai".to_owned(),
            "biz_finance".to_owned(),
        ]
    );
    for tpl in outspike_core::niche_presets::starter_niche_templates() {
        assert_eq!(tpl.queries.len(), 5);
        assert_eq!(tpl.fresh_queries.len(), 5);
        assert!(tpl.is_pinned);
    }

    let mut dual_custom = NichePack {
        id: "user_dual_track".to_owned(),
        name_en: "Dual Track".to_owned(),
        name_zh: "双轨赛道".to_owned(),
        icon: "Rocket".to_owned(),
        queries: vec![
            "how this app makes month".to_owned(),
            "solo founder saas teardown".to_owned(),
        ],
        fresh_queries: vec![
            "micro saas".to_owned(),
            "indie app".to_owned(),
            "cursor ai".to_owned(),
        ],
        default_lang: "en".to_owned(),
        default_max_subs: 50_000,
        is_pinned: true,
        sort_order: 115,
        ..NichePack::default()
    };
    assert!(!dual_custom.toggle_fresh_query_enabled("INDIE APP"));
    assert_eq!(
        resolve_queries_for_pack_mode(&dual_custom, RadarMode::Outlier),
        vec![
            "how this app makes month".to_owned(),
            "solo founder saas teardown".to_owned()
        ]
    );
    assert_eq!(
        resolve_queries_for_pack_mode(&dual_custom, RadarMode::FreshBreakout),
        vec!["micro saas".to_owned(), "cursor ai".to_owned()]
    );

    // Built-in pack cache key stays legacy `"tech_ai"` when unmodified, and invalidates immediately if Outlier or Fresh seeds are customized
    let default_tech_params =
        ScanParams::for_pack_with_mode(&tech_pack, RadarMode::Outlier, &outlier_filters, "en");
    assert_eq!(
        default_tech_params.pack_scan_cache_key(&tech_pack, RadarMode::Outlier, "en"),
        "tech_ai"
    );
    let mut customized_tech = tech_pack.clone();
    customized_tech.queries[0] = "why rust engineers are switching to gpui".to_owned();
    let customized_key =
        default_tech_params.pack_scan_cache_key(&customized_tech, RadarMode::Outlier, "en");
    assert_ne!(customized_key, "tech_ai");
    assert!(customized_key.contains(":q_"));

    Ok(())
}
