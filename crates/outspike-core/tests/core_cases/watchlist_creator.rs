//! Domain tests for Watchlist Atom RSS XML parsing, 0-quota RSS fast scan,
//! 50-upload deep refresh & batch channel resolution, curated 80-channel seed catalog, and SNR health diagnostics.

use crate::{TestResult, sample_outlier};
use chrono::Utc;
use outspike_core::{
    i18n::Locale,
    models::ContentStyle,
    youtube_api::{MemoryApiCache, YouTubeApiClient, build_proxied_agent},
};
use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
};

#[test]
fn channel_rss_xml_parser_handles_entities_cdata_and_deduplication() {
    use outspike_core::youtube_api::parse_channel_rss_xml;

    let sample_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom">
  <title>AI Builder Channel</title>
  <entry>
    <id>yt:video:vidFresh001</id>
    <yt:videoId>vidFresh001</yt:videoId>
    <yt:channelId>UC_AI_BUILDER_0000000001</yt:channelId>
    <title>Claude &amp; Rust: It&#39;s &quot;10x&quot; Faster</title>
    <published>2026-12-22T06:00:00+00:00</published>
  </entry>
  <entry>
    <id>yt:video:vidFresh001</id>
    <yt:videoId>vidFresh001</yt:videoId>
    <yt:channelId>UC_AI_BUILDER_0000000001</yt:channelId>
    <title>Duplicate Entry Ignored</title>
    <published>2026-12-22T06:00:00+00:00</published>
  </entry>
  <entry>
    <id>yt:video:vidClip0002</id>
    <title><![CDATA[2-Min Launch Demo <Live>]]></title>
    <published>2026-12-22T09:00:00Z</published>
  </entry>
</feed>"#;

    let parsed = parse_channel_rss_xml(sample_xml, "UC_FALLBACK_000000000001");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].video_id, "vidFresh001");
    assert_eq!(parsed[0].channel_id, "UC_AI_BUILDER_0000000001");
    assert_eq!(parsed[0].title, "Claude & Rust: It's \"10x\" Faster");
    assert_eq!(parsed[0].published_at, "2026-12-22T06:00:00+00:00");

    assert_eq!(parsed[1].video_id, "vidClip0002");
    assert_eq!(parsed[1].channel_id, "UC_FALLBACK_000000000001");
    assert_eq!(parsed[1].title, "2-Min Launch Demo <Live>");
}

#[test]
fn watchlist_rss_fast_scan_merges_videos_degrades_429_timeout_and_respects_duration_modes()
-> TestResult {
    use outspike_core::models::{WatchedChannel, WatchlistDurationMode};
    use outspike_core::youtube_api::fast_scan_watchlist_rss_with_client;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    let rss_good = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom">
  <title>AI Radar</title>
  <entry>
    <yt:videoId>vidLongform</yt:videoId>
    <yt:channelId>UC_RSS_GOOD_000000000001</yt:channelId>
    <title>Building Local Agents in Rust</title>
    <published>2026-12-22T00:00:00Z</published>
  </entry>
  <entry>
    <yt:videoId>vidClip090s</yt:videoId>
    <yt:channelId>UC_RSS_GOOD_000000000001</yt:channelId>
    <title>90-Second Model Release Demo</title>
    <published>2026-12-22T06:00:00Z</published>
  </entry>
  <entry>
    <yt:videoId>vidShort30s</yt:videoId>
    <yt:channelId>UC_RSS_GOOD_000000000001</yt:channelId>
    <title>Quick Trick #shorts</title>
    <published>2026-12-22T08:00:00Z</published>
  </entry>
  <entry>
    <yt:videoId>vidStale10d</yt:videoId>
    <yt:channelId>UC_RSS_GOOD_000000000001</yt:channelId>
    <title>Old Video Outside 24h Window</title>
    <published>2026-12-10T10:00:00Z</published>
  </entry>
</feed>"#
        .to_owned();

    let videos_body = r#"{"items":[
        {"id":"vidLongform","snippet":{"publishedAt":"2026-12-22T00:00:00Z","channelId":"UC_RSS_GOOD_000000000001","title":"Building Local Agents in Rust","description":"","channelTitle":"AI Radar"},"contentDetails":{"duration":"PT14M10S"},"statistics":{"viewCount":"48000","likeCount":"2400","commentCount":"180"}},
        {"id":"vidClip090s","snippet":{"publishedAt":"2026-12-22T06:00:00Z","channelId":"UC_RSS_GOOD_000000000001","title":"90-Second Model Release Demo","description":"","channelTitle":"AI Radar"},"contentDetails":{"duration":"PT1M30S"},"statistics":{"viewCount":"36000","likeCount":"1800","commentCount":"95"}},
        {"id":"vidShort30s","snippet":{"publishedAt":"2026-12-22T08:00:00Z","channelId":"UC_RSS_GOOD_000000000001","title":"Quick Trick #shorts","description":"","channelTitle":"AI Radar"},"contentDetails":{"duration":"PT30S"},"statistics":{"viewCount":"24000","likeCount":"1200","commentCount":"40"}}
    ]}"#
    .to_owned();

    let videos_calls = Arc::new(AtomicUsize::new(0));
    let saw_stale_id = Arc::new(AtomicUsize::new(0));
    let videos_calls_srv = Arc::clone(&videos_calls);
    let saw_stale_srv = Arc::clone(&saw_stale_id);

    // 3 runs x (4 RSS probes + 1 videos.list) = 15 HTTP requests
    let server = std::thread::spawn(move || {
        let mut workers = Vec::new();
        for _ in 0..15 {
            if let Ok((mut stream, _)) = listener.accept() {
                let rss_good = rss_good.clone();
                let videos_body = videos_body.clone();
                let videos_calls_srv = Arc::clone(&videos_calls_srv);
                let saw_stale_srv = Arc::clone(&saw_stale_srv);
                workers.push(std::thread::spawn(move || {
                    let mut buf = [0_u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");

                    if first_line.contains("UC_RSS_SLOW_000000000004") {
                        std::thread::sleep(Duration::from_millis(650));
                        return;
                    }

                    let (status_line, content_type, body) = if first_line
                        .contains("UC_RSS_GOOD_000000000001")
                    {
                        ("200 OK", "application/atom+xml", rss_good)
                    } else if first_line.contains("UC_RSS_429__000000000002") {
                        (
                            "429 Too Many Requests",
                            "text/plain",
                            "rate limited".to_owned(),
                        )
                    } else if first_line.contains("UC_RSS_503__000000000003") {
                        (
                            "503 Service Unavailable",
                            "text/plain",
                            "upstream unavailable".to_owned(),
                        )
                    } else if first_line.contains("/videos?") {
                        videos_calls_srv.fetch_add(1, Ordering::Relaxed);
                        if first_line.contains("vidStale10d") {
                            saw_stale_srv.fetch_add(1, Ordering::Relaxed);
                        }
                        ("200 OK", "application/json", videos_body)
                    } else {
                        ("404 Not Found", "text/plain", "not found".to_owned())
                    };

                    let resp = format!(
                        "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }));
            }
        }
        for handle in workers {
            let _ = handle.join();
        }
    });

    let rss_agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_millis(250)))
        .build()
        .new_agent();
    let api_agent = build_proxied_agent("none")?;
    let api_base = format!("http://{addr}/youtube/v3");
    let rss_base = format!("http://{addr}/feeds/videos.xml");
    let client = YouTubeApiClient::new(&api_agent, "TEST_KEY")?.with_base_url(&api_base);
    let now_utc = chrono::DateTime::parse_from_rfc3339("2026-12-22T12:00:00Z")?.with_timezone(&Utc);

    let watched = vec![
        WatchedChannel {
            channel_id: "UC_RSS_GOOD_000000000001".to_owned(),
            channel_title: "AI Radar".to_owned(),
            channel_handle: "@airadar".to_owned(),
            subs: 20_000,
            median_views: 10_000,
            group_name: "AI & Dev".to_owned(),
            added_at_unix: 1_765_000_000,
        },
        WatchedChannel {
            channel_id: "UC_RSS_429__000000000002".to_owned(),
            channel_title: "Rate Limited Creator".to_owned(),
            channel_handle: "@ratelimited".to_owned(),
            subs: 12_000,
            median_views: 6_000,
            group_name: "AI & Dev".to_owned(),
            added_at_unix: 1_765_000_000,
        },
        WatchedChannel {
            channel_id: "UC_RSS_503__000000000003".to_owned(),
            channel_title: "Flaky Server Creator".to_owned(),
            channel_handle: "@flaky".to_owned(),
            subs: 8_000,
            median_views: 4_000,
            group_name: "AI & Dev".to_owned(),
            added_at_unix: 1_765_000_000,
        },
        WatchedChannel {
            channel_id: "UC_RSS_SLOW_000000000004".to_owned(),
            channel_title: "Timeout Creator".to_owned(),
            channel_handle: "@timeout".to_owned(),
            subs: 9_000,
            median_views: 5_000,
            group_name: "AI & Dev".to_owned(),
            added_at_unix: 1_765_000_000,
        },
    ];

    // Run 1: LongformOnly (>=180s), Today (24h) -> only vidLongform survives, 1 unit spent (RSS = 0 quota)
    let mut cache1 = MemoryApiCache::default();
    let (res_lf, spends_lf) = fast_scan_watchlist_rss_with_client(
        &client,
        &rss_agent,
        &rss_base,
        &watched,
        WatchlistDurationMode::LongformOnly,
        Some(1),
        now_utc,
        &mut cache1,
    )?;
    assert_eq!(res_lf.rss_probed_channels, 1);
    assert_eq!(res_lf.rss_failed_channels.len(), 3);
    assert!(
        res_lf
            .rss_failed_channels
            .iter()
            .any(|f| f.channel_id == "UC_RSS_429__000000000002" && f.error.contains("429"))
    );
    assert!(
        res_lf
            .rss_failed_channels
            .iter()
            .any(|f| f.channel_id == "UC_RSS_503__000000000003" && f.error.contains("503"))
    );
    assert!(
        res_lf
            .rss_failed_channels
            .iter()
            .any(|f| f.channel_id == "UC_RSS_SLOW_000000000004")
    );
    assert_eq!(spends_lf.iter().map(|s| s.units).sum::<u32>(), 1);
    assert_eq!(spends_lf[0].endpoint, "videos");
    assert_eq!(res_lf.recent_outliers.len(), 1);
    assert_eq!(res_lf.recent_outliers[0].video_id, "vidLongform");
    // 48,000 views / 12h = 4,000 VPH; 48,000 / 10,000 stored median = 4.8x
    assert_eq!(res_lf.recent_outliers[0].views_per_hour, 4_000);
    assert!((res_lf.recent_outliers[0].outlier_multiplier - 4.8).abs() < 0.01);
    assert!(
        res_lf
            .updated_channels
            .iter()
            .all(|c| c.group_name == "AI & Dev")
    );

    // Run 2: IncludeShortClips (>=60s) keeps 90s demo clip (36K / 6h = 6,000 VPH, #1!) + 14m longform, drops 30s #shorts
    let mut cache2 = MemoryApiCache::default();
    let (res_clips, spends_clips) = fast_scan_watchlist_rss_with_client(
        &client,
        &rss_agent,
        &rss_base,
        &watched,
        WatchlistDurationMode::IncludeShortClips,
        Some(1),
        now_utc,
        &mut cache2,
    )?;
    assert_eq!(spends_clips.iter().map(|s| s.units).sum::<u32>(), 1);
    assert_eq!(res_clips.recent_outliers.len(), 2);
    assert_eq!(res_clips.recent_outliers[0].video_id, "vidClip090s");
    assert_eq!(res_clips.recent_outliers[0].views_per_hour, 6_000);
    assert!((res_clips.recent_outliers[0].outlier_multiplier - 3.6).abs() < 0.01);
    assert_eq!(res_clips.recent_outliers[1].video_id, "vidLongform");

    // Run 3: All includes 30s #shorts too (24K / 4h = 6,000 VPH)
    let mut cache3 = MemoryApiCache::default();
    let (res_all, _) = fast_scan_watchlist_rss_with_client(
        &client,
        &rss_agent,
        &rss_base,
        &watched,
        WatchlistDurationMode::All,
        Some(1),
        now_utc,
        &mut cache3,
    )?;
    assert_eq!(res_all.recent_outliers.len(), 3);

    let _ = server.join();
    assert_eq!(videos_calls.load(Ordering::Relaxed), 3);
    assert_eq!(
        saw_stale_id.load(Ordering::Relaxed),
        0,
        "stale >24h RSS entries must be filtered before querying videos.list"
    );
    Ok(())
}

#[test]
fn watchlist_rss_fast_scan_spends_zero_quota_when_no_videos_in_window_and_deep_refresh_uses_50_limit()
-> TestResult {
    use outspike_core::models::{WatchedChannel, WatchlistDurationMode};
    use outspike_core::youtube_api::{
        ChannelLookupRef, fast_scan_watchlist_rss_with_client,
        refresh_watchlist_channels_with_client, resolve_channels_for_watchlist_with_client,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    let stale_rss = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom">
  <title>Quiet Channel</title>
  <entry>
    <yt:videoId>vidOld00001</yt:videoId>
    <yt:channelId>UC_QUIET_CH_000000000001</yt:channelId>
    <title>Old Tutorial</title>
    <published>2026-11-01T10:00:00Z</published>
  </entry>
</feed>"#
        .to_owned();

    let channel_body = r#"{"items":[{"id":"UC_QUIET_CH_000000000001","snippet":{"title":"Quiet Lab","customUrl":"@quietlab","publishedAt":"2025-01-01T00:00:00Z"},"statistics":{"subscriberCount":"14000","hiddenSubscriberCount":false,"videoCount":"60"},"contentDetails":{"relatedPlaylists":{"uploads":"UU_QUIET_CH_000000000001"}}}]}"#.to_owned();
    let playlist_body = r#"{"items":[{"contentDetails":{"videoId":"vidClip90s1"}},{"contentDetails":{"videoId":"vidLong900s"}}]}"#.to_owned();
    let videos_body = r#"{"items":[
        {"id":"vidClip90s1","snippet":{"publishedAt":"2026-12-21T12:00:00Z","channelId":"UC_QUIET_CH_000000000001","title":"90s Product Update","description":"","channelTitle":"Quiet Lab"},"contentDetails":{"duration":"PT1M30S"},"statistics":{"viewCount":"15000","likeCount":"900","commentCount":"40"}},
        {"id":"vidLong900s","snippet":{"publishedAt":"2026-12-20T12:00:00Z","channelId":"UC_QUIET_CH_000000000001","title":"Deep System Walkthrough","description":"","channelTitle":"Quiet Lab"},"contentDetails":{"duration":"PT15M00S"},"statistics":{"viewCount":"22000","likeCount":"1200","commentCount":"80"}}
    ]}"#
    .to_owned();

    let saw_max_results_50 = Arc::new(AtomicUsize::new(0));
    let saw_max_50_srv = Arc::clone(&saw_max_results_50);

    // 1 RSS probe (0 videos.list) + 3 deep refresh calls + 2 batch resolve calls (id + handle) = 6 requests
    let server = std::thread::spawn(move || {
        for _ in 0..6 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");

                let (ct, body) = if first_line.contains("/feeds/videos.xml") {
                    ("application/atom+xml", stale_rss.clone())
                } else if first_line.contains("/playlistItems?") {
                    if first_line.contains("maxResults=50") {
                        saw_max_50_srv.fetch_add(1, Ordering::Relaxed);
                    }
                    ("application/json", playlist_body.clone())
                } else if first_line.contains("/videos?") {
                    ("application/json", videos_body.clone())
                } else if first_line.contains("/channels?") && first_line.contains("missing") {
                    ("application/json", r#"{"items":[]}"#.to_owned())
                } else {
                    ("application/json", channel_body.clone())
                };

                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let agent = build_proxied_agent("none")?;
    let api_base = format!("http://{addr}/youtube/v3");
    let rss_base = format!("http://{addr}/feeds/videos.xml");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&api_base);
    let now_utc = chrono::DateTime::parse_from_rfc3339("2026-12-22T12:00:00Z")?.with_timezone(&Utc);

    let watched = vec![WatchedChannel {
        channel_id: "UC_QUIET_CH_000000000001".to_owned(),
        channel_title: "Quiet Lab".to_owned(),
        channel_handle: "@quietlab".to_owned(),
        subs: 14_000,
        median_views: 8_000,
        group_name: "Indie Apps".to_owned(),
        added_at_unix: 1_765_000_000,
    }];

    // 1. RSS probe finds only stale video -> skips videos.list completely (0 API quota!)
    let mut cache_rss = MemoryApiCache::default();
    let (rss_res, rss_spends) = fast_scan_watchlist_rss_with_client(
        &client,
        &agent,
        &rss_base,
        &watched,
        WatchlistDurationMode::IncludeShortClips,
        Some(1),
        now_utc,
        &mut cache_rss,
    )?;
    assert_eq!(rss_res.rss_probed_channels, 1);
    assert_eq!(rss_res.rss_failed_channels.len(), 0);
    assert_eq!(rss_res.recent_outliers.len(), 0);
    assert!(
        rss_spends.is_empty(),
        "RSS fast scan must spend 0 YouTube API quota when no entries fall in window"
    );

    // 2. Deep refresh requests maxResults=50 (1 unit/ch), preserves group_name, and keeps 90s clip under IncludeShortClips
    let mut cache_deep = MemoryApiCache::default();
    let (deep_res, deep_spends) = refresh_watchlist_channels_with_client(
        &client,
        &watched,
        50,
        WatchlistDurationMode::IncludeShortClips,
        now_utc,
        &mut cache_deep,
    )?;
    assert_eq!(deep_spends.iter().map(|s| s.units).sum::<u32>(), 3);
    assert_eq!(deep_res.updated_channels[0].group_name, "Indie Apps");
    assert_eq!(deep_res.recent_outliers.len(), 2);

    // 3. Batch channel resolver resolves valid UC... IDs and gracefully records missing handles
    let mut cache_batch = MemoryApiCache::default();
    let (resolved, batch_spends) = resolve_channels_for_watchlist_with_client(
        &client,
        &[
            (
                ChannelLookupRef::Id("UC_QUIET_CH_000000000001".to_owned()),
                "Indie Apps".to_owned(),
            ),
            (
                ChannelLookupRef::Handle("@missinghandle".to_owned()),
                "Indie Apps".to_owned(),
            ),
        ],
        now_utc,
        &mut cache_batch,
    )?;
    let _ = server.join();

    assert_eq!(saw_max_results_50.load(Ordering::Relaxed), 1);
    assert_eq!(batch_spends.iter().map(|s| s.units).sum::<u32>(), 2);
    assert_eq!(resolved.resolved.len(), 1);
    assert_eq!(resolved.resolved[0].channel_id, "UC_QUIET_CH_000000000001");
    assert_eq!(resolved.resolved[0].group_name, "Indie Apps");
    assert_eq!(resolved.failed_inputs.len(), 1);
    Ok(())
}

#[test]
fn step_5_2_curated_seed_catalog_parses_all_5_groups_80_channels_and_passes_zero_emoji()
-> TestResult {
    use outspike_core::niche_presets::contains_forbidden_emoji;
    use outspike_core::watchlist::{
        BUILTIN_CURATED_WATCHLIST_JSON, EXPECTED_CURATED_SEED_CHANNEL_COUNT,
        EXPECTED_CURATED_SEED_GROUP_COUNT, builtin_curated_seed_groups, curated_seed_group_names,
        find_curated_seed_group, parse_curated_seed_catalog_json, select_curated_seed_channels,
        total_curated_seed_channel_count,
    };
    use outspike_core::youtube_api::clean_channel_handle;
    use std::collections::HashSet;

    assert!(!contains_forbidden_emoji(BUILTIN_CURATED_WATCHLIST_JSON));
    let parsed_direct = parse_curated_seed_catalog_json(BUILTIN_CURATED_WATCHLIST_JSON)?;
    let groups = builtin_curated_seed_groups();
    assert_eq!(parsed_direct, groups);
    assert_eq!(groups.len(), EXPECTED_CURATED_SEED_GROUP_COUNT);
    assert_eq!(
        total_curated_seed_channel_count(),
        EXPECTED_CURATED_SEED_CHANNEL_COUNT
    );

    let expected_layout = [
        ("ai_agents", "AI & Agents", 18_usize),
        ("cs_systems", "CS & Systems", 16),
        ("indie_app_saas", "Indie App & SaaS", 16),
        ("startups_founders", "Startups & Founders", 15),
        ("business_tech_forensics", "Business & Tech Forensics", 15),
    ];
    assert_eq!(
        curated_seed_group_names(),
        vec![
            "AI & Agents",
            "CS & Systems",
            "Indie App & SaaS",
            "Startups & Founders",
            "Business & Tech Forensics",
        ]
    );

    let mut all_handles_lower = HashSet::new();
    for (grp, (exp_id, exp_name, exp_cnt)) in groups.iter().zip(expected_layout) {
        assert_eq!(grp.id, exp_id);
        assert_eq!(grp.group_name, exp_name);
        assert_eq!(grp.channels.len(), exp_cnt);
        assert!(!contains_forbidden_emoji(&grp.group_name));
        assert!(!contains_forbidden_emoji(grp.subtitle(Locale::En)));
        assert!(!contains_forbidden_emoji(grp.subtitle(Locale::ZhCn)));

        for ch in &grp.channels {
            assert_eq!(ch.group_name, exp_name);
            assert_eq!(
                clean_channel_handle(&ch.handle).as_deref(),
                Some(ch.handle.as_str())
            );
            assert_ne!(ch.title.trim(), "");
            assert!(ch.url.starts_with("https://www.youtube.com/@"));
            assert!(!contains_forbidden_emoji(&ch.handle));
            assert!(!contains_forbidden_emoji(&ch.title));
            assert!(!contains_forbidden_emoji(&ch.url));
            assert!(
                all_handles_lower.insert(ch.handle.to_ascii_lowercase()),
                "duplicate @handle `{}` in curated seed catalog",
                ch.handle
            );
        }
    }
    assert_eq!(all_handles_lower.len(), 80);

    // Group lookup & multi-group selection deduplicate overlapping ID / group_name selectors
    assert!(find_curated_seed_group("AI & Agents").is_some());
    assert!(find_curated_seed_group("indie_app_saas").is_some());
    assert!(find_curated_seed_group("nonexistent").is_none());

    let selected = select_curated_seed_channels(&["ai_agents", "AI & Agents", "Indie App & SaaS"]);
    assert_eq!(selected.len(), 18 + 16);
    assert_eq!(selected[0].group_name, "AI & Agents");
    assert_eq!(selected[18].group_name, "Indie App & SaaS");

    Ok(())
}

#[test]
fn step_5_2_watchlist_channel_health_diagnostics_cover_clean_empty_dormant_shorts_and_low_organic_boundaries()
-> TestResult {
    use chrono::TimeZone as _;
    use outspike_core::creator_lab::{ChannelDnaInput, analyze_channel_dna};
    use outspike_core::models::{ChannelRecentUpload, WatchedChannel};
    use outspike_core::niche_presets::contains_forbidden_emoji;
    use outspike_core::watchlist::{
        ChannelHealthSignal, DORMANT_UPLOAD_THRESHOLD_DAYS, diagnose_watchlist_channel_health,
    };

    let now_utc = Utc
        .with_ymd_and_hms(2026, 12, 22, 12, 0, 0)
        .single()
        .ok_or("valid reference timestamp")?;

    let watched = WatchedChannel {
        channel_id: "UC_HEALTH_TEST_000000001".to_owned(),
        channel_title: "Signal Lab".to_owned(),
        channel_handle: "@signallab".to_owned(),
        subs: 25_000,
        median_views: 18_000,
        group_name: "AI & Agents".to_owned(),
        added_at_unix: 1_765_000_000,
    };

    // 1. Brand-new tracked channel with 0 cached videos -> zero false-positive warnings
    let empty_rep = diagnose_watchlist_channel_health(&watched, &[], None, now_utc);
    assert_eq!(empty_rep.sampled_upload_count, 0);
    assert!(!empty_rep.has_warnings());
    assert!(!empty_rep.is_verified_clean());

    // Helper to build synthetic channel uploads at exact age/duration/engagement
    let make_vid = |id: &str, published_at: &str, dur_sec: u32, views: u64, likes: u64| {
        let mut v = (*sample_outlier(
            id,
            "UC_HEALTH_TEST_000000001",
            views,
            25_000,
            4.0,
            5.0,
            ContentStyle::Teardown,
        ))
        .clone();
        v.channel_handle = "@signallab".to_owned();
        v.published_at = published_at.to_owned();
        v.duration_sec = dur_sec;
        v.likes = likes;
        v.recent_uploads.clear();
        v
    };

    // 2. Healthy active long-form creator (latest 5d ago, >= 180s, ~4% like rate) + 89d boundary check
    let healthy_1 = make_vid("h1", "2026-12-17T12:00:00Z", 640, 40_000, 1_600);
    let healthy_2 = make_vid("h2", "2026-12-01T12:00:00Z", 780, 32_000, 1_280);
    let healthy_3 = make_vid("h3", "2026-11-15T12:00:00Z", 900, 28_000, 1_100);
    let clean_rep = diagnose_watchlist_channel_health(
        &watched,
        &[&healthy_1, &healthy_2, &healthy_3],
        None,
        now_utc,
    );
    assert!(clean_rep.is_verified_clean());
    assert_eq!(clean_rep.days_since_last_upload, Some(5));

    // Exact 90.0d upload is NOT > 90d dormant; 91d IS dormant
    let exact_90d = make_vid("b90", "2026-09-23T12:00:00Z", 600, 25_000, 900);
    let rep_90 = diagnose_watchlist_channel_health(&watched, &[&exact_90d], None, now_utc);
    assert!(!rep_90.has_warnings());
    assert_eq!(DORMANT_UPLOAD_THRESHOLD_DAYS, 90);

    let dormant_120d = make_vid("d120", "2026-08-24T12:00:00Z", 600, 25_000, 950);
    let rep_dormant = diagnose_watchlist_channel_health(&watched, &[&dormant_120d], None, now_utc);
    assert_eq!(
        rep_dormant.signals,
        vec![ChannelHealthSignal::Dormant {
            days_since_last_upload: 120
        }]
    );

    // 3. ShortsHeavy boundaries: 2/2 Shorts (<3 min sample) does NOT fire; 3/5 (60%) DOES fire
    let s1 = make_vid("s1", "2026-12-20T12:00:00Z", 45, 20_000, 900);
    let s2 = make_vid("s2", "2026-12-19T12:00:00Z", 58, 18_000, 800);
    let rep_2_shorts = diagnose_watchlist_channel_health(&watched, &[&s1, &s2], None, now_utc);
    assert!(!rep_2_shorts.has_warnings());

    let mut lf_with_recent_shorts = make_vid("lf1", "2026-12-18T12:00:00Z", 720, 35_000, 1_500);
    lf_with_recent_shorts.recent_uploads = vec![
        ChannelRecentUpload {
            video_id: "rs1".to_owned(),
            title: "Quick AI Tip #shorts".to_owned(),
            views: 15_000,
            duration_sec: 48,
            published_at: "2026-12-21T12:00:00Z".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "rs2".to_owned(),
            title: "60s Demo".to_owned(),
            views: 12_000,
            duration_sec: 60,
            published_at: "2026-12-20T12:00:00Z".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "rs3".to_owned(),
            title: "2m Teaser".to_owned(),
            views: 14_000,
            duration_sec: 120,
            published_at: "2026-12-19T12:00:00Z".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "rlf2".to_owned(),
            title: "Full Deep Dive".to_owned(),
            views: 40_000,
            duration_sec: 900,
            published_at: "2026-12-10T12:00:00Z".to_owned(),
        },
    ];
    let rep_shorts =
        diagnose_watchlist_channel_health(&watched, &[&lf_with_recent_shorts], None, now_utc);
    assert_eq!(
        rep_shorts.signals,
        vec![ChannelHealthSignal::ShortsHeavy {
            shorts_count: 3,
            total_sampled: 5
        }]
    );

    // 4. Hidden public likes (`likes == 0`) are strictly exempt; low organic engagement triggers on paid-ad / thin ratios
    let hidden_likes_1 = make_vid("hl1", "2026-12-20T12:00:00Z", 680, 95_000, 0);
    let hidden_likes_2 = make_vid("hl2", "2026-12-15T12:00:00Z", 710, 80_000, 0);
    let rep_hidden = diagnose_watchlist_channel_health(
        &watched,
        &[&hidden_likes_1, &hidden_likes_2],
        None,
        now_utc,
    );
    assert!(!rep_hidden.has_warnings());

    let thin_1 = make_vid("th1", "2026-12-20T12:00:00Z", 680, 50_000, 120); // 0.24%
    let thin_2 = make_vid("th2", "2026-12-15T12:00:00Z", 720, 40_000, 100); // 0.25%
    let rep_thin = diagnose_watchlist_channel_health(&watched, &[&thin_1, &thin_2], None, now_utc);
    assert_eq!(rep_thin.signals.len(), 1);
    assert_eq!(rep_thin.signals[0].code(), "low_organic");

    // 5. DNA cleaning report integration + Zero-Emoji verification on all bilingual badges & tooltips
    let dna = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_HEALTH_TEST_000000001".to_owned(),
            channel_handle: "@signallab".to_owned(),
            channel_title: "Signal Lab".to_owned(),
            channel_url: "https://www.youtube.com/@signallab".to_owned(),
            channel_published_at: Some("2025-01-10".to_owned()),
            subs: 25_000,
            video_count: 30,
            is_self_channel: false,
            raw_uploads: vec![
                make_vid("old_s1", "2026-06-01T12:00:00Z", 40, 20_000, 500),
                make_vid("old_s2", "2026-05-20T12:00:00Z", 50, 20_000, 500),
                make_vid("old_s3", "2026-05-10T12:00:00Z", 55, 20_000, 500),
                make_vid("old_ad1", "2026-05-01T12:00:00Z", 600, 60_000, 30),
                make_vid("old_ad2", "2026-04-15T12:00:00Z", 620, 70_000, 35),
            ],
        },
        now_utc,
    );
    let rep_multi = diagnose_watchlist_channel_health(
        &watched,
        &[&make_vid("old_lf", "2026-06-10T12:00:00Z", 640, 30_000, 40)],
        Some(&dna),
        now_utc,
    );
    assert_eq!(rep_multi.signals.len(), 3);
    for locale in [Locale::En, Locale::ZhCn] {
        for sig in &rep_multi.signals {
            let badge = sig.badge_label(locale);
            let tip = sig.tooltip_detail(locale);
            assert!(!badge.is_empty() && !contains_forbidden_emoji(&badge));
            assert!(!tip.is_empty() && !contains_forbidden_emoji(&tip));
        }
        let combined = rep_multi.combined_tooltip(locale).unwrap_or_default();
        assert!(!combined.is_empty() && !contains_forbidden_emoji(&combined));
    }

    Ok(())
}

#[test]
fn rss_24h_fast_scan_never_poisons_zero_median_seed_channels_and_preserves_cdata_entities()
-> TestResult {
    use outspike_core::{
        models::{WatchedChannel, WatchlistDurationMode},
        youtube_api::{
            MemoryApiCache, YouTubeApiClient, build_proxied_agent,
            fast_scan_watchlist_rss_with_client, parse_channel_rss_xml,
        },
    };
    use std::{
        io::{Read as _, Write as _},
        net::TcpListener,
    };

    let tricky_rss = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns:media="http://search.yahoo.com/mrss/">
  <entry>
    <yt:videoId>bad,id</yt:videoId>
    <title>Injected comma ID</title>
  </entry>
  <entry>
    <yt:videoId>-Y7_valid01</yt:videoId>
    <yt:channelId>UC_SEED_01</yt:channelId>
    <title><![CDATA[Rust &amp; GPUI Guide]]></title>
    <published>2026-12-22T10:00:00+00:00</published>
    <media:group><media:description><![CDATA[Example tag </entry> inside CDATA]]></media:description></media:group>
  </entry>
</feed>"#;
    let parsed = parse_channel_rss_xml(tricky_rss, "UC_SEED_01");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].video_id, "-Y7_valid01");
    assert_eq!(parsed[0].title, "Rust &amp; GPUI Guide");

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let now_rfc = Utc::now().to_rfc3339();
    let rss_body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><feed xmlns:yt="http://www.youtube.com/xml/schemas/2015"><entry><yt:videoId>vid_fresh_1h</yt:videoId><yt:channelId>UC_SEED_01</yt:channelId><title>Fresh Launch</title><published>{now_rfc}</published></entry></feed>"#
    );
    let videos_body = format!(
        r#"{{"items":[{{"id":"vid_fresh_1h","snippet":{{"publishedAt":"{now_rfc}","channelId":"UC_SEED_01","title":"Fresh Launch","channelTitle":"Seed Lab"}},"contentDetails":{{"duration":"PT10M"}},"statistics":{{"viewCount":"1800","likeCount":"120","commentCount":"15"}}}}]}}"#
    );

    let server = std::thread::spawn(move || {
        for idx in 0..2 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let (ctype, body) = if idx == 0 {
                    ("application/atom+xml", rss_body.as_str())
                } else {
                    ("application/json", videos_body.as_str())
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let agent = build_proxied_agent("none")?;
    let base_url = format!("http://{addr}/youtube/v3");
    let rss_url = format!("http://{addr}/feeds/videos.xml");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&base_url);
    let mut cache = MemoryApiCache::default();
    let seed = WatchedChannel {
        channel_id: "UC_SEED_01".to_owned(),
        channel_title: "Seed Lab".to_owned(),
        channel_handle: "@seedlab".to_owned(),
        subs: 40_000,
        median_views: 0,
        group_name: "AI & Agents".to_owned(),
        added_at_unix: 1_766_000_000,
    };
    let (res, _) = fast_scan_watchlist_rss_with_client(
        &client,
        &agent,
        &rss_url,
        &[seed],
        WatchlistDurationMode::LongformOnly,
        Some(1),
        Utc::now(),
        &mut cache,
    )?;
    let _ = server.join();
    assert_eq!(res.recent_outliers.len(), 1);
    assert_eq!(
        res.updated_channels[0].median_views, 0,
        "1-day RSS sample must not permanently overwrite a seed channel's stored median_views"
    );
    Ok(())
}
