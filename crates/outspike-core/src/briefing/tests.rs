use super::{
    ActIntentKind, CompareVideoInput, InspectDataSources, STORY_BLUEPRINT_SCHEMA_VERSION,
    TopicComparisonBrief, build_comparison_ai_prompt, build_story_blueprint,
    build_topic_comparison_brief, build_video_inspect_report, generate_swipe_atom_id,
    render_comparison_brief_markdown, render_story_blueprint_markdown,
    render_video_inspect_markdown, serialize_comparison_brief_json, suggest_title_formula_template,
};
use crate::{
    CoreResult,
    forensics::parse_description_chapters,
    i18n::Locale,
    models::{
        ContentStyle, HotComment, SourceMode, StudyWorkflowStatus, SwipeAtomKind,
        TeardownMaterials, TranscriptSegment, VideoOutlier, VideoStudyNote,
    },
    niche_presets::contains_forbidden_emoji,
    retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, VideoForensicsExt, detect_retention_peaks,
    },
    scoring::format_duration,
};

fn sample_outlier(
    id: &str,
    title: &str,
    views: u64,
    subs: u64,
    mult: f64,
    dur: u32,
) -> VideoOutlier {
    VideoOutlier {
        video_id: id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={id}"),
        title: title.to_owned(),
        description: "00:00 Hook & Result\n01:30 Why Standard Approaches Fail\n05:00 Live Build & Numbers\n09:30 Biggest Mistake to Avoid\n12:00 Final Summary".to_owned(),
        channel_id: format!("UC_{id}_channel"),
        channel_title: format!("Creator {id}"),
        channel_handle: format!("@creator_{id}"),
        channel_url: format!("https://www.youtube.com/@creator_{id}"),
        published_at: "2026-12-10".to_owned(),
        age_days: 12.0,
        age_hours: 288.0,
        duration_sec: dur,
        duration_fmt: format_duration(dur),
        views,
        likes: views / 20,
        comments: 420,
        views_per_day: views / 12,
        views_per_hour: views / 288,
        thumbnail_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: "indie_saas".to_owned(),
        lane_label: "Indie SaaS".to_owned(),
        matched_query: "boring app makes month".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs,
        channel_video_count: 18,
        median_views: (views as f64 / mult.max(1.0)).round() as u64,
        recent_longform_count: 15,
        outlier_multiplier: mult,
        velocity_multiplier: mult,
        views_to_subs: views as f64 / subs.max(1) as f64,
        is_consistent_winner: false,
        effective_outlier_score: mult,
        teardown_priority_score: mult * 1.1,
        recent_uploads: Vec::new(),
        is_bookmarked: false,
    }
}

fn sample_materials(id: &str) -> TeardownMaterials {
    TeardownMaterials {
        video_id: id.to_owned(),
        comments: vec![
            HotComment {
                comment_id: format!("c1_{id}"),
                author: "indie_builder".to_owned(),
                text: "Can you make a follow up tutorial on how you handle Stripe pricing at 05:15?".to_owned(),
                like_count: 340,
                reply_count: 14,
                published_at: "2026-12-11".to_owned(),
            },
            HotComment {
                comment_id: format!("c2_{id}"),
                author: "skeptic_dev".to_owned(),
                text: "You forgot to mention the exact customer acquisition cost breakdown, what about paid ads?".to_owned(),
                like_count: 185,
                reply_count: 9,
                published_at: "2026-12-11".to_owned(),
            },
        ],
        transcript: vec![
            TranscriptSegment::new(0.0, 12.0, "This boring $9 invoice app quietly made $48,000 last month with zero ads."),
            TranscriptSegment::new(14.0, 18.0, "I audited all 14 traffic sources and found one overlooked distribution wedge."),
            TranscriptSegment::new(310.0, 15.0, "Here is the exact pricing page screenshot showing the 38% annual upgrade lift."),
            TranscriptSegment::new(580.0, 14.0, "The biggest trap solo founders hit is adding 20 features before distribution."),
        ],
        fetched_at_unix: 1_766_000_000,
    }
}

fn sample_heatmap(duration_sec: u32) -> HeatmapCurve {
    let step = f64::from(duration_sec) / 20.0;
    let buckets: Vec<HeatmapBucket> = (0..20)
        .map(|i| HeatmapBucket {
            start_sec: f64::from(i) * step,
            duration_sec: step,
            intensity: if i == 8 {
                0.96
            } else if i == 15 {
                0.78
            } else {
                0.22
            },
        })
        .collect();
    let peaks = detect_retention_peaks(&buckets);
    HeatmapCurve {
        source: HeatmapSource::MacroMarkersListEntity,
        buckets,
        peak_windows: peaks,
    }
}

#[test]
fn comparison_brief_rejects_fewer_than_two_or_more_than_five_videos() {
    let single = vec![CompareVideoInput {
        outlier: sample_outlier("vid_one_1234", "Single Video", 100_000, 5_000, 20.0, 720),
        materials: None,
        forensics: None,
        study_note: None,
    }];
    assert!(build_topic_comparison_brief(&single, Locale::En, 1_766_000_000).is_err());

    let six: Vec<CompareVideoInput> = (0..6)
        .map(|i| CompareVideoInput {
            outlier: sample_outlier(
                &format!("vid_six_{i:04}"),
                &format!("Video {i}"),
                100_000,
                5_000,
                20.0,
                720,
            ),
            materials: None,
            forensics: None,
            study_note: None,
        })
        .collect();
    assert!(build_topic_comparison_brief(&six, Locale::En, 1_766_000_000).is_err());
}

#[test]
fn comparison_brief_synthesizes_packaging_demands_and_clean_bilingual_markdown() -> CoreResult<()> {
    let v1 = sample_outlier(
        "vid_cmp_001",
        "How This Boring SaaS App Makes $48K/Month (No Ads)",
        480_000,
        6_200,
        64.0,
        810,
    );
    let v2 = sample_outlier(
        "vid_cmp_002",
        "Stop Building Complex SaaS Apps: 3 Boring Tools Making $25K",
        220_000,
        4_100,
        31.5,
        690,
    );
    let mut ext1 = VideoForensicsExt {
        video_id: v1.video_id.clone(),
        heatmap: Some(sample_heatmap(v1.duration_sec)),
        fetched_at_unix: 1_766_000_000,
        ..VideoForensicsExt::default()
    };
    ext1.chapters = parse_description_chapters(&v1.description, Some(v1.duration_sec));

    let inputs = vec![
        CompareVideoInput {
            outlier: v1.clone(),
            materials: Some(sample_materials(&v1.video_id)),
            forensics: Some(ext1),
            study_note: Some(VideoStudyNote {
                video_id: v1.video_id.clone(),
                workflow_status: StudyWorkflowStatus::Adaptable,
                takeaway_note: "Lead with revenue screenshot at 00:05".to_owned(),
                tags: vec!["saas".to_owned()],
                updated_at_unix: 1_766_000_000,
            }),
        },
        CompareVideoInput {
            outlier: v2.clone(),
            materials: Some(sample_materials(&v2.video_id)),
            forensics: None,
            study_note: None,
        },
    ];

    let brief = build_topic_comparison_brief(&inputs, Locale::En, 1_766_000_000)?;
    assert_eq!(brief.platform, "youtube");
    assert_eq!(brief.video_count, 2);
    assert_eq!(brief.summary.videos_with_transcript, 2);
    assert_eq!(brief.summary.videos_with_comments, 2);
    assert_eq!(brief.summary.videos_with_heatmap, 1);
    assert_eq!(brief.shared_packaging_patterns.with_numbers_count, 2);
    assert!(
        brief
            .shared_packaging_patterns
            .shared_keywords
            .iter()
            .any(|k| k == "boring" || k == "saas")
    );
    assert!(
        !brief.shared_unmet_demands.is_empty(),
        "expected unmet demands mined across compared videos"
    );
    assert!(
        !brief.cross_video_hotspots.is_empty(),
        "expected cross-video retention/comment hotspots"
    );

    let json = serialize_comparison_brief_json(&brief)?;
    let decoded: TopicComparisonBrief = serde_json::from_str(&json)?;
    assert_eq!(decoded.video_count, 2);

    for loc in Locale::ALL {
        let brief_loc = build_topic_comparison_brief(&inputs, loc, 1_766_000_000)?;
        let md = render_comparison_brief_markdown(&brief_loc, loc);
        let prompt = build_comparison_ai_prompt(&brief_loc, Some("Indie Developer Tools"), loc);
        assert!(md.contains("vid_cmp_001"));
        assert!(md.contains("vid_cmp_002"));
        assert!(prompt.contains("Indie Developer Tools"));
        assert!(!contains_forbidden_emoji(&md));
        assert!(!contains_forbidden_emoji(&prompt));
    }
    Ok(())
}

#[test]
fn story_blueprint_preserves_platform_and_derives_acts_without_locking_verbatim_copy() {
    let video = sample_outlier(
        "vid_bp_0001",
        "How a Solo Dev Rebuilt a $10M Tool in 30 Days",
        360_000,
        8_400,
        45.0,
        840,
    );
    let mats = sample_materials(&video.video_id);
    let forensics = VideoForensicsExt {
        video_id: video.video_id.clone(),
        heatmap: Some(sample_heatmap(video.duration_sec)),
        fetched_at_unix: 1_766_000_000,
        ..VideoForensicsExt::default()
    };
    let report = build_video_inspect_report(
        video,
        Some(&mats),
        Some(&forensics),
        None,
        InspectDataSources::default(),
        1_766_000_000,
    );

    let bp = build_story_blueprint(&report, Locale::En);
    assert_eq!(bp.platform, "youtube");
    assert_eq!(bp.schema_version, STORY_BLUEPRINT_SCHEMA_VERSION);
    assert_eq!(bp.act_derivation_mode, "official_chapters");
    assert_eq!(bp.acts.len(), 5);
    assert_eq!(bp.acts[0].intent_kind, ActIntentKind::ClickConfirmationHook);
    assert_eq!(bp.acts[3].intent_kind, ActIntentKind::TurningPointOrTwist);
    assert_eq!(bp.acts[4].intent_kind, ActIntentKind::ResolutionAndNextLoop);
    assert!(
        bp.acts
            .iter()
            .any(|a| a.retention_peak_intensity_pct.is_some())
    );
    assert!(
        !bp.audience_unmet_demands.is_empty(),
        "expected audience unmet demands in StoryBlueprint"
    );

    let sum_pct: f64 = bp.acts.iter().map(|a| a.duration_budget_pct).sum();
    assert!(
        (sum_pct - 100.0).abs() < 2.0,
        "expected ~100% budget, got {sum_pct}"
    );

    for loc in Locale::ALL {
        let bp_loc = build_story_blueprint(&report, loc);
        let md = render_story_blueprint_markdown(&bp_loc, loc);
        assert!(md.contains("youtube"));
        assert!(!contains_forbidden_emoji(&md));
        let inspect_md = render_video_inspect_markdown(&report, loc);
        assert!(!contains_forbidden_emoji(&inspect_md));
    }

    // Fallback mode when description has no chapters and no transcript/heatmap cached
    let mut bare_video = sample_outlier("vid_bare_01", "Bare Video", 50_000, 2_000, 10.0, 600);
    bare_video.description.clear();
    let bare_report = build_video_inspect_report(
        bare_video,
        None,
        None,
        None,
        InspectDataSources::default(),
        1_766_000_000,
    );
    let bare_bp = build_story_blueprint(&bare_report, Locale::ZhCn);
    assert_eq!(bare_bp.act_derivation_mode, "duration_arc_fallback");
    assert_eq!(bare_bp.platform, "youtube");
    assert_eq!(bare_bp.acts.len(), 4);
}

#[test]
fn suggest_title_formula_and_atom_id_helpers_normalize_cleanly() {
    let tpl = suggest_title_formula_template(
        "How 1 Boring App Cut Cloud Costs by 80% ($42,000/mo) in 2026!",
    );
    assert!(tpl.contains("[N]"));
    assert!(tpl.contains("[N%]"));
    assert!(tpl.contains("[$Amount]"));
    assert!(tpl.contains("[Year]!"));
    assert!(!contains_forbidden_emoji(&tpl));

    let id = generate_swipe_atom_id(SwipeAtomKind::Hook, Some("vid_abc123"), 1_766_000_000, 7);
    assert_eq!(id, "atom_hook_vid_abc123_1766000000_7");
}

#[test]
fn forensic_prompts_render_cleanly_across_all_five_locales() {
    use crate::{
        models::PromptTemplateKind,
        prompt_builder::{PromptContext, TranscriptBudget, build_forensic_prompt},
    };

    let video = sample_outlier(
        "vid_pr_5loc",
        "How One Boring Utility Hit $48K/Month",
        480_000,
        6_000,
        64.0,
        840,
    );
    let mats = sample_materials(&video.video_id);
    let forensics = VideoForensicsExt {
        video_id: video.video_id.clone(),
        heatmap: Some(sample_heatmap(video.duration_sec)),
        fetched_at_unix: 1_766_000_000,
        ..VideoForensicsExt::default()
    };

    for loc in Locale::ALL {
        assert_ne!(TranscriptBudget::Full.label(loc), "");
        assert_ne!(TranscriptBudget::Compact12k.label(loc), "");
        let ctx = PromptContext::new(&video, loc)
            .with_materials(&mats)
            .with_forensics(&forensics)
            .with_target_niche("Local-First Developer Tools");
        for kind in PromptTemplateKind::ALL {
            let rendered = build_forensic_prompt(kind, &ctx);
            assert!(rendered.contains("Local-First Developer Tools"));
            assert!(rendered.contains("vid_pr_5loc"));
            assert!(!contains_forbidden_emoji(&rendered));
        }
    }
}
