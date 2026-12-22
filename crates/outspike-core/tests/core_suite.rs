use chrono::{TimeZone, Utc};
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD, os_credential_vault_name},
    models::{
        ChannelRecentUpload, ContentStyle, FilterSpec, HotComment, NichePack, PromptTemplateKind,
        ScanParams, SortBy, SourceMode, TeardownMaterials, TranscriptSegment, VideoOutlier,
    },
    niche_presets::{
        PACK_BIZ_FINANCE, PACK_CYCLING_GEAR, PACK_ENGLISH_LANG, PACK_GAMING_DEV, PACK_INDIE_SAAS,
        PACK_PETS_ANIMALS, PACK_PRODUCTIVITY, PACK_TECH_AI, PACK_TRAVEL_VLOG, builtin_niche_packs,
    },
    prompt_builder::{PromptContext, build_forensic_prompt},
    scoring::{
        DropReason, OutlierThresholds, apply_local_filters, check_on_topic_and_organic,
        classify_content_style, compute_median_u64, evaluate_outlier_metrics, format_compact_views,
        format_duration, is_english_video, parse_iso8601_duration,
    },
    transcript::{
        choose_best_caption_track, extract_caption_tracks_from_html, parse_timedtext_json3,
        parse_timedtext_xml, parse_webvtt, partition_golden_hook, resolve_yt_dlp_proxy_arg,
    },
    youtube_api::{
        MemoryApiCache, YouTubeApiClient, build_api_cache_key, build_proxied_agent,
        parse_scutil_proxy_output, parse_windows_reg_proxy_output, parse_wininet_proxy_server,
        resolve_proxy_setting, run_four_stage_funnel_with_client,
    },
};
use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
    sync::Arc,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_outlier(
    video_id: &str,
    channel_id: &str,
    views: u64,
    subs: u64,
    mult: f64,
    v2s: f64,
    style: ContentStyle,
) -> Arc<VideoOutlier> {
    Arc::new(VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: format!("How This Simple App Makes $50K/Month ({video_id})"),
        description: "Deep dive into micro-saas unit economics and retention.".to_owned(),
        channel_id: channel_id.to_owned(),
        channel_title: format!("Channel {channel_id}"),
        channel_handle: format!("@{channel_id}"),
        channel_url: format!("https://www.youtube.com/@{channel_id}"),
        published_at: "2026-12-01".to_owned(),
        age_days: 15.0,
        age_hours: 360.0,
        duration_sec: 720,
        duration_fmt: "12:00".to_owned(),
        views,
        likes: views / 25,
        comments: 140,
        views_per_day: views / 15,
        views_per_hour: views / 360,
        thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: PACK_INDIE_SAAS.to_owned(),
        lane_label: "Indie SaaS & Apps".to_owned(),
        matched_query: "how this simple app makes month".to_owned(),
        source_mode: SourceMode::Search,
        content_style: style,
        subs,
        channel_video_count: 18,
        median_views: 5_000,
        recent_longform_count: 6,
        outlier_multiplier: mult,
        velocity_multiplier: mult,
        views_to_subs: v2s,
        is_consistent_winner: false,
        effective_outlier_score: mult.max(v2s * 1.15),
        teardown_priority_score: mult.max(v2s * 1.15) * 1.15,
        recent_uploads: vec![ChannelRecentUpload {
            video_id: "base1".to_owned(),
            title: "Baseline Upload".to_owned(),
            views: 5_000,
            duration_sec: 600,
            published_at: "2026-11-10".to_owned(),
        }],
        is_bookmarked: false,
    })
}

#[test]
fn builtin_nine_niche_packs_use_lucide_icons_and_bilingual_names() {
    let packs = builtin_niche_packs();
    assert_eq!(packs.len(), 9);

    let expected = [
        (PACK_INDIE_SAAS, "Rocket"),
        (PACK_TECH_AI, "Cpu"),
        (PACK_BIZ_FINANCE, "Briefcase"),
        (PACK_ENGLISH_LANG, "Languages"),
        (PACK_TRAVEL_VLOG, "Compass"),
        (PACK_CYCLING_GEAR, "Bike"),
        (PACK_PETS_ANIMALS, "PawPrint"),
        (PACK_GAMING_DEV, "Gamepad2"),
        (PACK_PRODUCTIVITY, "Layers"),
    ];

    for (idx, (id, icon)) in expected.iter().enumerate() {
        let pack = &packs[idx];
        assert_eq!(pack.id, *id);
        assert_eq!(pack.icon, *icon);
        assert!(pack.is_builtin);
        assert!(pack.icon.chars().all(char::is_alphanumeric));
        assert!(!pack.queries.is_empty(), "pack queries must not be empty");
        assert_ne!(pack.display_name(Locale::En), "");
        assert_ne!(pack.display_name(Locale::ZhCn), "");
        assert_ne!(
            pack.display_name(Locale::En),
            pack.display_name(Locale::ZhCn)
        );
    }
}

#[test]
fn iso8601_duration_and_compact_formatting_cover_edge_cases() {
    assert_eq!(parse_iso8601_duration("PT59S"), 59);
    assert_eq!(parse_iso8601_duration("PT2M59S"), 179);
    assert_eq!(parse_iso8601_duration("PT3M"), 180);
    assert_eq!(parse_iso8601_duration("PT16M9S"), 969);
    assert_eq!(parse_iso8601_duration("PT1H2M5S"), 3_725);
    assert_eq!(parse_iso8601_duration("P1DT2H"), 93_600);
    assert_eq!(parse_iso8601_duration(""), 0);
    assert_eq!(parse_iso8601_duration("PT"), 0);
    assert_eq!(parse_iso8601_duration("180"), 0);

    assert_eq!(format_duration(969), "16:09");
    assert_eq!(format_duration(3_725), "1:02:05");
    assert_eq!(format_compact_views(1_890_000), "1.89M");
    assert_eq!(format_compact_views(10_500), "10.5K");
    assert_eq!(format_compact_views(842), "842");
}

#[test]
fn longform_median_excludes_shorts_and_rescues_streak_winners() -> TestResult {
    assert_eq!(compute_median_u64(&[10, 30, 20]), Some(20));
    assert_eq!(compute_median_u64(&[10, 20, 30, 40]), Some(25));
    assert_eq!(compute_median_u64(&[]), None);

    // Buildercult-style streak winner: 5,160 subs, 4+ high-performing longform uploads + 2 Shorts (<180s)
    let uploads = vec![
        ChannelRecentUpload {
            video_id: "short_1".to_owned(),
            title: "Quick 45s tip".to_owned(),
            views: 2_000,
            duration_sec: 45,
            published_at: "2026-12-01".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "short_2".to_owned(),
            title: "Another 90s clip".to_owned(),
            views: 1_500,
            duration_sec: 90,
            published_at: "2026-12-02".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "lf_1".to_owned(),
            title: "Longform Hit 1".to_owned(),
            views: 31_000,
            duration_sec: 620,
            published_at: "2026-12-03".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "lf_2".to_owned(),
            title: "Longform Hit 2".to_owned(),
            views: 34_155,
            duration_sec: 710,
            published_at: "2026-12-04".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "lf_3".to_owned(),
            title: "Longform Hit 3".to_owned(),
            views: 37_000,
            duration_sec: 680,
            published_at: "2026-12-05".to_owned(),
        },
        ChannelRecentUpload {
            video_id: "target_vid".to_owned(),
            title: "We Studied 2,723 Apps Making $100K/Mo".to_owned(),
            views: 46_720,
            duration_sec: 684,
            published_at: "2026-12-06".to_owned(),
        },
    ];

    let thresholds = OutlierThresholds::default();
    let rescued = evaluate_outlier_metrics(
        "target_vid",
        46_720,
        5_160,
        ContentStyle::Teardown,
        &uploads,
        thresholds,
    )
    .ok_or("expected streak winner to be rescued via dual-track views_to_subs")?;

    // Shorts were excluded; other_views = [31_000, 34_155, 37_000] -> median = 34_155
    assert_eq!(rescued.median_views, 34_155);
    assert_eq!(rescued.recent_longform_count, 4);
    assert!(rescued.outlier_multiplier < 3.5);
    assert_eq!(rescued.views_to_subs, 9.05);
    assert!(rescued.is_consistent_winner);
    assert!(rescued.teardown_priority_score > rescued.effective_outlier_score);

    // Ordinary non-outlier rejected when both tracks fail
    let rejected = evaluate_outlier_metrics(
        "mediocre",
        6_000,
        10_000,
        ContentStyle::Vlog,
        &uploads,
        thresholds,
    );
    assert!(rejected.is_none());
    Ok(())
}

#[test]
fn paid_ad_fake_spikes_and_cross_genre_noise_are_filtered() {
    // 1. Paid Google Ads fake spike: 250K views, only 180 likes (0.072% < 0.15%)
    assert_eq!(
        check_on_topic_and_organic(
            "How This Simple SaaS App Makes $90K/Month",
            "SaaS breakdown",
            "Growth Channel",
            250_000,
            180,
            PACK_INDIE_SAAS,
            false, // even with domain anchor unlocked, paid-ad filter still intercepts!
        ),
        Err(DropReason::PaidAdFakeSpike)
    );

    // Hidden likes (likes == 0) must NOT be falsely flagged as paid ads
    assert_eq!(
        check_on_topic_and_organic(
            "How This Simple SaaS App Makes $90K/Month",
            "Software startup breakdown",
            "Indie Founder",
            250_000,
            0,
            PACK_INDIE_SAAS,
            true,
        ),
        Ok(())
    );

    // 2. Off-topic POV fiction & medical animations blocked on built-in packs
    assert_eq!(
        check_on_topic_and_organic(
            "POV: Your boss fired the sole software engineer",
            "Storytime",
            "Reddit Stories",
            80_000,
            3_200,
            PACK_TECH_AI,
            true,
        ),
        Err(DropReason::OffTopicNoise)
    );
    assert_eq!(
        check_on_topic_and_organic(
            "From one cell to birth: 9 months animation",
            "Biology documentary",
            "MedVisuals",
            400_000,
            12_000,
            PACK_BIZ_FINANCE,
            true,
        ),
        Err(DropReason::OffTopicNoise)
    );

    // 3. Built-in non-tech packs match their own domain anchors accurately
    assert_eq!(
        check_on_topic_and_organic(
            "Cat Behavior Explained by a Feline Veterinarian",
            "Why cats slow blink at owners",
            "Vet Corner",
            95_000,
            4_500,
            PACK_PETS_ANIMALS,
            true,
        ),
        Ok(())
    );
    assert_eq!(
        check_on_topic_and_organic(
            "Gravel Bike Bikepacking Setup Mistakes I Made",
            "Shimano GRX tires and saddle review",
            "Trail Pedals",
            62_000,
            2_900,
            PACK_CYCLING_GEAR,
            true,
        ),
        Ok(())
    );

    // 4. Custom ad-hoc query unlocks arbitrary domain topics while keeping organic check
    assert_eq!(
        check_on_topic_and_organic(
            "Sourdough Fermentation Physics at Home",
            "Baking crust experiment",
            "Bread Lab",
            70_000,
            3_100,
            "custom_query",
            false,
        ),
        Ok(())
    );
}

#[test]
fn hard_english_filter_and_multilingual_passthrough_work() {
    assert!(is_english_video(
        "Adobe Charged Him to Cancel. So He Built an Alternative",
        Some("en-US"),
        Some("en"),
        false
    ));
    assert!(is_english_video(
        "We Studied 50 Micro-SaaS Apps",
        Some("zxx"),
        None,
        false
    ));

    // Reject Indic/CJK/Cyrillic scripts, currency/word markers, non-en audio tags, and heavy diacritics
    assert!(!is_english_video(
        "How to earn ₹5 Lakhs per month with simple app",
        None,
        None,
        false
    ));
    assert!(!is_english_video(
        "Como criar um app SaaS ganhando R$20k por mes",
        None,
        None,
        false
    ));
    assert!(!is_english_video(
        "Les apps auxquelles personne ne pense rapportent gros",
        None,
        None,
        false
    ));
    assert!(!is_english_video(
        "App development tutorial తెలుగు",
        None,
        None,
        false
    ));
    assert!(!is_english_video(
        "Clean English Title With French Audio",
        Some("fr"),
        None,
        false
    ));
    assert!(!is_english_video(
        "Cómo diseñar una aplicación increíble",
        None,
        None,
        false
    ));

    // Multi-language `--lang` passthrough (`allow_non_en = true`)
    let ja_params = ScanParams::for_custom_query("ja");
    assert!(ja_params.allow_non_en);
    assert!(!ja_params.enforce_domain_anchor);
    assert!(is_english_video(
        "個人開発アプリで月50万円稼ぐ方法",
        Some("ja"),
        Some("ja"),
        ja_params.allow_non_en
    ));
}

#[test]
fn content_style_per_channel_cap_and_sorting_behave_deterministically() {
    assert_eq!(
        classify_content_style("I Rebuilt Tolan ($900K/Mo AI App)"),
        ContentStyle::Teardown
    );
    assert_eq!(
        classify_content_style("Why Developers Are Switching to Zed"),
        ContentStyle::Teardown
    );
    assert_eq!(
        classify_content_style("How I Quit My Corporate Job at 25"),
        ContentStyle::Vlog
    );

    let items = vec![
        sample_outlier(
            "v1",
            "ch_alpha",
            300_000,
            4_000,
            60.0,
            75.0,
            ContentStyle::Teardown,
        ),
        sample_outlier(
            "v2",
            "ch_alpha",
            220_000,
            4_000,
            44.0,
            55.0,
            ContentStyle::Teardown,
        ),
        sample_outlier(
            "v3",
            "ch_alpha",
            150_000,
            4_000,
            30.0,
            37.5,
            ContentStyle::Teardown,
        ),
        sample_outlier(
            "v4",
            "ch_beta",
            180_000,
            2_000,
            36.0,
            90.0,
            ContentStyle::Vlog,
        ),
    ];

    let spec = FilterSpec {
        max_per_channel: 2,
        sort_by: SortBy::OutlierMultiplier,
        ..FilterSpec::default()
    };
    let visible = apply_local_filters(&items, &spec);
    assert_eq!(visible.len(), 3);
    assert_eq!(visible[0].video_id, "v1");
    assert_eq!(visible[1].video_id, "v2");
    assert_eq!(visible[2].video_id, "v4");

    let low_sub_spec = FilterSpec {
        max_per_channel: 1,
        sort_by: SortBy::LowestSubs,
        ..FilterSpec::default()
    };
    let by_low_subs = apply_local_filters(&items, &low_sub_spec);
    assert_eq!(by_low_subs.len(), 2);
    assert_eq!(by_low_subs[0].channel_id, "ch_beta");
    assert_eq!(by_low_subs[1].channel_id, "ch_alpha");
}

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
        Some("socks5://127.0.0.1:1080")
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
        Some("socks5://127.0.0.1:7898")
    );

    // 6. Bare socks= fallback normalizes to socks5://
    assert_eq!(
        parse_wininet_proxy_server("ftp=127.0.0.1:2121;socks=127.0.0.1:1080").as_deref(),
        Some("socks5://127.0.0.1:1080")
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

    // 10. Cross-platform modifier & credential vault helpers match target OS
    let expected_mod = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    assert_eq!(PRIMARY_MOD, expected_mod);
    assert!(
        Locale::En
            .strings()
            .search_placeholder
            .contains(&format!("({expected_mod}+K)"))
    );
    assert!(
        Locale::ZhCn
            .strings()
            .search_placeholder
            .contains(&format!("({expected_mod}+K)"))
    );
    assert_ne!(os_credential_vault_name(Locale::En), "");
    assert_ne!(os_credential_vault_name(Locale::ZhCn), "");
    Ok(())
}

#[test]
fn transcript_parsers_extract_tracks_and_split_45s_golden_hook() -> TestResult {
    let watch_html = r#"
        <html><script>var ytInitialPlayerResponse = {"captions":{"playerCaptionsTracklistRenderer":{
            "captionTracks":[
                {"baseUrl":"https://www.youtube.com/api/timedtext?v=abc&kind=asr","languageCode":"en","kind":"asr"},
                {"baseUrl":"https://www.youtube.com/api/timedtext?v=abc","languageCode":"en"}
            ]
        }}};</script></html>
    "#;
    let tracks = extract_caption_tracks_from_html(watch_html)?;
    assert_eq!(tracks.len(), 2);
    let chosen = choose_best_caption_track(&tracks, "en").ok_or("track chosen")?;
    // Manual track chosen over ASR
    assert!(chosen.kind.is_none());

    // JSON3 with a segment straddling 42.0s -> 48.0s across the 45.0s Golden Hook boundary
    let json3 = r#"{
        "events": [
            {"tStartMs": 0, "dDurationMs": 4200, "segs": [{"utf8": "Adobe charged him $290 "}, {"utf8": "just to cancel."}]},
            {"tStartMs": 42000, "dDurationMs": 6000, "segs": [{"utf8": "Before the deadline hit he launched a clean open source rival."}]},
            {"tStartMs": 55000, "dDurationMs": 5000, "segs": [{"utf8": "Within two weeks GitHub stars exploded."}]}
        ]
    }"#;
    let segs = parse_timedtext_json3(json3)?;
    let (hook, body) = partition_golden_hook(&segs);
    assert_eq!(hook.len(), 2);
    assert_eq!(body.len(), 2);
    assert!(hook.iter().all(|s| s.start_sec < 45.0 && s.is_golden_hook));
    assert!(
        body.iter()
            .all(|s| s.start_sec >= 45.0 && !s.is_golden_hook)
    );
    assert_eq!(hook[0].timestamp_label(), "00:00");
    assert_eq!(body[0].timestamp_label(), "00:45");

    // XML timedtext with HTML entities
    let xml = r#"<?xml version="1.0" encoding="utf-8" ?>
        <transcript>
            <text start="2.5" dur="4.0">He spent &#39;zero&#39; dollars &amp; won.</text>
            <text start="50.0" dur="3.5">Here is the &quot;unit math&quot;.</text>
        </transcript>"#;
    let xml_segs = parse_timedtext_xml(xml)?;
    assert_eq!(xml_segs.len(), 2);
    assert_eq!(xml_segs[0].text, "He spent 'zero' dollars & won.");
    assert!(xml_segs[0].is_golden_hook);
    assert!(!xml_segs[1].is_golden_hook);

    // WebVTT fallback parser
    let vtt = "WEBVTT\n\n00:00:03.000 --> 00:00:07.500\nOpening hook sentence.\n\n00:01:02.000 --> 00:01:06.000\nAct one proof.\n";
    let vtt_segs = parse_webvtt(vtt)?;
    assert_eq!(vtt_segs.len(), 2);
    assert!(vtt_segs[0].is_golden_hook);
    assert!(!vtt_segs[1].is_golden_hook);
    Ok(())
}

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
fn export_serializers_and_custom_pack_helpers_enforce_zero_emoji_and_rfc4180() -> TestResult {
    use outspike_core::export::{
        ExportFormat, OutlierExportRow, build_export_filename, serialize_outliers_csv,
        serialize_outliers_json,
    };
    use outspike_core::niche_presets::{
        CURATED_PACK_ICONS, contains_forbidden_emoji, generate_custom_pack_id,
    };

    assert_eq!(CURATED_PACK_ICONS.len(), 24);
    assert!(!contains_forbidden_emoji(
        "Camera & Filmmaking / 摄影器材评测"
    ));
    let rocket_cp = char::from_u32(0x1F680).ok_or("valid codepoint")?;
    let bad_title = format!("Growth {rocket_cp}");
    assert!(contains_forbidden_emoji(&bad_title));

    let existing = ["indie_saas", "user_camera_filmmaking"];
    assert_eq!(
        generate_custom_pack_id("Camera & Filmmaking", "摄影器材", &existing),
        "user_camera_filmmaking_2"
    );
    let zh_only_id = generate_custom_pack_id("", "独立咖啡烘焙", &existing);
    assert!(zh_only_id.starts_with("user_pack_"));

    let mut tricky = (*sample_outlier(
        "vid_csv_1",
        "UC_CSV",
        450_000,
        8_200,
        90.0,
        54.88,
        ContentStyle::Teardown,
    ))
    .clone();
    tricky.title = "Adobe, \"Figma\" & The $20B Deal\nPart 2".to_owned();
    let list = vec![Arc::new(tricky)];

    let json_text = serialize_outliers_json(&list)?;
    let parsed_rows: Vec<OutlierExportRow> = serde_json::from_str(&json_text)?;
    assert_eq!(parsed_rows.len(), 1);
    assert_eq!(parsed_rows[0].rank, 1);
    assert_eq!(parsed_rows[0].video_id, "vid_csv_1");
    assert!((parsed_rows[0].outlier_multiplier - 90.0).abs() < f64::EPSILON);

    let csv_text = serialize_outliers_csv(&list);
    assert!(csv_text.starts_with("\u{FEFF}rank,video_id,url,title,channel_title,"));
    assert!(csv_text.contains("\"Adobe, \"\"Figma\"\" & The $20B Deal\nPart 2\""));

    assert_eq!(
        build_export_filename("Indie SaaS: Blitz!", ExportFormat::Csv, "20261218-010000"),
        "outspike-indie_saas_blitz-20261218-010000.csv"
    );
    Ok(())
}

#[test]
fn parse_description_chapters_supports_leading_trailing_ranges_and_ignores_noise() {
    use outspike_core::forensics::parse_description_chapters;

    // 1. Mixed real-world description with stray URL, clock time, range chapter, and H:MM:SS
    let messy_desc = "\
Check out the repo: https://example.com:8080/demo
Live Q&A every Friday at 9:30 AM!

Chapters:
0:00 - 01:30 The $290 Cancellation Trap
[01:30] - How Lock-In Pricing Scales
3. 05:10 | FTC Complaint Evidence
1:02:05 Why Solo Indie Tools Win
1:59:00 Out of duration stray line
";
    let chapters = parse_description_chapters(messy_desc, Some(4_200));
    assert_eq!(chapters.len(), 4);
    assert_eq!(chapters[0].start_sec, 0);
    assert_eq!(chapters[0].end_sec, Some(90));
    assert_eq!(chapters[0].duration_sec(), Some(90));
    assert_eq!(chapters[0].title, "The $290 Cancellation Trap");
    assert_eq!(chapters[1].start_sec, 90);
    assert_eq!(chapters[1].end_sec, Some(310));
    assert_eq!(chapters[1].title, "How Lock-In Pricing Scales");
    assert_eq!(chapters[2].start_sec, 310);
    assert_eq!(chapters[2].title, "FTC Complaint Evidence");
    assert_eq!(chapters[3].start_sec, 3_725);
    assert_eq!(chapters[3].end_sec, Some(4_200));
    assert_eq!(chapters[3].timestamp_label(), "1:02:05");

    // 2. Trailing timestamp format + Chinese titles
    let trailing_zh = "\
开场痛点 (00:00)
核心数据拆解 - 01:45
结尾复盘 [06:20]
";
    let zh_chapters = parse_description_chapters(trailing_zh, Some(600));
    assert_eq!(zh_chapters.len(), 3);
    assert_eq!(zh_chapters[0].title, "开场痛点");
    assert_eq!(zh_chapters[1].start_sec, 105);
    assert_eq!(zh_chapters[2].start_sec, 380);
    assert_eq!(zh_chapters[2].end_sec, Some(600));

    // 3. Prose with no real chapter list (only one 0:00 or non-zero stray times) -> empty
    let no_chapters = "We filmed at 10:30 AM and fixed bug 12:30.5 today.\n0:00 single stray line";
    assert_eq!(parse_description_chapters(no_chapters, Some(900)).len(), 0);
}

#[test]
fn extract_comment_insights_clusters_timestamp_anchors_and_mines_unmet_demands() {
    use outspike_core::forensics::{
        DemandSignalKind, extract_comment_insights, find_transcript_excerpt_at,
    };

    let comments = vec![
        HotComment {
            comment_id: "c_ts_1".to_owned(),
            author: "BuilderJane".to_owned(),
            text: "The cancellation fee breakdown at 02:15. Totally blew my mind (also 02:18)!"
                .to_owned(),
            like_count: 1_420,
            reply_count: 12,
            published_at: "2026-12-08".to_owned(),
        },
        HotComment {
            comment_id: "c_ts_2".to_owned(),
            author: "IndieDevSam".to_owned(),
            text: "Rewatched 02:12 three times, that unit math is wild.".to_owned(),
            like_count: 380,
            reply_count: 2,
            published_at: "2026-12-09".to_owned(),
        },
        HotComment {
            comment_id: "c_req".to_owned(),
            author: "FounderAlex".to_owned(),
            text: "Can you make a video comparing Figma vs Penpot unit economics next?".to_owned(),
            like_count: 640,
            reply_count: 19,
            published_at: "2026-12-09".to_owned(),
        },
        HotComment {
            comment_id: "c_omit".to_owned(),
            author: "TaxNerd".to_owned(),
            text: "You didn't mention EU consumer refund laws which totally change the churn math."
                .to_owned(),
            like_count: 520,
            reply_count: 24,
            published_at: "2026-12-10".to_owned(),
        },
        HotComment {
            comment_id: "c_zh_q".to_owned(),
            author: "CreatorLin".to_owned(),
            text: "请问这种对比图表是用什么软件做的？能求出一期教程吗？".to_owned(),
            like_count: 310,
            reply_count: 8,
            published_at: "2026-12-10".to_owned(),
        },
        HotComment {
            comment_id: "c_spam".to_owned(),
            author: "SpamBot".to_owned(),
            text: "Who's watching in 2026? I woke up at 9:30 AM, check https://x.io:8080/12:30.5"
                .to_owned(),
            like_count: 999,
            reply_count: 0,
            published_at: "2026-12-11".to_owned(),
        },
    ];

    let insights = extract_comment_insights(&comments, Some(969));

    // Track 1: 02:15 (135s) and 02:12 (132s) merge into the 130s 10-second bucket;
    // duplicate 02:18 in c_ts_1 does NOT double count; 9:30 AM & URL port ignored.
    assert_eq!(insights.timestamp_anchors.len(), 1);
    let anchor = &insights.timestamp_anchors[0];
    assert_eq!(anchor.bucket_start_sec, 130);
    assert_eq!(anchor.anchor_sec, 135);
    assert_eq!(anchor.mention_count, 2);
    assert_eq!(anchor.total_likes, 1_800);
    assert_eq!(anchor.timestamp_label(), "02:15");
    assert_eq!(anchor.sample_quotes.len(), 2);

    // Track 2: Demand signals capture FollowUpRequest, OmissionOrDebate, and filter out spam.
    assert!(insights.demand_signals.len() >= 3);
    assert!(
        !insights
            .demand_signals
            .iter()
            .any(|s| s.comment_id == "c_spam")
    );
    assert!(
        insights
            .demand_signals
            .iter()
            .any(|s| s.comment_id == "c_req" && s.kind == DemandSignalKind::FollowUpRequest)
    );
    assert!(
        insights
            .demand_signals
            .iter()
            .any(|s| s.comment_id == "c_omit" && s.kind == DemandSignalKind::OmissionOrDebate)
    );
    assert!(
        insights
            .demand_signals
            .iter()
            .any(|s| s.comment_id == "c_zh_q" && s.kind == DemandSignalKind::FollowUpRequest)
    );

    // Transcript timestamp cross-reference
    let transcript = vec![
        TranscriptSegment::new(0.0, 5.0, "Opening hook."),
        TranscriptSegment::new(
            132.0,
            7.0,
            "Here is the exact $294.80 cancellation fee popup.",
        ),
        TranscriptSegment::new(300.0, 6.0, "Final conclusion."),
    ];
    let matched = find_transcript_excerpt_at(&transcript, anchor.anchor_sec)
        .unwrap_or_else(|| panic!("expected spoken excerpt around 02:15"));
    assert!(matched.contains("$294.80 cancellation fee popup"));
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
fn most_replayed_dual_path_peaks_storyboard_pacing_and_prompt_injection_work() -> TestResult {
    use outspike_core::{
        forensics::{extract_comment_insights, parse_description_chapters},
        retention::{
            HeatmapSource, PaceUnit, ProductionHintKind, SponsorSegment, VideoForensicsExt,
            bind_retention_peaks, compute_pacing_telemetry, extract_heatmap_from_watch_html,
            extract_player_chapters_from_watch_html, extract_production_hints,
            extract_storyboard_from_watch_html, parse_sponsorblock_json,
            summarize_sponsor_segments,
        },
    };

    // Build 100 normalized heatmap buckets (10s each -> 1000s video) with 3 separated peaks:
    // Peak #1 around bucket 42 (420s = 07:00, intensity 1.00)
    // Peak #2 around bucket 13 (130s = 02:10, intensity 0.86)
    // Peak #3 around bucket 76 (760s = 12:40, intensity 0.72)
    // Plus a high initial play-start bucket 0 (0.60, declining) that must NOT steal a peak slot.
    let mut macro_markers = Vec::with_capacity(100);
    let mut legacy_markers = Vec::with_capacity(100);
    for idx in 0..100_u32 {
        let intensity = match idx {
            0 => 0.60,
            1 => 0.42,
            12 => 0.68,
            13 => 0.86,
            14 => 0.71,
            41 => 0.74,
            42 => 1.00,
            43 => 0.82,
            75 => 0.52,
            76 => 0.72,
            77 => 0.58,
            _ => 0.18,
        };
        let start_ms = idx * 10_000;
        macro_markers.push(format!(
            r#"{{"startMillis":"{start_ms}","durationMillis":"10000","intensityScoreNormalized":{intensity}}}"#
        ));
        legacy_markers.push(format!(
            r#"{{"heatMarkerRenderer":{{"timeRangeStartMillis":{start_ms},"markerDurationMillis":10000,"heatMarkerIntensityScoreNormalized":{intensity}}}}}"#
        ));
    }

    let modern_html = format!(
        r#"<html><script>var ytInitialData = {{"frameworkUpdates":{{"entityBatchUpdate":{{"mutations":[{{"payload":{{"macroMarkersListEntity":{{"key":"ch","markersList":{{"markerType":"MARKER_TYPE_CHAPTERS","markers":[{{"startMillis":"0","title":{{"simpleText":"Cold Open Hook"}}}},{{"startMillis":"120000","title":{{"simpleText":"Pricing Breakdown"}}}},{{"startMillis":"400000","title":{{"simpleText":"The Smoking Gun"}}}},{{"startMillis":"720000","title":{{"simpleText":"Final Playbook"}}}}]}}}}}}}},{{"payload":{{"macroMarkersListEntity":{{"key":"hm","markersList":{{"markerType":"MARKER_TYPE_HEATMAP","markers":[{markers}]}}}}}}}}]}}}}}};
        var ytInitialPlayerResponse = {{"storyboards":{{"playerStoryboardSpecRenderer":{{"spec":"https://i.ytimg.com/sb/vid_ret_01/storyboard3_L$L/$N.jpg?sqp=-oaymwEN|48#27#100#10#10#0#default#rs$AOn4CL_0|80#45#100#10#10#10000#M$M#rs$AOn4CL_1|160#90#100#5#5#10000#M$M#rs$AOn4CL_2"}}}}}};</script></html>"#,
        markers = macro_markers.join(",")
    );

    let mut modern_curve = extract_heatmap_from_watch_html(&modern_html)
        .ok_or("expected modern macroMarkersListEntity heatmap")?;
    assert_eq!(modern_curve.source, HeatmapSource::MacroMarkersListEntity);
    assert_eq!(modern_curve.buckets.len(), 100);
    assert_eq!(modern_curve.peak_windows.len(), 3);
    assert_eq!(modern_curve.peak_windows[0].rank, 1);
    assert_eq!(modern_curve.peak_windows[0].intensity_pct(), 100);
    assert!((modern_curve.peak_windows[0].peak_sec - 425.0).abs() < 6.0);
    assert_eq!(modern_curve.peak_windows[1].intensity_pct(), 86);
    assert!((modern_curve.peak_windows[1].peak_sec - 135.0).abs() < 6.0);
    assert_eq!(modern_curve.peak_windows[2].intensity_pct(), 72);
    assert!((modern_curve.peak_windows[2].peak_sec - 765.0).abs() < 6.0);

    // Player chapters fallback parses MARKER_TYPE_CHAPTERS cleanly
    let player_chapters = extract_player_chapters_from_watch_html(&modern_html, Some(1_000));
    assert_eq!(player_chapters.len(), 4);
    assert_eq!(player_chapters[2].title, "The Smoking Gun");

    // Path 2: Legacy heatMarkerRenderer fallback produces matching Top 3 peaks
    let legacy_html = format!(
        r#"<html><script>var ytInitialData = {{"markers":[{}]}}</script></html>"#,
        legacy_markers.join(",")
    );
    let legacy_curve = extract_heatmap_from_watch_html(&legacy_html)
        .ok_or("expected legacy heatMarkerRenderer heatmap")?;
    assert_eq!(legacy_curve.source, HeatmapSource::HeatMarkerRenderer);
    assert_eq!(legacy_curve.peak_windows.len(), 3);
    assert_eq!(legacy_curve.peak_windows[0].intensity_pct(), 100);

    // Storyboard spec parsing & exact frame coordinate resolution (for Stage 3 hover preview)
    let sb_spec =
        extract_storyboard_from_watch_html(&modern_html).ok_or("expected storyboard spec")?;
    assert_eq!(sb_spec.levels.len(), 3);
    let best = sb_spec.best_level().ok_or("best storyboard level")?;
    assert_eq!((best.frame_width, best.frame_height), (160, 90));
    // At 425s with 10,000ms interval -> frame_index 42; 5x5=25 per sheet -> sheet 1, in_sheet 17 -> row 3, col 2
    let frame = sb_spec
        .resolve_frame_at(425.0, 1_000)
        .ok_or("resolve storyboard frame")?;
    assert_eq!(frame.frame_index, 42);
    assert_eq!(frame.sheet_index, 1);
    assert_eq!((frame.row, frame.col), (3, 2));
    assert_eq!((frame.x_px, frame.y_px), (320, 270));
    assert!(frame.sheet_url.contains("storyboard3_L2/M1.jpg"));
    assert!(frame.sheet_url.contains("sigh=rs$AOn4CL_2"));

    // Cross-binding Top 3 peaks against transcript, official chapters, and comment timestamps
    let mut outlier = (*sample_outlier(
        "vid_ret_01",
        "UC_RET",
        640_000,
        9_200,
        74.0,
        69.5,
        ContentStyle::Teardown,
    ))
    .clone();
    outlier.title = "How One Pricing Popup Triggered a $294M Lawsuit Breakdown".to_owned();
    outlier.duration_sec = 1_000;
    outlier.duration_fmt = "16:40".to_owned();
    outlier.description = "\
Complete teardown with full workflow & resources: https://github.com/example/demo
0:00 Cold Open Hook
02:00 Pricing Breakdown
06:40 The Smoking Gun
12:00 Final Playbook
"
    .to_owned();

    let chapters = parse_description_chapters(&outlier.description, Some(outlier.duration_sec));
    let transcript = vec![
        TranscriptSegment::new(
            0.0,
            10.0,
            "Adobe charged him $294.80 just to click cancel and we pulled all 41 complaint pages.",
        ),
        TranscriptSegment::new(
            12.0,
            14.0,
            "In the next 16 minutes we walk through the exact 3 pricing traps step by step.",
        ),
        TranscriptSegment::new(
            130.0,
            12.0,
            "Look at this 40% early termination fee buried inside the annual monthly toggle.",
        ),
        TranscriptSegment::new(
            420.0,
            12.0,
            "SMOKING_GUN_PEAK_LINE: Internal emails showed renewal churn jumped 3.8x after hiding the cancel button.",
        ),
        TranscriptSegment::new(
            760.0,
            12.0,
            "Here is the 3-step transparent pricing checklist indie founders can ship today.",
        ),
    ];
    let comments = vec![HotComment {
        comment_id: "cm_peak_1".to_owned(),
        author: "FounderEve".to_owned(),
        text: "Replayed 07:02 four times, those internal emails are wild!".to_owned(),
        like_count: 1_900,
        reply_count: 18,
        published_at: "2026-12-12".to_owned(),
    }];
    let insights = extract_comment_insights(&comments, Some(outlier.duration_sec));
    bind_retention_peaks(&mut modern_curve, &transcript, &chapters, &insights);

    let peak1 = &modern_curve.peak_windows[0];
    assert_eq!(peak1.chapter_title.as_deref(), Some("The Smoking Gun"));
    assert!(
        peak1
            .transcript_excerpt
            .as_deref()
            .is_some_and(|s| s.contains("SMOKING_GUN_PEAK_LINE"))
    );
    assert_eq!(peak1.comment_anchor_sec, Some(422));
    assert_eq!(peak1.comment_anchor_mentions, 1);
    assert_eq!(peak1.comment_anchor_likes, 1_900);

    // Offline neutral PacingTelemetry (EN WPM + CJK chars/min)
    let pacing_en = compute_pacing_telemetry(&transcript).ok_or("expected EN pacing")?;
    assert_eq!(pacing_en.unit, PaceUnit::WordsPerMin);
    assert!(pacing_en.hook_pace > 0.0);
    assert!(pacing_en.opening_15s_excerpt.contains("$294.80"));
    assert!(pacing_en.numeric_evidence_count >= 5);
    assert!(pacing_en.pause_count >= 3);

    let zh_segs = vec![
        TranscriptSegment::new(
            0.0,
            12.0,
            "今天用三组真实数据拆解一个年入50万美金的小团队。",
        ),
        TranscriptSegment::new(
            50.0,
            15.0,
            "核心秘密藏在02:15处的定价页漏斗里，留存率提升了40%。",
        ),
    ];
    let pacing_zh = compute_pacing_telemetry(&zh_segs).ok_or("expected CJK pacing")?;
    assert_eq!(pacing_zh.unit, PaceUnit::CjkCharsPerMin);
    assert!(pacing_zh.hook_pace > 0.0);
    // Pure timestamp 02:15 must NOT inflate numeric evidence count (only 50万 & 40% count)
    assert_eq!(pacing_zh.numeric_evidence_count, 2);

    // Optional SponsorBlock parser & summary
    let sponsor_raw = r#"[
        {"UUID":"sb1","category":"sponsor","segment":[200.0,260.0],"votes":9,"videoDuration":1000.0},
        {"UUID":"sb2","category":"selfpromo","segment":[250.0,280.0],"votes":3,"videoDuration":1000.0}
    ]"#;
    let sponsors: Vec<SponsorSegment> = parse_sponsorblock_json(sponsor_raw);
    assert_eq!(sponsors.len(), 2);
    let sb_summary = summarize_sponsor_segments(&sponsors, 1_000).ok_or("sponsor summary")?;
    // Merged overlapping [200..260] U [250..280] = 80s -> 92.0% effective content ratio
    assert!((sb_summary.total_sponsor_sec - 80.0).abs() < 0.01);
    assert_eq!(
        sb_summary.first_sponsor_timestamp_label().as_deref(),
        Some("03:20")
    );
    assert_eq!(sb_summary.effective_content_ratio_pct, Some(92.0));

    // Production hints (lightweight tags, zero black-box score)
    let hints = extract_production_hints(&outlier, &chapters, &transcript);
    assert!(hints.contains(&ProductionHintKind::CaseStudyOrDataDeck));
    assert!(hints.contains(&ProductionHintKind::ChapterStructured));

    // Prompt injection (both EN and ZH-CN) includes Top 3 peaks, pacing, Click-to-Hook 15s, and SponsorBlock
    let materials = TeardownMaterials {
        video_id: outlier.video_id.clone(),
        comments,
        transcript,
        fetched_at_unix: 1_765_000_000,
    };
    let forensics_ext = VideoForensicsExt {
        video_id: outlier.video_id.clone(),
        chapters,
        comment_insights: insights,
        heatmap: Some(modern_curve),
        storyboard: Some(sb_spec),
        sponsor_segments: sponsors,
        pacing: Some(pacing_en),
        production_hints: hints,
        fetched_at_unix: 1_765_000_000,
    };

    for locale in [Locale::En, Locale::ZhCn] {
        let ctx = PromptContext::new(&outlier, locale)
            .with_materials(&materials)
            .with_forensics(&forensics_ext);
        let prompt = build_forensic_prompt(PromptTemplateKind::FullForensicTeardown, &ctx);
        assert!(prompt.contains("SMOKING_GUN_PEAK_LINE"));
        assert!(prompt.contains("The Smoking Gun"));
        assert!(prompt.contains("07:02"));
        assert!(prompt.contains("WPM"));
        assert!(prompt.contains("92.0%"));
        assert!(prompt.contains("03:20"));
    }

    // Empty SponsorBlock is silently omitted from prompt
    let mut no_sponsor_ext = forensics_ext;
    no_sponsor_ext.sponsor_segments.clear();
    let ctx_clean = PromptContext::new(&outlier, Locale::En)
        .with_materials(&materials)
        .with_forensics(&no_sponsor_ext);
    let clean_prompt = build_forensic_prompt(PromptTemplateKind::FullForensicTeardown, &ctx_clean);
    assert!(!clean_prompt.contains("SponsorBlock"));
    assert!(clean_prompt.contains("SMOKING_GUN_PEAK_LINE"));
    Ok(())
}

#[test]
fn lazy_forensics_http_fetcher_handles_full_signals_no_heatmap_and_network_degradation()
-> TestResult {
    use outspike_core::retention::fetch_video_forensics_ext_with_endpoints;

    let watch_listener = TcpListener::bind("127.0.0.1:0")?;
    let watch_addr = watch_listener.local_addr()?;
    let sb_listener = TcpListener::bind("127.0.0.1:0")?;
    let sb_addr = sb_listener.local_addr()?;

    // Watch server handles 3 requests: (1) full heatmap+storyboard, (2) valid HTML with NO heatmap, (3) HTTP 429 rate-limit
    let watch_server = std::thread::spawn(move || {
        let mut markers = Vec::with_capacity(20);
        for i in 0..20_u32 {
            let intensity = if i == 8 {
                1.0
            } else if i == 15 {
                0.78
            } else {
                0.22
            };
            markers.push(format!(
                r#"{{"startMillis":"{}","durationMillis":"30000","intensityScoreNormalized":{intensity}}}"#,
                i * 30_000
            ));
        }
        let full_html = format!(
            r#"<html><script>"macroMarkersListEntity":{{"markersList":{{"markerType":"MARKER_TYPE_HEATMAP","markers":[{}]}}}},"playerStoryboardSpecRenderer":{{"spec":"https://i.ytimg.com/sb/v1/L$L/$N.jpg|160#90#20#5#4#30000#M$M#rs$SIG"}}</script></html>"#,
            markers.join(",")
        );

        for idx in 0..3 {
            if let Ok((mut stream, _)) = watch_listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let (status, body) = match idx {
                    0 => ("200 OK", full_html.as_str()),
                    1 => (
                        "200 OK",
                        "<html><body>No heatmap on this fresh upload</body></html>",
                    ),
                    _ => ("429 Too Many Requests", "Rate limited"),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    // SponsorBlock server handles 3 requests: (1) 200 with sponsor segment, (2) 404 Not Found, (3) 500 error
    let sb_server = std::thread::spawn(move || {
        for idx in 0..3 {
            if let Ok((mut stream, _)) = sb_listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let (status, body) = match idx {
                    0 => (
                        "200 OK",
                        r#"[{"UUID":"u1","category":"sponsor","segment":[120.0,170.0],"votes":5,"videoDuration":600.0}]"#,
                    ),
                    1 => ("404 Not Found", "Not Found"),
                    _ => ("500 Internal Server Error", "Upstream Error"),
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
    let watch_base = format!("http://{watch_addr}");
    let sb_base = format!("http://{sb_addr}");

    let mut video = (*sample_outlier(
        "vid_http_1",
        "UC_H",
        180_000,
        4_000,
        45.0,
        45.0,
        ContentStyle::Teardown,
    ))
    .clone();
    video.duration_sec = 600;
    video.description = "0:00 Hook\n04:00 Deep Proof\n08:00 Payoff".to_owned();
    let transcript = vec![
        TranscriptSegment::new(
            0.0,
            10.0,
            "Here are the 3 hidden numbers behind the launch.",
        ),
        TranscriptSegment::new(
            240.0,
            15.0,
            "PEAK_HTTP_LINE: This single onboarding tweak doubled conversion.",
        ),
    ];

    // Case 1: Full signals parsed and bound
    let rep1 = fetch_video_forensics_ext_with_endpoints(
        &agent,
        &video,
        &[],
        &transcript,
        &watch_base,
        &sb_base,
    );
    assert!(rep1.watch_page_fetched);
    assert!(rep1.watch_page_error.is_none());
    let hm1 = rep1.forensics.heatmap.as_ref().ok_or("expected heatmap")?;
    assert_eq!(hm1.peak_windows.len(), 2);
    assert!(
        hm1.peak_windows[0]
            .transcript_excerpt
            .as_deref()
            .is_some_and(|s| s.contains("PEAK_HTTP_LINE"))
    );
    assert!(rep1.forensics.storyboard.is_some());
    assert_eq!(rep1.forensics.sponsor_segments.len(), 1);
    assert!(rep1.forensics.pacing.is_some());

    // Case 2: No heatmap on watch page + SponsorBlock 404 -> graceful empty optional fields, zero failure
    let rep2 = fetch_video_forensics_ext_with_endpoints(
        &agent,
        &video,
        &[],
        &transcript,
        &watch_base,
        &sb_base,
    );
    assert!(rep2.watch_page_fetched);
    assert!(rep2.watch_page_error.is_none());
    assert!(rep2.forensics.heatmap.is_none());
    assert!(rep2.forensics.storyboard.is_none());
    assert_eq!(rep2.forensics.sponsor_segments.len(), 0);
    assert_eq!(rep2.forensics.chapters.len(), 3);
    assert!(rep2.forensics.pacing.is_some());

    // Case 3: HTTP 429 on watch page + SponsorBlock 500 -> graceful degradation preserving offline signals
    let rep3 = fetch_video_forensics_ext_with_endpoints(
        &agent,
        &video,
        &[],
        &transcript,
        &watch_base,
        &sb_base,
    );
    let _ = watch_server.join();
    let _ = sb_server.join();

    assert!(!rep3.watch_page_fetched);
    assert!(rep3.watch_page_error.is_some());
    assert!(rep3.forensics.heatmap.is_none());
    assert_eq!(rep3.forensics.sponsor_segments.len(), 0);
    assert_eq!(rep3.forensics.chapters.len(), 3);
    assert!(rep3.forensics.pacing.is_some());
    assert_ne!(rep3.forensics.production_hints.len(), 0);
    Ok(())
}

#[test]
fn vph_hourly_velocity_boundaries_and_sub_day_accuracy() -> TestResult {
    use outspike_core::scoring::{MIN_VELOCITY_AGE_HOURS, compute_video_velocity};

    let now_utc = Utc
        .with_ymd_and_hms(2026, 12, 22, 18, 0, 0)
        .single()
        .ok_or("valid timestamp")?;

    // 1. Sub-24h video (3 hours old, 30,000 views) must NOT be flattened to 1 day
    let v3h = compute_video_velocity("2026-12-22T15:00:00Z", now_utc, 30, 30_000);
    assert!((v3h.age_hours - 3.0).abs() < 0.01);
    assert!((v3h.age_days - 0.13).abs() < 0.01);
    assert_eq!(v3h.views_per_hour, 10_000);
    assert_eq!(v3h.views_per_day, 240_000);

    // 2. 12-hour video (24,000 views -> 2,000 VPH, 48,000/day)
    let v12h = compute_video_velocity("2026-12-22T06:00:00Z", now_utc, 30, 24_000);
    assert!((v12h.age_hours - 12.0).abs() < 0.01);
    assert!((v12h.age_days - 0.5).abs() < 0.01);
    assert_eq!(v12h.views_per_hour, 2_000);
    assert_eq!(v12h.views_per_day, 48_000);

    // 3. Very fresh (<15m) & future clock-skew timestamps clamp safely to MIN_VELOCITY_AGE_HOURS
    let v_5min = compute_video_velocity("2026-12-22T17:55:00Z", now_utc, 30, 1_000);
    assert!((v_5min.age_hours - MIN_VELOCITY_AGE_HOURS).abs() < 0.01);
    assert_eq!(v_5min.views_per_hour, 4_000);

    let v_future = compute_video_velocity("2026-12-22T19:00:00Z", now_utc, 30, 500);
    assert!((v_future.age_hours - MIN_VELOCITY_AGE_HOURS).abs() < 0.01);
    assert_eq!(v_future.views_per_hour, 2_000);

    // 4. Zero views yields 0 VPH and 0 VPD without division issues
    let v_zero = compute_video_velocity("2026-12-22T14:00:00Z", now_utc, 30, 0);
    assert!((v_zero.age_hours - 4.0).abs() < 0.01);
    assert_eq!(v_zero.views_per_hour, 0);
    assert_eq!(v_zero.views_per_day, 0);

    // 5. Invalid timestamp falls back cleanly to default_days
    let v_invalid = compute_video_velocity("not-a-timestamp", now_utc, 7, 16_800);
    assert!((v_invalid.age_hours - 168.0).abs() < 0.01);
    assert!((v_invalid.age_days - 7.0).abs() < 0.01);
    assert_eq!(v_invalid.views_per_hour, 100);
    assert_eq!(v_invalid.views_per_day, 2_400);

    // 6. Fresh-hot <= 48h boundary helper
    let mut item = (*sample_outlier(
        "v_hot_bound",
        "ch_b",
        50_000,
        5_000,
        10.0,
        10.0,
        ContentStyle::Teardown,
    ))
    .clone();
    item.age_hours = 47.5;
    assert!(item.is_fresh_hot_video());
    item.age_hours = 48.0;
    assert!(item.is_fresh_hot_video());
    item.age_hours = 48.5;
    assert!(!item.is_fresh_hot_video());

    Ok(())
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
fn dual_mode_filters_vph_sorting_and_curated_ai_cs_app_startup_presets() {
    use outspike_core::models::{RadarMode, UNLIMITED_MAX_SUBS};
    use outspike_core::niche_presets::{
        CURATED_PACK_ICONS, contains_forbidden_emoji, fresh_breakout_queries_for_pack,
        starter_niche_templates,
    };

    // 1. All SortBy variants (including ViewsPerHour and TotalViews) have bilingual zero-emoji labels
    assert!(SortBy::ALL.contains(&SortBy::ViewsPerHour));
    assert!(SortBy::ALL.contains(&SortBy::TotalViews));
    for sort in SortBy::ALL {
        let en = sort.label(Locale::En);
        let zh = sort.label(Locale::ZhCn);
        assert!(!en.is_empty() && !zh.is_empty() && en != zh);
        assert!(!contains_forbidden_emoji(en));
        assert!(!contains_forbidden_emoji(zh));
    }

    // 2. Dual-mode local filtering + ViewsPerHour / TotalViews / hour-precise Newest sorting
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
    v_outlier_small.age_hours = 600.0; // 25 days
    v_outlier_small.age_days = 25.0;
    v_outlier_small.views_per_hour = 700;
    v_outlier_small.views_per_day = 16_800;

    let pool = vec![
        Arc::new(v_fresh_big),
        Arc::new(v_fresh_mid),
        Arc::new(v_outlier_small),
    ];

    // Default Outlier mode keeps ONLY low-sub high-multiplier outlier
    let outlier_hits = apply_local_filters(&pool, &RadarMode::Outlier.default_filter_spec());
    assert_eq!(outlier_hits.len(), 1);
    assert_eq!(outlier_hits[0].video_id, "v_outlier_small");

    // Default Fresh Breakout mode (7d, unlimited subs, 0.0 unlimited mult, VPH sort) surfaces BOTH <7d fresh hits (including <1.5x cumulative v_fresh_mid!)
    let fresh_hits = apply_local_filters(&pool, &RadarMode::FreshBreakout.default_filter_spec());
    assert_eq!(fresh_hits.len(), 2);
    assert_eq!(fresh_hits[0].video_id, "v_fresh_big");
    assert_eq!(fresh_hits[1].video_id, "v_fresh_mid");

    // Unlimited subs + unlimited mult + 24h window surfaces both <24h videos sorted by VPH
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

    // <= 100K subs cap excludes 240K channel while keeping 85K & 9K channels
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

    // 3. Mode-aware Fresh Breakout queries and 5 AI / CS / App / Startup / Business starter templates
    for pack in builtin_niche_packs() {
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
    assert_eq!(templates.len(), 5);
    for tpl in &templates {
        assert!(
            CURATED_PACK_ICONS.contains(&tpl.icon.as_str()),
            "starter template {} icon `{}` must be registered in CURATED_PACK_ICONS",
            tpl.id,
            tpl.icon
        );
        assert!(!contains_forbidden_emoji(&tpl.name_en));
        assert!(!contains_forbidden_emoji(&tpl.name_zh));
        assert!(
            !tpl.queries.is_empty(),
            "starter template {} must provide seed queries",
            tpl.id
        );
        for q in &tpl.queries {
            assert!(!contains_forbidden_emoji(q));
        }
    }
}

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
        disabled_queries: Vec::new(),
        default_lang: "en".to_owned(),
        default_max_subs: 50_000,
        is_builtin: true,
        sort_order: 20,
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

    Ok(())
}
