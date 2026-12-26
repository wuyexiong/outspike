use super::*;
use crate::models::{ContentStyle, SourceMode};
use chrono::TimeZone as _;

fn make_upload(
    video_id: &str,
    title: &str,
    views: u64,
    likes: u64,
    duration_sec: u32,
    published_at: &str,
    age_days: f64,
) -> VideoOutlier {
    VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: title.to_owned(),
        description: String::new(),
        channel_id: "UC_TEST_CREATOR_0000001".to_owned(),
        channel_title: "Signal Forge".to_owned(),
        channel_handle: "@signalforge".to_owned(),
        channel_url: "https://www.youtube.com/@signalforge".to_owned(),
        published_at: published_at.to_owned(),
        age_days,
        age_hours: age_days * 24.0,
        duration_sec,
        duration_fmt: crate::scoring::format_duration(duration_sec),
        views,
        likes,
        comments: 120,
        views_per_day: (views as f64 / age_days.max(1.0)).round() as u64,
        views_per_hour: (views as f64 / (age_days.max(1.0) * 24.0)).round() as u64,
        thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: "channel:UC_TEST_CREATOR_0000001".to_owned(),
        lane_label: "Creator Lab".to_owned(),
        matched_query: "channel:@signalforge".to_owned(),
        source_mode: SourceMode::Mined,
        content_style: ContentStyle::Teardown,
        subs: 14_000,
        channel_video_count: 18,
        median_views: 0,
        recent_longform_count: 0,
        outlier_multiplier: 1.0,
        velocity_multiplier: 1.0,
        views_to_subs: 1.0,
        is_consistent_winner: false,
        effective_outlier_score: 1.0,
        teardown_priority_score: 1.0,
        recent_uploads: Vec::new(),
        is_bookmarked: false,
    }
}

#[test]
fn channel_dna_cleans_shorts_cold_start_paid_ads_and_computes_contrast_series_and_inflection() {
    let now = Utc
        .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
        .single()
        .unwrap_or_else(Utc::now);

    let raw_uploads = vec![
        make_upload(
            "short_1",
            "Quick tip #shorts",
            250_000,
            12_000,
            48,
            "2026-12-18",
            2.0,
        ),
        make_upload(
            "fresh_1",
            "How This $40K App Works (Fresh)",
            32_000,
            1_800,
            780,
            "2026-12-17",
            3.0,
        ),
        make_upload(
            "paid_1",
            "Sponsored Boosted Launch",
            300_000,
            100,
            600,
            "2026-11-28",
            22.0,
        ),
        make_upload(
            "v10",
            "How This Simple App Makes $90K/Mo? (Breakdown)",
            54_000,
            2_800,
            1_020,
            "2026-12-08",
            12.0,
        ),
        make_upload(
            "v09",
            "How This Tiny SaaS Makes $45K/Mo (No Ads)",
            46_000,
            2_300,
            980,
            "2026-11-28",
            22.0,
        ),
        make_upload(
            "v08",
            "Stop Building AI Wrappers: 3 Mistakes (2026)",
            180_000,
            9_500,
            1_080,
            "2026-11-18",
            32.0,
        ),
        make_upload(
            "v07",
            "Why 90% of Indie Apps Never Hit $10K?",
            52_000,
            2_100,
            940,
            "2026-11-08",
            42.0,
        ),
        make_upload(
            "v06",
            "How This Solo Dev Rebuilt Notion ($120K)",
            48_000,
            2_200,
            960,
            "2026-10-29",
            52.0,
        ),
        make_upload(
            "v05",
            "Stop Wasting Time on Landing Pages (Real Math)",
            140_000,
            7_200,
            1_120,
            "2026-10-19",
            62.0,
        ),
        make_upload(
            "v04",
            "Case Study: B2B Tool Growth",
            14_000,
            620,
            540,
            "2026-10-09",
            72.0,
        ),
        make_upload(
            "v03",
            "Case Study: Local SaaS Pricing",
            12_000,
            540,
            520,
            "2026-09-29",
            82.0,
        ),
        make_upload(
            "v02",
            "My Desk Setup Tour",
            6_500,
            290,
            420,
            "2026-09-19",
            92.0,
        ),
        make_upload(
            "v01",
            "First Channel Intro Update",
            5_500,
            240,
            410,
            "2026-09-09",
            102.0,
        ),
    ];

    let profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_TEST_CREATOR_0000001".to_owned(),
            channel_handle: "@signalforge".to_owned(),
            channel_title: "Signal Forge".to_owned(),
            channel_url: "https://www.youtube.com/@signalforge".to_owned(),
            channel_published_at: Some("2026-05-01".to_owned()),
            subs: 14_000,
            video_count: 18,
            is_self_channel: false,
            raw_uploads,
        },
        now,
    );

    assert_eq!(profile.contrast.cleaning.total_fetched, 13);
    assert_eq!(profile.contrast.cleaning.dropped_shorts, 1);
    assert_eq!(profile.contrast.cleaning.dropped_cold_start, 1);
    assert_eq!(profile.contrast.cleaning.dropped_paid_ad, 1);
    assert_eq!(profile.contrast.cleaning.organic_longform_count, 11);
    assert_eq!(profile.contrast.cleaning.matured_sample_count, 10);
    assert_eq!(profile.sample_count, 10);
    assert_eq!(profile.recent_uploads.len(), 11);
    assert!(
        profile
            .recent_uploads
            .iter()
            .any(|v| v.video_id == "fresh_1")
    );

    let top = profile
        .contrast
        .top_20
        .as_ref()
        .unwrap_or_else(|| panic!("expected top_20 contrast with 10 samples"));
    let bot = profile
        .contrast
        .bottom_20
        .as_ref()
        .unwrap_or_else(|| panic!("expected bottom_20 contrast with 10 samples"));
    assert_eq!(top.video_count, 2);
    assert_eq!(bot.video_count, 2);
    assert!(top.avg_duration_sec > bot.avg_duration_sec);
    assert!(top.title_style.has_negative_warning_pct >= 99.0);
    assert!(bot.title_style.has_negative_warning_pct < 1.0);
    assert!(top.title_style.has_brackets_pct >= 99.0);
    assert!((profile.contrast.median_cadence_days - 10.0).abs() < 0.2);

    assert!(profile.series_clusters.len() >= 2);
    assert!(profile.series_clusters.iter().any(|c| {
        c.pattern_label.to_ascii_lowercase().contains("how this") && c.video_count == 3
    }));
    assert!(profile.series_clusters.iter().any(|c| {
        c.pattern_label.to_ascii_lowercase().contains("case study") && c.video_count == 2
    }));

    let inf = profile
        .inflection
        .as_ref()
        .unwrap_or_else(|| panic!("expected contemporary breakout inflection"));
    assert_eq!(inf.video_id, "v05");
    assert_eq!(profile.inflection_video_id.as_deref(), Some("v05"));
    assert!(inf.spike_vs_prior >= 5.0);
    assert!(inf.baseline_lift_ratio >= 1.25);

    let mut self_prof = profile.clone();
    self_prof.is_self_channel = true;
    self_prof.subs = 7_000;
    self_prof.median_views = 10_000;
    self_prof.contrast.avg_duration_sec = 600;
    let cmp = compare_against_self_channel(&profile, &self_prof);
    assert!((cmp.subs_ratio - 2.0).abs() < 0.01);
    assert!(cmp.duration_delta_sec > 0);
}

#[test]
fn small_sample_omits_top_bottom_contrast_honestly() {
    let now = Utc
        .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
        .single()
        .unwrap_or_else(Utc::now);
    let uploads = vec![
        make_upload("a", "Video A", 10_000, 500, 500, "2026-11-20", 30.0),
        make_upload("b", "Video B", 8_000, 400, 520, "2026-11-10", 40.0),
        make_upload("c", "Video C", 9_000, 450, 510, "2026-11-01", 49.0),
    ];
    let profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_SMALL".to_owned(),
            channel_handle: "@small".to_owned(),
            channel_title: "Small".to_owned(),
            channel_url: "https://www.youtube.com/@small".to_owned(),
            channel_published_at: Some("2026-06-01".to_owned()),
            subs: 2_000,
            video_count: 3,
            is_self_channel: false,
            raw_uploads: uploads,
        },
        now,
    );
    assert_eq!(profile.sample_count, 3);
    assert!(profile.contrast.top_20.is_none());
    assert!(profile.contrast.bottom_20.is_none());
    assert!(profile.inflection.is_none());
}

#[test]
fn cjk_series_requires_contiguous_prefix_and_inflection_rejects_veteran_or_collapsed_blips() {
    let now = Utc
        .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
        .single()
        .unwrap_or_else(Utc::now);

    // 1. Non-contiguous CJK chars ("Cursor 教程 - 第一集" vs "Figma 教程 - 第二集") must NOT fabricate "教程第集..."
    let v_a = make_upload(
        "a1",
        "Cursor 教程 - 第一集",
        20_000,
        900,
        600,
        "2026-11-20",
        30.0,
    );
    let v_b = make_upload(
        "b1",
        "Figma 教程 - 第二集",
        22_000,
        950,
        620,
        "2026-11-10",
        40.0,
    );
    let clusters_non_contig = detect_series_clusters(&[&v_a, &v_b], 20_000);
    assert!(
        !clusters_non_contig
            .iter()
            .any(|c| c.pattern_label.contains("教程第")),
        "unexpected non-contiguous CJK glue: {clusters_non_contig:?}"
    );

    // Contiguous CJK column hook after bracket or clean start succeeds even when 'N' is in bracket
    let c_a = make_upload(
        "c1",
        "[No.1] 深度拆解独立开发变现",
        30_000,
        1200,
        700,
        "2026-11-20",
        30.0,
    );
    let c_b = make_upload(
        "c2",
        "[No.2] 深度拆解出海工具定价",
        35_000,
        1400,
        720,
        "2026-11-10",
        40.0,
    );
    let clusters_contig = detect_series_clusters(&[&c_a, &c_b], 30_000);
    assert!(
        clusters_contig
            .iter()
            .any(|c| c.pattern_label == "深度拆解..."),
        "expected contiguous 深度拆解... cluster, got {clusters_contig:?}"
    );

    // 2. Curly apostrophe (`Don’t`) matches negative warning signal
    let sig = analyze_title_packaging_signals("Don’t Build Another AI Wrapper");
    assert!(sig.has_negative_warning);

    // 3. Veteran channel (created 2018, 58 total uploads, only 6 fetched in window) is NOT misclassified as emerging
    let vet_uploads = vec![
        make_upload("u6", "Post 3", 30_000, 1_500, 600, "2026-11-15", 35.0),
        make_upload("u5", "Post 2", 28_000, 1_400, 600, "2026-11-05", 45.0),
        make_upload("u4", "Breakout", 60_000, 3_000, 600, "2026-10-25", 55.0),
        make_upload("u3", "Prior 3", 2_000, 100, 600, "2026-10-15", 65.0),
        make_upload("u2", "Prior 2", 2_000, 100, 600, "2026-10-05", 75.0),
        make_upload("u1", "Prior 1", 2_000, 100, 600, "2026-09-25", 85.0),
    ];
    let vet_profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_VETERAN".to_owned(),
            channel_handle: "@veteran".to_owned(),
            channel_title: "Veteran".to_owned(),
            channel_url: "https://www.youtube.com/@veteran".to_owned(),
            channel_published_at: Some("2018-04-01".to_owned()),
            subs: 25_000,
            video_count: 58,
            is_self_channel: false,
            raw_uploads: vet_uploads,
        },
        now,
    );
    assert!(vet_profile.inflection.is_none());

    // 4. Early spike followed by 3 collapsed flops selects the LATER durable inflection instead of the collapsed blip
    let blip_then_real = vec![
        make_upload("r10", "Sustained 3", 30_000, 1_500, 600, "2026-11-28", 22.0),
        make_upload("r09", "Sustained 2", 28_000, 1_400, 600, "2026-11-20", 30.0),
        make_upload("r08", "Sustained 1", 25_000, 1_200, 600, "2026-11-12", 38.0),
        make_upload(
            "r07",
            "Real Inflection",
            50_000,
            2_500,
            600,
            "2026-11-04",
            46.0,
        ),
        make_upload("r06", "Flop 3", 500, 30, 600, "2026-10-25", 56.0),
        make_upload("r05", "Flop 2", 500, 30, 600, "2026-10-15", 66.0),
        make_upload("r04", "Flop 1", 500, 30, 600, "2026-10-05", 76.0),
        make_upload("r03", "False Blip", 6_000, 300, 600, "2026-09-25", 86.0),
        make_upload("r02", "Early 2", 1_000, 50, 600, "2026-09-15", 96.0),
        make_upload("r01", "Early 1", 1_000, 50, 600, "2026-09-05", 106.0),
    ];
    let blip_profile = analyze_channel_dna(
        ChannelDnaInput {
            channel_id: "UC_EMERGING".to_owned(),
            channel_handle: "@emerging".to_owned(),
            channel_title: "Emerging".to_owned(),
            channel_url: "https://www.youtube.com/@emerging".to_owned(),
            channel_published_at: Some("2026-08-01".to_owned()),
            subs: 12_000,
            video_count: 10,
            is_self_channel: false,
            raw_uploads: blip_then_real,
        },
        now,
    );
    assert_eq!(blip_profile.inflection_video_id.as_deref(), Some("r07"));
}
