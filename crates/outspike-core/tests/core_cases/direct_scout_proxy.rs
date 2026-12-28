//! Domain tests for OS proxy parsers (`scutil`, WinINET), 50-video HTTP batching,
//! Quick Search URL/`@handle` target routing, direct single-video/channel scout, and Creator Lab DNA fetch.

use crate::TestResult;
use chrono::Utc;
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD, os_credential_vault_name},
    transcript::{resolve_effective_yt_dlp_proxy_arg, resolve_yt_dlp_proxy_arg},
    youtube_api::redact_proxy_credentials_in_text,
    youtube_api::{
        MemoryApiCache, YouTubeApiClient, build_proxied_agent, parse_scutil_proxy_output,
        parse_windows_reg_proxy_output, parse_wininet_proxy_server, resolve_proxy_setting,
    },
};
use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
};

#[test]
fn scutil_proxy_parser_handles_https_http_and_socks() {
    let https_out = "
<dictionary> {
  HTTPEnable : 1
  HTTPPort : 7897
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7897
  HTTPSProxy : 127.0.0.1
}
";
    assert_eq!(
        parse_scutil_proxy_output(https_out).as_deref(),
        Some("http://127.0.0.1:7897")
    );

    let socks_only = "
<dictionary> {
  HTTPEnable : 0
  SOCKSEnable : 1
  SOCKSPort : 1080
  SOCKSProxy : 127.0.0.1
}
";
    assert_eq!(
        parse_scutil_proxy_output(socks_only).as_deref(),
        Some("socks5h://127.0.0.1:1080")
    );

    assert!(parse_scutil_proxy_output("<dictionary> { HTTPEnable : 0 }").is_none());
}

#[test]
fn windows_wininet_proxy_parser_handles_all_registry_formats_and_edge_cases() -> TestResult {
    // 1. ProxyEnable = 0x0 -> disabled even when ProxyServer is populated
    let disabled_reg = "\
HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings
    ProxyEnable    REG_DWORD    0x0
    ProxyServer    REG_SZ    127.0.0.1:7897
";
    assert_eq!(parse_windows_reg_proxy_output(disabled_reg), None);

    // 2. ProxyEnable = 0x00000001 + bare host:port -> http://127.0.0.1:7897
    let hex_padded_reg = "\
HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings
    ProxyEnable    REG_DWORD    0x00000001
    ProxyServer    REG_SZ    127.0.0.1:7897
";
    assert_eq!(
        parse_windows_reg_proxy_output(hex_padded_reg).as_deref(),
        Some("http://127.0.0.1:7897")
    );

    // 3. Decimal ProxyEnable = 1 + explicit scheme preserved verbatim
    let decimal_explicit_reg = "\
    ProxyEnable    REG_DWORD    1
    ProxyServer    REG_SZ    socks5h://127.0.0.1:10808
";
    assert_eq!(
        parse_windows_reg_proxy_output(decimal_explicit_reg).as_deref(),
        Some("socks5h://127.0.0.1:10808")
    );

    // 4. Multi-protocol precedence: https= > http= > socks=
    assert_eq!(
        parse_wininet_proxy_server("http=127.0.0.1:7897;https=127.0.0.1:7898;socks=127.0.0.1:7899")
            .as_deref(),
        Some("http://127.0.0.1:7898")
    );

    // 5. Anti-double-scheme: values already carrying `://` must never be prefixed twice
    assert_eq!(
        parse_wininet_proxy_server(
            "http=http://127.0.0.1:7897;https=http://127.0.0.1:8888;socks=socks5://127.0.0.1:7899"
        )
        .as_deref(),
        Some("http://127.0.0.1:8888")
    );
    assert_eq!(
        parse_wininet_proxy_server("socks=socks5://127.0.0.1:7898").as_deref(),
        Some("socks5h://127.0.0.1:7898")
    );

    // 6. Bare socks= fallback normalizes to socks5h:// (remote DNS resolution)
    assert_eq!(
        parse_wininet_proxy_server("ftp=127.0.0.1:2121;socks=127.0.0.1:1080").as_deref(),
        Some("socks5h://127.0.0.1:1080")
    );

    // 7. Non-UTF-8 lossy replacement characters in sibling keys & extra whitespace tolerated
    let lossy_reg = "\
HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings
    User Agent    REG_SZ    Mozilla/5.0 (\u{FFFD}\u{FFFD}\u{FFFD})
    ProxyOverride    REG_SZ    localhost;127.*;<local>
    ProxyEnable    REG_DWORD    0X1
    ProxyServer    REG_EXPAND_SZ       http=127.0.0.1:7890 ; ftp=127.0.0.1:21
";
    assert_eq!(
        parse_windows_reg_proxy_output(lossy_reg).as_deref(),
        Some("http://127.0.0.1:7890")
    );

    // 8. Blank ProxyServer or missing ProxyEnable returns None
    assert_eq!(parse_wininet_proxy_server("   "), None);
    assert_eq!(
        parse_windows_reg_proxy_output("    ProxyServer    REG_SZ    127.0.0.1:7897\n"),
        None
    );
    assert_eq!(
        parse_windows_reg_proxy_output(
            "    ProxyEnable    REG_DWORD    0x1\n    ProxyServer    REG_SZ       \n"
        ),
        None
    );

    // 9. resolve_proxy_setting forced direct & explicit proxy + yt-dlp proxy argument semantics
    let (direct_proxy, direct_source) = resolve_proxy_setting("NONE")?;
    assert!(direct_proxy.is_none());
    assert_eq!(direct_source, "direct (forced)");

    assert_eq!(resolve_yt_dlp_proxy_arg("none"), Some(""));
    assert_eq!(resolve_yt_dlp_proxy_arg("  NONE  "), Some(""));
    assert_eq!(
        resolve_yt_dlp_proxy_arg(" http://127.0.0.1:7897 "),
        Some("http://127.0.0.1:7897")
    );
    assert_eq!(resolve_yt_dlp_proxy_arg(""), None);
    assert_eq!(resolve_yt_dlp_proxy_arg("   "), None);
    assert_eq!(
        resolve_effective_yt_dlp_proxy_arg("none").ok(),
        Some(Some(String::new()))
    );
    assert_eq!(
        resolve_effective_yt_dlp_proxy_arg(" socks5://127.0.0.1:1080 ").ok(),
        Some(Some("socks5h://127.0.0.1:1080".to_owned()))
    );
    assert_eq!(
        redact_proxy_credentials_in_text(
            "ERROR: proxy 'socks5h://alice:s3cr3t@127.0.0.1:1080' refused connection"
        ),
        "ERROR: proxy 'socks5h://[REDACTED]@127.0.0.1:1080' refused connection"
    );

    // 10. Cross-platform modifier, 5-locale BCP-47 negotiation, built-in packs, & vault helpers
    let expected_mod = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    assert_eq!(PRIMARY_MOD, expected_mod);
    for loc in Locale::ALL {
        assert!(
            outspike_core::i18n::tr::workspace::search_placeholder(loc, PRIMARY_MOD)
                .contains(&format!("({expected_mod}+K)"))
        );
        assert_ne!(os_credential_vault_name(loc), "");
    }

    assert_eq!(Locale::negotiate_bcp47("en-US"), Some(Locale::En));
    assert_eq!(Locale::negotiate_bcp47("zh-CN"), Some(Locale::ZhCn));
    assert_eq!(Locale::negotiate_bcp47("zh-Hans-HK"), Some(Locale::ZhCn));
    assert_eq!(Locale::negotiate_bcp47("zh_CN.UTF-8"), Some(Locale::ZhCn));
    assert_eq!(Locale::negotiate_bcp47("zh-TW"), Some(Locale::ZhTw));
    assert_eq!(Locale::negotiate_bcp47("zh-HK"), Some(Locale::ZhTw));
    assert_eq!(Locale::negotiate_bcp47("zh-Hant"), Some(Locale::ZhTw));
    assert_eq!(Locale::negotiate_bcp47("zh_TW.UTF-8"), Some(Locale::ZhTw));
    assert_eq!(Locale::negotiate_bcp47("ja-JP"), Some(Locale::Ja));
    assert_eq!(Locale::negotiate_bcp47("ko_KR.UTF-8"), Some(Locale::Ko));
    assert_eq!(Locale::negotiate_bcp47("fr-FR"), None);

    for pack in outspike_core::niche_presets::builtin_niche_packs() {
        for loc in Locale::ALL {
            assert_ne!(pack.display_name(loc), "");
        }
        assert_ne!(pack.display_name(Locale::Ja), pack.display_name(Locale::En));
        assert_ne!(pack.display_name(Locale::Ko), pack.display_name(Locale::En));
    }
    Ok(())
}

#[test]
fn videos_batching_50_and_hot_comments_top20_work_over_http() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    // Serve 3 sequential HTTP responses: batch 1 (50 videos), batch 2 (5 videos), and 1 commentThreads call
    let server = std::thread::spawn(move || {
        for call_idx in 0..3 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let body = if call_idx < 2 {
                    format!(
                        r#"{{"items":[{{"id":"v_{call_idx}","snippet":{{"title":"Batch Video {call_idx}","channelId":"UC_B"}}}}]}}"#
                    )
                } else {
                    r#"{"items":[{"id":"th_1","snippet":{"totalReplyCount":7,"topLevelComment":{"id":"cm_1","snippet":{"authorDisplayName":"FounderTom","textOriginal":"Best SaaS teardown on YouTube.","likeCount":640,"publishedAt":"2026-12-12T09:00:00Z"}}}}]}"#.to_owned()
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let agent = build_proxied_agent("none")?;
    let base_url = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&base_url);
    let mut cache = MemoryApiCache::default();

    // 55 IDs -> automatically chunked into 50 + 5 = 2 API calls (2 quota units)
    let ids: Vec<String> = (0..55).map(|i| format!("vid_{i:02}")).collect();
    let (videos, video_spends) = client.videos_list(&ids, &mut cache)?;
    assert_eq!(videos.len(), 2);
    assert_eq!(video_spends.len(), 2);
    assert_eq!(video_spends.iter().map(|s| s.units).sum::<u32>(), 2);

    // Hot comments call -> 1 quota unit
    let (comments, comment_spend) = client.comment_threads_list("vid_00", 20, &mut cache)?;
    let _ = server.join();

    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, "FounderTom");
    assert_eq!(comments[0].like_count, 640);
    assert_eq!(comments[0].reply_count, 7);
    assert_eq!(comment_spend.ok_or("comment spend")?.units, 1);
    Ok(())
}

#[test]
fn parse_quick_search_target_classifies_urls_handles_ids_and_preserves_dictionary_words() {
    use outspike_core::youtube_api::{QuickSearchTarget, parse_quick_search_target};

    assert_eq!(parse_quick_search_target("   "), None);

    // Video URLs and bare 11-char IDs
    assert_eq!(
        parse_quick_search_target("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s"),
        Some(QuickSearchTarget::VideoId("dQw4w9WgXcQ".to_owned()))
    );
    assert_eq!(
        parse_quick_search_target("https://youtu.be/9bZkp7q19f0?si=abc123"),
        Some(QuickSearchTarget::VideoId("9bZkp7q19f0".to_owned()))
    );
    assert_eq!(
        parse_quick_search_target("https://m.youtube.com/shorts/jNQXAC9IVRw"),
        Some(QuickSearchTarget::VideoId("jNQXAC9IVRw".to_owned()))
    );
    assert_eq!(
        parse_quick_search_target("youtube.com/live/AbCdEf_12-3"),
        Some(QuickSearchTarget::VideoId("AbCdEf_12-3".to_owned()))
    );
    assert_eq!(
        parse_quick_search_target("dQw4w9WgXcQ"),
        Some(QuickSearchTarget::VideoId("dQw4w9WgXcQ".to_owned()))
    );

    // 11-letter dictionary words must remain normal keyword searches
    for word in ["programming", "Documentary", "DOCUMENTARY", "filmmaking!"] {
        assert_eq!(
            parse_quick_search_target(word),
            Some(QuickSearchTarget::Keyword(word.to_owned())),
            "dictionary word '{word}' must not be misclassified as a video ID"
        );
    }

    // Channel handles and UC... IDs
    assert_eq!(
        parse_quick_search_target("https://www.youtube.com/@roughcutpete/videos"),
        Some(QuickSearchTarget::ChannelHandle("@roughcutpete".to_owned()))
    );
    assert_eq!(
        parse_quick_search_target("@IndieDev_01"),
        Some(QuickSearchTarget::ChannelHandle("@IndieDev_01".to_owned()))
    );
    assert_eq!(
        parse_quick_search_target("https://www.youtube.com/channel/UC1234567890abcdefghijkl"),
        Some(QuickSearchTarget::ChannelId(
            "UC1234567890abcdefghijkl".to_owned()
        ))
    );
    assert_eq!(
        parse_quick_search_target("UC1234567890abcdefghijkl"),
        Some(QuickSearchTarget::ChannelId(
            "UC1234567890abcdefghijkl".to_owned()
        ))
    );

    // Normal keyword phrases
    assert_eq!(
        parse_quick_search_target("boring app makes month"),
        Some(QuickSearchTarget::Keyword(
            "boring app makes month".to_owned()
        ))
    );
}

#[test]
fn direct_single_video_inspect_and_channel_handle_scout_work_over_http() -> TestResult {
    use outspike_core::forensics::parse_description_chapters;
    use outspike_core::youtube_api::{
        ChannelLookupRef, inspect_single_video_with_client, scout_channel_uploads_with_client,
    };

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    // Build a >400-char intro followed by official chapters to verify the 5,000-char description fix.
    let long_intro = "Detailed creator teardown intro text. ".repeat(14);
    let rich_desc =
        format!("{long_intro}\\n0:00 Hook & Context\\n02:10 Core Breakdown\\n07:30 Closing Lesson");

    let server = std::thread::spawn(move || {
        // 4 calls for inspect_single_video + 3 calls for scout_channel_uploads = 7 HTTP calls
        for _ in 0..7 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");

                let body = if first_line.contains("/videos?")
                    && first_line.contains("id=dQw4w9WgXcQ")
                    && !first_line.contains("sib_big_001")
                {
                    format!(
                        r#"{{"items":[{{"id":"dQw4w9WgXcQ","snippet":{{"publishedAt":"2026-12-01T10:00:00Z","channelId":"UC_BIG_001","title":"Big Creator Deep Dive","description":"{rich_desc}","channelTitle":"Big Creator"}},"contentDetails":{{"duration":"PT14M10S"}},"statistics":{{"viewCount":"420000","likeCount":"21000","commentCount":"890"}}}}]}}"#
                    )
                } else if first_line.contains("/channels?") {
                    r#"{"items":[{"id":"UC_BIG_001","snippet":{"title":"Big Creator","customUrl":"@bigcreator"},"statistics":{"subscriberCount":"250000","hiddenSubscriberCount":false,"videoCount":"120"},"contentDetails":{"relatedPlaylists":{"uploads":"UU_BIG_001"}}}]}"#.to_owned()
                } else if first_line.contains("/playlistItems?") {
                    r#"{"items":[{"contentDetails":{"videoId":"dQw4w9WgXcQ"}},{"contentDetails":{"videoId":"sib_big_001"}},{"contentDetails":{"videoId":"sib_big_002"}}]}"#.to_owned()
                } else if first_line.contains("/videos?") {
                    r#"{"items":[{"id":"dQw4w9WgXcQ","snippet":{"publishedAt":"2026-12-01T10:00:00Z","channelId":"UC_BIG_001","title":"Big Creator Deep Dive","description":"0:00 Hook\n03:00 Payoff","channelTitle":"Big Creator"},"contentDetails":{"duration":"PT14M10S"},"statistics":{"viewCount":"420000","likeCount":"21000","commentCount":"890"}},{"id":"sib_big_001","snippet":{"publishedAt":"2026-11-20T10:00:00Z","channelId":"UC_BIG_001","title":"Normal Upload One","description":"","channelTitle":"Big Creator"},"contentDetails":{"duration":"PT11M00S"},"statistics":{"viewCount":"100000","likeCount":"4500","commentCount":"210"}},{"id":"sib_big_002","snippet":{"publishedAt":"2026-11-10T10:00:00Z","channelId":"UC_BIG_001","title":"Normal Upload Two","description":"","channelTitle":"Big Creator"},"contentDetails":{"duration":"PT12M30S"},"statistics":{"viewCount":"120000","likeCount":"5000","commentCount":"240"}}]}"#.to_owned()
                } else {
                    r#"{"items":[]}"#.to_owned()
                };

                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let agent = build_proxied_agent("none")?;
    let base_url = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&base_url);
    let now_utc = chrono::DateTime::parse_from_rfc3339("2026-12-20T12:00:00Z")?.with_timezone(&Utc);
    let mut cache = MemoryApiCache::default();

    // 1. Direct inspect on a 250K-sub channel video succeeds without max_subs drop and preserves chapters!
    let (inspected, v_spends) =
        inspect_single_video_with_client(&client, "dQw4w9WgXcQ", now_utc, &mut cache)?;
    assert_eq!(inspected.video_id, "dQw4w9WgXcQ");
    assert_eq!(inspected.subs, 250_000);
    assert_eq!(inspected.median_views, 110_000);
    assert!((inspected.outlier_multiplier - 3.82).abs() < 0.05);
    assert_eq!(inspected.recent_uploads.len(), 3);
    assert_eq!(v_spends.iter().map(|s| s.units).sum::<u32>(), 4);
    let chapters = parse_description_chapters(&inspected.description, Some(inspected.duration_sec));
    assert_eq!(chapters.len(), 3);
    assert_eq!(chapters[1].title, "Core Breakdown");

    // 2. Direct @handle channel scout returns all 3 long-form uploads ranked by multiplier descending
    let mut fresh_cache = MemoryApiCache::default();
    let (ch_res, ch_spends) = scout_channel_uploads_with_client(
        &client,
        &ChannelLookupRef::Handle("@bigcreator".to_owned()),
        20,
        now_utc,
        &mut fresh_cache,
    )?;
    let _ = server.join();

    assert_eq!(ch_res.channel_id, "UC_BIG_001");
    assert_eq!(ch_res.channel_handle, "@bigcreator");
    assert_eq!(ch_res.subs, 250_000);
    assert_eq!(ch_res.outliers.len(), 3);
    assert_eq!(ch_res.outliers[0].video_id, "dQw4w9WgXcQ");
    assert_eq!(ch_spends.iter().map(|s| s.units).sum::<u32>(), 3);
    Ok(())
}

#[test]
fn creator_lab_dna_fetch_and_watchlist_active_refresh_work_over_http() -> TestResult {
    use outspike_core::models::WatchedChannel;
    use outspike_core::youtube_api::{
        ChannelLookupRef, fetch_channel_dna_profile_with_client,
        refresh_watchlist_channels_with_client,
    };

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    let mut playlist_items = Vec::new();
    let mut video_items = Vec::new();
    // 1 Short + 1 <7d fresh upload + 10 matured long-form uploads
    playlist_items.push(r#"{"contentDetails":{"videoId":"short_vid_01"}}"#.to_owned());
    video_items.push(
        r#"{"id":"short_vid_01","snippet":{"publishedAt":"2026-12-18T10:00:00Z","channelId":"UC_EMERGING_01","title":"Fast Tip #shorts","description":"","channelTitle":"Emerging Lab"},"contentDetails":{"duration":"PT45S"},"statistics":{"viewCount":"90000","likeCount":"4000","commentCount":"50"}}"#
            .to_owned(),
    );
    playlist_items.push(r#"{"contentDetails":{"videoId":"fresh_vid_01"}}"#.to_owned());
    video_items.push(
        r#"{"id":"fresh_vid_01","snippet":{"publishedAt":"2026-12-17T10:00:00Z","channelId":"UC_EMERGING_01","title":"How This New App Grows Fast","description":"","channelTitle":"Emerging Lab"},"contentDetails":{"duration":"PT14M00S"},"statistics":{"viewCount":"48000","likeCount":"2400","commentCount":"180"}}"#
            .to_owned(),
    );
    let matured_specs = [
        (
            "mat_10",
            "2026-12-08T10:00:00Z",
            "How This App Hit $50K (Math)",
            "52000",
            "2600",
            "PT16M00S",
        ),
        (
            "mat_09",
            "2026-11-28T10:00:00Z",
            "How This App Hit $30K (Story)",
            "46000",
            "2200",
            "PT15M20S",
        ),
        (
            "mat_08",
            "2026-11-18T10:00:00Z",
            "Stop Making These 5 Mistakes (2026)",
            "170000",
            "9100",
            "PT17M10S",
        ),
        (
            "mat_07",
            "2026-11-08T10:00:00Z",
            "How This App Beats Giants?",
            "49000",
            "2100",
            "PT15M00S",
        ),
        (
            "mat_06",
            "2026-10-29T10:00:00Z",
            "Deep Dive: SaaS Churn Trap",
            "44000",
            "2000",
            "PT14M30S",
        ),
        (
            "mat_05",
            "2026-10-19T10:00:00Z",
            "Stop Guessing Pricing: 4 Rules",
            "135000",
            "7000",
            "PT16M40S",
        ),
        (
            "mat_04",
            "2026-10-09T10:00:00Z",
            "Deep Dive: Onboarding Audit",
            "11000",
            "520",
            "PT9M20S",
        ),
        (
            "mat_03",
            "2026-09-29T10:00:00Z",
            "Early Product Update",
            "9000",
            "410",
            "PT8M10S",
        ),
        (
            "mat_02",
            "2026-09-19T10:00:00Z",
            "First Studio Tour",
            "7000",
            "320",
            "PT7M00S",
        ),
        (
            "mat_01",
            "2026-09-09T10:00:00Z",
            "Channel Launch Vlog",
            "6000",
            "290",
            "PT6M40S",
        ),
    ];
    for (id, pub_at, title, views, likes, dur) in matured_specs {
        playlist_items.push(format!(r#"{{"contentDetails":{{"videoId":"{id}"}}}}"#));
        video_items.push(format!(
            r#"{{"id":"{id}","snippet":{{"publishedAt":"{pub_at}","channelId":"UC_EMERGING_01","title":"{title}","description":"","channelTitle":"Emerging Lab"}},"contentDetails":{{"duration":"{dur}"}},"statistics":{{"viewCount":"{views}","likeCount":"{likes}","commentCount":"95"}}}}"#
        ));
    }

    let playlist_body = format!(r#"{{"items":[{}]}}"#, playlist_items.join(","));
    let videos_body = format!(r#"{{"items":[{}]}}"#, video_items.join(","));
    let channel_body = r#"{"items":[{"id":"UC_EMERGING_01","snippet":{"title":"Emerging Lab","customUrl":"@emerginglab","publishedAt":"2026-06-01T00:00:00Z"},"statistics":{"subscriberCount":"18500","hiddenSubscriberCount":false,"videoCount":"14"},"contentDetails":{"relatedPlaylists":{"uploads":"UU_EMERGING_01"}}}]}"#.to_owned();

    let server = std::thread::spawn(move || {
        // 3 calls for fetch_channel_dna_profile + 3 calls for refresh_watchlist_channels = 6 HTTP calls
        for _ in 0..6 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");

                let body = if first_line.contains("/channels?") {
                    channel_body.clone()
                } else if first_line.contains("/playlistItems?") {
                    playlist_body.clone()
                } else if first_line.contains("/videos?") {
                    videos_body.clone()
                } else {
                    r#"{"items":[]}"#.to_owned()
                };

                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let agent = build_proxied_agent("none")?;
    let base_url = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&base_url);
    let now_utc = chrono::DateTime::parse_from_rfc3339("2026-12-20T12:00:00Z")?.with_timezone(&Utc);

    // 1. Creator Lab 50-upload DNA fetch (3 quota units)
    let mut cache_a = MemoryApiCache::default();
    let (profile, dna_spends) = fetch_channel_dna_profile_with_client(
        &client,
        &ChannelLookupRef::Handle("@emerginglab".to_owned()),
        false,
        now_utc,
        &mut cache_a,
    )?;
    assert_eq!(dna_spends.iter().map(|s| s.units).sum::<u32>(), 3);
    assert_eq!(profile.channel_id, "UC_EMERGING_01");
    assert_eq!(profile.channel_published_at.as_deref(), Some("2026-06-01"));
    assert_eq!(profile.sample_count, 10);
    assert_eq!(profile.recent_uploads.len(), 11);
    assert!(profile.contrast.top_20.is_some());
    assert_eq!(profile.inflection_video_id.as_deref(), Some("mat_05"));

    // 2. Watchlist active refresh updates subs/median and ranks fresh uploads by daily velocity
    let mut cache_b = MemoryApiCache::default();
    let watched = vec![WatchedChannel {
        channel_id: "UC_EMERGING_01".to_owned(),
        channel_title: "Emerging Lab".to_owned(),
        channel_handle: "@emerginglab".to_owned(),
        subs: 10_000,
        median_views: 5_000,
        group_name: "AI & Dev".to_owned(),
        added_at_unix: 1_760_000_000,
    }];
    let (refreshed, wl_spends) = refresh_watchlist_channels_with_client(
        &client,
        &watched,
        15,
        outspike_core::models::WatchlistDurationMode::LongformOnly,
        now_utc,
        &mut cache_b,
    )?;
    let _ = server.join();

    assert_eq!(wl_spends.iter().map(|s| s.units).sum::<u32>(), 3);
    assert_eq!(refreshed.updated_channels.len(), 1);
    assert_eq!(refreshed.updated_channels[0].subs, 18_500);
    assert_eq!(refreshed.updated_channels[0].group_name, "AI & Dev");
    assert!(refreshed.updated_channels[0].median_views > 5_000);
    assert_eq!(refreshed.recent_outliers.len(), 11);
    // `fresh_vid_01` (48K views / 3d = 16,000/day) ranks #1 by views_per_day!
    assert_eq!(refreshed.recent_outliers[0].video_id, "fresh_vid_01");
    Ok(())
}

#[test]
fn playlist_items_404_degrades_gracefully_and_caches_empty_uploads() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0_u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r#"{"error":{"code":404,"message":"The playlist cannot be found.","errors":[{"reason":"playlistNotFound"}]}}"#;
            let header = format!(
                "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(body.as_bytes());
            let _ = stream.flush();
        }
    });

    let agent = build_proxied_agent("none")?;
    let base_url = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&base_url);
    let mut cache = MemoryApiCache::default();

    let (ids_first, spend_first) = client.playlist_items_list("UU_MISSING_404", 15, &mut cache)?;
    let _ = server.join();
    assert_eq!(ids_first.len(), 0);
    assert_eq!(spend_first.map(|s| s.units), Some(1));

    // Second call hits cached `{"items":[]}` with zero network traffic and zero extra quota!
    let (ids_cached, spend_cached) =
        client.playlist_items_list("UU_MISSING_404", 15, &mut cache)?;
    assert_eq!(ids_cached.len(), 0);
    assert!(spend_cached.is_none());
    Ok(())
}

#[test]
fn socks5_remote_dns_upgrade_proxy_credential_redaction_and_playlist_403_safety_work() -> TestResult
{
    // 1. Explicit `socks5://` upgrades to `socks5h://` and redacts `user:pass@` in source label
    let (_p, source) = resolve_proxy_setting("socks5://alice:s3cr3t@127.0.0.1:1080")?;
    assert_eq!(source, "config (socks5h://[REDACTED]@127.0.0.1:1080)");
    assert!(!source.contains("s3cr3t"));

    // 2. Per-channel 403 `playlistItemsNotAccessible` degrades to empty, whereas `quotaExceeded` 403 errors
    //    AND raw proxy HTML 200 responses never poison `api_cache` AND error bodies redact API keys!
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    let server = std::thread::spawn(move || {
        for idx in 0..3 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let (status, ctype, body) = match idx {
                    0 => (
                        "403 Forbidden",
                        "application/json",
                        r#"{"error":{"code":403,"message":"Restricted playlist","errors":[{"reason":"playlistItemsNotAccessible"}]}}"#,
                    ),
                    1 => (
                        "200 OK",
                        "text/html",
                        "<html>Captive portal Wi-Fi login</html>",
                    ),
                    _ => (
                        "502 Bad Gateway",
                        "text/plain",
                        "Upstream failed on https://www.googleapis.com/youtube/v3/videos?key=SUPER_SECRET_API_KEY_99",
                    ),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let agent = build_proxied_agent("none")?;
    let base_url = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "SUPER_SECRET_API_KEY_99")?.with_base_url(&base_url);
    let mut cache = MemoryApiCache::default();

    let (restricted_ids, spend) =
        client.playlist_items_list("UU_RESTRICTED_403", 15, &mut cache)?;
    assert_eq!(restricted_ids.len(), 0);
    assert_eq!(spend.map(|s| s.units), Some(1));

    let captive_err = client.videos_list(&["vid1".to_owned()], &mut cache);
    assert!(captive_err.is_err());
    assert!(
        !cache.entries.keys().any(|k| k.starts_with("videos?")),
        "captive portal HTML must never be cached in api_cache"
    );

    let gw_err = client
        .videos_list(&["vid2".to_owned()], &mut cache)
        .err()
        .ok_or("expected gateway error")?;
    let err_msg = gw_err.to_string();
    assert!(!err_msg.contains("SUPER_SECRET_API_KEY_99"));
    assert!(err_msg.contains("[REDACTED]"));

    let _ = server.join();
    Ok(())
}

#[test]
fn fresh_breakout_stage4_degrades_per_channel_private_playlist_but_propagates_quota_errors()
-> TestResult {
    use outspike_core::{
        CoreError,
        models::{NichePack, RadarMode, ScanParams},
        youtube_api::run_four_stage_funnel_with_client,
    };

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    // Run 1: Stage 1 (zh-CN -> zh-Hans normalized) + Stage 2 + Stage 3 + Stage 4 (403 forbidden private uploads playlist)
    // Run 2: Stage 4 hits global 403 quotaExceeded -> must propagate immediately!
    let server = std::thread::spawn(move || {
        for idx in 0..8 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");

                let (status, body) = if first_line.contains("/search?") {
                    assert!(
                        first_line.contains("order=viewCount"),
                        "FreshBreakout 7d must request order=viewCount: {first_line}"
                    );
                    assert!(
                        first_line.contains("relevanceLanguage=zh-Hans"),
                        "zh-CN must normalize to relevanceLanguage=zh-Hans: {first_line}"
                    );
                    ("200 OK", r#"{"items":[{"id":{"videoId":"vid_fresh_01"}}]}"#)
                } else if first_line.contains("/videos?") {
                    (
                        "200 OK",
                        r#"{"items":[{"id":"vid_fresh_01","snippet":{"publishedAt":"2026-12-19T10:00:00Z","channelId":"UC_PRIV_PL_01","title":"Claude Code Agent Workflow","description":"Full breakdown","channelTitle":"Big Tech Studio"},"contentDetails":{"duration":"PT12M30S"},"statistics":{"viewCount":"85000","likeCount":"4200","commentCount":"310"}}]}"#,
                    )
                } else if first_line.contains("/channels?") {
                    (
                        "200 OK",
                        r#"{"items":[{"id":"UC_PRIV_PL_01","snippet":{"title":"Big Tech Studio","customUrl":"@bigtechstudio"},"statistics":{"subscriberCount":"240000","hiddenSubscriberCount":false,"videoCount":"120"},"contentDetails":{"relatedPlaylists":{"uploads":"UU_PRIV_PL_01"}}}]}"#,
                    )
                } else if idx < 4 {
                    (
                        "403 Forbidden",
                        r#"{"error":{"code":403,"message":"The caller does not have permission to access private uploads playlist.","errors":[{"reason":"forbidden"}]}}"#,
                    )
                } else {
                    (
                        "403 Forbidden",
                        r#"{"error":{"code":403,"message":"The request cannot be completed because you have exceeded your quota.","errors":[{"reason":"quotaExceeded"}]}}"#,
                    )
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    let agent = build_proxied_agent("none")?;
    let base_url = format!("http://{addr}/youtube/v3");
    let client = YouTubeApiClient::new(&agent, "TEST_KEY")?.with_base_url(&base_url);
    let now_utc = chrono::DateTime::parse_from_rfc3339("2026-12-20T12:00:00Z")?.with_timezone(&Utc);

    let pack = NichePack {
        id: "user_fresh_test".to_owned(),
        name_en: "Fresh AI".to_owned(),
        name_zh: "热门 AI".to_owned(),
        icon: "Cpu".to_owned(),
        queries: vec!["claude code".to_owned()],
        fresh_queries: vec!["claude code".to_owned()],
        default_lang: "zh-CN".to_owned(),
        default_max_subs: 50_000,
        is_builtin: false,
        is_pinned: true,
        sort_order: 100,
        ..NichePack::default()
    };
    let filters = RadarMode::FreshBreakout.default_filter_spec();
    let params = ScanParams::for_pack_with_mode(&pack, RadarMode::FreshBreakout, &filters, "zh-CN");

    // 1. Per-channel 403 `forbidden` on `playlistItems.list` in Stage 4 degrades cleanly without aborting FreshBreakout scan
    let mut cache_ok = MemoryApiCache::default();
    let (outliers, spends) =
        run_four_stage_funnel_with_client(&client, &pack, &params, now_utc, &mut cache_ok)?;
    assert_eq!(outliers.len(), 1);
    assert_eq!(outliers[0].video_id, "vid_fresh_01");
    assert_eq!(spends.iter().map(|s| s.units).sum::<u32>(), 103);

    // 2. Global 403 `quotaExceeded` in Stage 4 MUST still abort and propagate immediately
    let mut cache_quota = MemoryApiCache::default();
    let quota_res =
        run_four_stage_funnel_with_client(&client, &pack, &params, now_utc, &mut cache_quota);
    let _ = server.join();
    assert!(matches!(
        quota_res,
        Err(CoreError::YoutubeApi {
            status: 403,
            ref reason,
            ..
        }) if reason == "quotaExceeded"
    ));
    Ok(())
}
