//! Domain tests for scoring math, VPH velocity boundaries, Shorts/paid-ad/language guards,
//! 15-upload median & streak rescue, built-in Niche Packs, custom pack Zero-Emoji, and CSV/JSON exports.

use crate::{TestResult, sample_outlier};
use chrono::{TimeZone, Utc};
use outspike_core::{
    i18n::Locale,
    models::{ChannelRecentUpload, ContentStyle, FilterSpec, ScanParams, SortBy},
    niche_presets::{
        PACK_BIZ_FINANCE, PACK_CYCLING_GEAR, PACK_ENGLISH_LANG, PACK_GAMING_DEV, PACK_INDIE_SAAS,
        PACK_PETS_ANIMALS, PACK_PRODUCTIVITY, PACK_TECH_AI, PACK_TRAVEL_VLOG, builtin_niche_packs,
    },
    scoring::{
        DropReason, OutlierThresholds, apply_local_filters, check_on_topic_and_organic,
        classify_content_style, compute_median_u64, evaluate_outlier_metrics, format_compact_views,
        format_duration, is_english_video, parse_iso8601_duration,
    },
};
use std::sync::Arc;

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

    // 3. Built-in packs match expanded live-verified domain anchors while tightening `tech_ai` dollar bypass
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
            "Overhead Top Filter vs Sump vs HOB | Which Actually Cleans Best?",
            "Planted tank filtration",
            "Aqua Studio",
            27_400,
            1_400,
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
    assert_eq!(
        check_on_topic_and_organic(
            "BEST ALL-AROUND PACK FOR BACKPACKING? Durston Kakwa 55 Review",
            "Ultralight tent and motocamping loadout",
            "Alpine Trail",
            34_800,
            1_900,
            PACK_CYCLING_GEAR,
            true,
        ),
        Ok(())
    );
    assert_eq!(
        check_on_topic_and_organic(
            "10 Tricks Costco Uses to Make You Spend More (Don't Fall For Them)",
            "Retail store layout and pricing psychology",
            "Biz Lens",
            57_200,
            2_800,
            PACK_BIZ_FINANCE,
            true,
        ),
        Ok(())
    );
    assert_eq!(
        check_on_topic_and_organic(
            "The Rise and Fall of Cluely",
            "Why the stock market and private equity collapsed",
            "Forensic Docs",
            216_900,
            9_400,
            PACK_BIZ_FINANCE,
            true,
        ),
        Ok(())
    );
    assert_eq!(
        check_on_topic_and_organic(
            "I Took Canada's Newest Overnight Train (The Northlander)",
            "Sleeper cabin cinematic vlog",
            "Rail Solo",
            174_700,
            7_800,
            outspike_core::niche_presets::PACK_TRAVEL_VLOG,
            true,
        ),
        Ok(())
    );
    assert_eq!(
        check_on_topic_and_organic(
            "Why Deadlock Has the Best Character Designs",
            "Audio design and level design analysis",
            "Design Frame",
            153_900,
            8_200,
            outspike_core::niche_presets::PACK_GAMING_DEV,
            true,
        ),
        Ok(())
    );
    assert_eq!(
        check_on_topic_and_organic(
            "you're using a $1 pocket notebook wrong (14 tricks nobody tells you)",
            "Analog task tracking",
            "Focus Desk",
            109_700,
            5_900,
            outspike_core::niche_presets::PACK_PRODUCTIVITY,
            true,
        ),
        Ok(())
    );
    // Dollar amounts alone must NOT bypass `PACK_TECH_AI` domain anchors on non-tech videos
    assert_eq!(
        check_on_topic_and_organic(
            "I Survived on $10 Grocery Challenge for a Week",
            "Cheap meal prep budget",
            "Food Diary",
            85_000,
            3_900,
            PACK_TECH_AI,
            true,
        ),
        Err(DropReason::OffTopicNoise)
    );
    assert_eq!(
        check_on_topic_and_organic(
            "Mac mini vs. Mac Studio for Local AI: Is the Studio Worth $800 More?",
            "Running Qwen and Ollama locally",
            "Local Silicon",
            206_100,
            9_800,
            PACK_TECH_AI,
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
        "New Loan App for 0 CIBIL Score - Instant Loan App Fast Approval",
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

    // CSV formula neutralization (CWE-1236) & protection of valid `-`-prefixed YouTube video IDs
    let mut dash_vid = (*sample_outlier(
        "-Y7_abc1234",
        "UC_DASH",
        120_000,
        5_000,
        12.0,
        24.0,
        ContentStyle::Teardown,
    ))
    .clone();
    dash_vid.title = "=HYPERLINK(\"https://evil.example\",\"Click\")".to_owned();
    let dash_list = vec![Arc::new(dash_vid)];
    let safe_csv = serialize_outliers_csv(&dash_list);
    assert!(
        safe_csv.contains("\"'-Y7_abc1234\""),
        "leading `-` video_id must be escaped for Excel: {safe_csv}"
    );
    assert!(
        safe_csv.contains("\"'=HYPERLINK("),
        "leading `=` formula must be neutralized in CSV: {safe_csv}"
    );
    let lossless_json = serialize_outliers_json(&dash_list)?;
    let lossless_rows: Vec<OutlierExportRow> = serde_json::from_str(&lossless_json)?;
    assert_eq!(lossless_rows[0].video_id, "-Y7_abc1234");
    assert!(lossless_rows[0].title.starts_with("=HYPERLINK"));

    // Extension & timestamp sanitization in `build_scoped_export_filename`
    assert_eq!(
        outspike_core::export::build_scoped_export_filename(
            "brief",
            "\\..\\..\\payload.bat",
            "2026:12:25T10:00:00Z"
        ),
        "outspike-brief-20261225T100000Z.payloadbat"
    );
    Ok(())
}

#[test]
fn multilingual_anchor_exemption_cjk_tokenization_and_single_track_thresholds_work() {
    use outspike_core::{
        models::{FilterSpec, RadarMode, ScanParams, SortBy},
        niche_presets::{PACK_TECH_AI, builtin_niche_packs},
        scoring::{
            OutlierThresholds, apply_local_filters, check_on_topic_and_organic,
            evaluate_outlier_metrics,
        },
    };

    // 1. Non-English searches on built-in packs disable English-only domain anchor drops while still catching paid ads
    let tech_pack = builtin_niche_packs()
        .into_iter()
        .find(|p| p.id == PACK_TECH_AI)
        .unwrap_or_default();
    let zh_params = ScanParams::for_pack_with_mode(
        &tech_pack,
        RadarMode::Outlier,
        &FilterSpec::default(),
        "zh",
    );
    assert!(zh_params.allow_non_en);
    assert!(!zh_params.enforce_domain_anchor);

    // 2. Mixed CJK+ASCII titles ("如何用Claude写代码") split ASCII tokens cleanly even when anchor enforcement is active
    assert!(
        check_on_topic_and_organic(
            "如何用Claude写代码",
            "",
            "极客工坊",
            50_000,
            2_500,
            PACK_TECH_AI,
            true,
        )
        .is_ok()
    );

    // 3. Single-zero threshold disjunction: `min_multiplier = 5.0, min_views_to_subs = 0.0` must reject `2.0x`
    assert!(
        evaluate_outlier_metrics(
            "v1",
            20_000,
            50_000,
            ContentStyle::Teardown,
            &[],
            OutlierThresholds {
                min_duration_sec: 180,
                min_multiplier: 5.0,
                min_views_to_subs: 0.0,
            },
        )
        .is_none()
    );

    // 4. Hidden-subscriber channels (`subs == 0`) are excluded when `max_subs > 0` and rank after positive subs in `LowestSubs`
    let hidden_sub = sample_outlier(
        "v_hidden",
        "UC_H",
        90_000,
        0,
        8.0,
        0.0,
        ContentStyle::Teardown,
    );
    let real_small = sample_outlier(
        "v_small",
        "UC_S",
        90_000,
        1_200,
        8.0,
        75.0,
        ContentStyle::Teardown,
    );
    let mut capped_spec = FilterSpec {
        max_subs: 10_000,
        min_views_to_subs: 0.0,
        ..FilterSpec::default()
    };
    let capped = apply_local_filters(
        &[Arc::clone(&hidden_sub), Arc::clone(&real_small)],
        &capped_spec,
    );
    assert_eq!(capped.len(), 1);
    assert_eq!(capped[0].video_id, "v_small");

    capped_spec.max_subs = 0;
    capped_spec.sort_by = SortBy::LowestSubs;
    let sorted_low = apply_local_filters(&[hidden_sub, real_small], &capped_spec);
    assert_eq!(sorted_low[0].video_id, "v_small");
    assert_eq!(sorted_low[1].video_id, "v_hidden");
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
