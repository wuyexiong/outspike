use super::{
    DossierScope, ReferenceLinkKind, SOURCE_DOSSIER_SCHEMA_VERSION, SourceDossier,
    SourceDossierInput, build_source_dossier, extract_description_references,
    extract_description_references_for_video, render_source_dossier_markdown,
    serialize_source_dossier_json,
};
use crate::{
    forensics::CommentInsights,
    i18n::Locale,
    models::{
        ContentStyle, HotComment, PLATFORM_YOUTUBE, SourceMode, StudyWorkflowStatus,
        TeardownMaterials, TranscriptSegment, VideoOutlier, VideoStudyNote,
    },
    niche_presets::contains_forbidden_emoji,
    retention::{
        HeatmapBucket, HeatmapCurve, HeatmapSource, VideoForensicsExt, detect_retention_peaks,
    },
    scoring::round2,
};

fn sample_video(id: &str, title: &str, desc: &str, views: u64, vph: u64) -> VideoOutlier {
    VideoOutlier {
        video_id: id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={id}"),
        title: title.to_owned(),
        description: desc.to_owned(),
        channel_id: format!("UC_{id}_0000000000000"),
        channel_title: format!("Channel {id}"),
        channel_handle: format!("@ch_{id}"),
        channel_url: format!("https://www.youtube.com/@ch_{id}"),
        published_at: "2026-12-21T10:00:00Z".to_owned(),
        age_days: 1.5,
        age_hours: 36.0,
        duration_sec: 720,
        duration_fmt: "12:00".to_owned(),
        views,
        likes: views / 20,
        comments: 210,
        views_per_day: vph * 24,
        views_per_hour: vph,
        thumbnail_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: "tech_ai".to_owned(),
        lane_label: "Tech & AI".to_owned(),
        matched_query: "ai coding agent".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs: 8_400,
        channel_video_count: 28,
        median_views: 12_000,
        recent_longform_count: 15,
        outlier_multiplier: round2(views as f64 / 12_000.0),
        velocity_multiplier: round2(views as f64 / 12_000.0),
        views_to_subs: round2(views as f64 / 8_400.0),
        is_consistent_winner: false,
        effective_outlier_score: 18.0,
        teardown_priority_score: 21.0,
        recent_uploads: Vec::new(),
        is_bookmarked: false,
    }
}

#[test]
fn extract_description_references_cleans_tracking_dedupes_unwraps_and_categorizes() {
    let desc = "\
00:00 Intro
02:15 Demo

Tools & Repos mentioned:
- Cursor IDE: https://www.cursor.com/?utm_source=youtube&utm_medium=desc&ref=creator123
- Duplicate Cursor: https://cursor.com/
- Open source CLI -> https://github.com/astral-sh/uv?ref=main&utm_campaign=launch
- iOS companion [Focus Timer](https://apps.apple.com/us/app/focus-timer/id123456?pt=99&si=abc).
- Redirected doc: https://www.youtube.com/redirect?event=video_description&q=https%3A%2F%2Fdocs.rs%2Frustls%3Futm_source%3Dyt
- Wiki note: https://en.wikipedia.org/wiki/Rust_(programming_language).
- Follow me on X: https://x.com/builder_dev?s=20
- Self link ignored: https://youtu.be/vidSELF0001
- Short link: www.bit.ly/demo-kit,
";
    let refs = extract_description_references_for_video(desc, Some("vidSELF0001"));

    // Self link excluded, Cursor deduped to 1
    assert!(!refs.iter().any(|r| r.url.contains("vidSELF0001")));
    assert_eq!(refs.iter().filter(|r| r.domain == "cursor.com").count(), 1);

    // CodeRepo keeps `ref=main` on GitHub while stripping utm_*
    let uv = refs
        .iter()
        .find(|r| r.domain == "github.com")
        .unwrap_or_else(|| panic!("expected github repo reference"));
    assert_eq!(uv.kind, ReferenceLinkKind::CodeRepo);
    assert_eq!(uv.url, "https://github.com/astral-sh/uv?ref=main");
    assert_eq!(uv.label, "Open source CLI");

    // AppStore Markdown link extracts exact anchor label and strips `si`
    let app = refs
        .iter()
        .find(|r| r.domain == "apps.apple.com")
        .unwrap_or_else(|| panic!("expected App Store reference"));
    assert_eq!(app.kind, ReferenceLinkKind::AppStore);
    assert_eq!(app.label, "Focus Timer");
    assert!(!app.url.contains("si="));

    // Cursor strips utm_* and non-repo `ref=`
    let cursor = refs
        .iter()
        .find(|r| r.domain == "cursor.com")
        .unwrap_or_else(|| panic!("expected cursor reference"));
    assert_eq!(cursor.kind, ReferenceLinkKind::ProductOrTool);
    assert_eq!(cursor.label, "Cursor IDE");
    assert_eq!(cursor.url, "https://www.cursor.com");

    // YouTube redirect unwrapped and utm stripped
    let docs = refs
        .iter()
        .find(|r| r.domain == "docs.rs")
        .unwrap_or_else(|| panic!("expected unwrapped docs.rs link"));
    assert_eq!(docs.url, "https://docs.rs/rustls");

    // Balanced parentheses preserved while trailing period trimmed
    let wiki = refs
        .iter()
        .find(|r| r.domain == "en.wikipedia.org")
        .unwrap_or_else(|| panic!("expected wikipedia link"));
    assert_eq!(
        wiki.url,
        "https://en.wikipedia.org/wiki/Rust_(programming_language)"
    );

    // Bare www. shortlink normalized to https:// and categorized as ShortLink
    let short = refs
        .iter()
        .find(|r| r.domain == "bit.ly")
        .unwrap_or_else(|| panic!("expected bit.ly link"));
    assert_eq!(short.kind, ReferenceLinkKind::ShortLink);
    assert_eq!(short.url, "https://www.bit.ly/demo-kit");

    // Category ordering: CodeRepo < AppStore < ProductOrTool < ShortLink < VideoOrSocial
    let ranks: Vec<u8> = refs.iter().map(|r| r.kind.sort_rank()).collect();
    let mut sorted_ranks = ranks.clone();
    sorted_ranks.sort_unstable();
    assert_eq!(ranks, sorted_ranks);
}

#[test]
fn extract_description_references_handles_multibyte_cjk_and_4byte_utf8_boundaries_without_panic() {
    let four_byte = char::from_u32(0x1F680).unwrap_or('X');
    let mut desc = format!(
        "本期视频完整拆解本地优先架构（没有任何云端依赖）\n\
         • 开源仓库：https://github.com/outspike/outspike?utm_source=yt\n\
         — 官方网站 — www.cursor.com/?ref=cn\n\
         【工具下载】[桌面客户端](https://zed.dev/download?si=123)\n\
         日本語テスト行：これはリンクなしの長い説明文です。\n\
         한국어 설명 텍스트 줄입니다 — 경계 테스트\n\
         {four_byte}{four_byte} Launch link: HTTP://DOCS.RS/gpui/latest\n"
    );
    // Sweep every possible prefix byte offset (1..=16) with 2-byte, 3-byte, and 4-byte codepoints
    for n in 1..=16 {
        desc.push_str(&"é".repeat(n));
        desc.push('\n');
        desc.push_str(&"中".repeat(n));
        desc.push('\n');
        desc.push_str(&four_byte.to_string().repeat(n));
        desc.push('\n');
    }

    let refs = extract_description_references_for_video(&desc, Some("vid_cjk_01"));
    assert_eq!(refs.len(), 4);
    assert_eq!(refs[0].url, "https://github.com/outspike/outspike");
    assert_eq!(refs[0].label, "开源仓库");
    assert!(refs.iter().any(|r| r.url == "https://www.cursor.com"));
    assert!(
        refs.iter()
            .any(|r| r.url == "https://zed.dev/download" && r.label == "桌面客户端")
    );
    assert!(refs.iter().any(|r| r.url == "http://docs.rs/gpui/latest"));
}

#[test]
fn single_video_source_dossier_includes_full_chapter_transcript_peaks_links_and_is_tool_agnostic() {
    let desc = "\
00:00 Problem Setup
03:00 Architecture Deep Dive
08:00 Cost Breakdown

Repo: https://github.com/outspike/demo-agent
Docs: https://cursor.com/?utm_source=yt
";
    let video = sample_video(
        "vidDOSS0001",
        "Local AI Agent Benchmark",
        desc,
        240_000,
        6_667,
    );

    let transcript = vec![
        TranscriptSegment::new(
            0.0,
            12.0,
            "Here is the exact latency benchmark after 30 days.",
        ),
        TranscriptSegment::new(
            185.0,
            15.0,
            "We replaced the cloud queue with local SQLite WAL.",
        ),
        TranscriptSegment::new(
            490.0,
            14.0,
            "Total monthly server bill dropped from $1,200 to $19.",
        ),
    ];
    let comments = vec![
        HotComment {
            comment_id: "c1".to_owned(),
            author: "dev_lin".to_owned(),
            text:
                "How do you handle concurrent writes on SQLite at 03:05? Can you make a follow up?"
                    .to_owned(),
            like_count: 180,
            reply_count: 9,
            published_at: "2026-12-22".to_owned(),
        },
        HotComment {
            comment_id: "c2".to_owned(),
            author: "ops_ray".to_owned(),
            text: "You forgot to mention backup snapshots and cold start memory overhead."
                .to_owned(),
            like_count: 95,
            reply_count: 6,
            published_at: "2026-12-22".to_owned(),
        },
    ];

    let buckets: Vec<HeatmapBucket> = (0..12)
        .map(|i| HeatmapBucket {
            start_sec: f64::from(i) * 60.0,
            duration_sec: 60.0,
            intensity: if i == 3 {
                0.96
            } else if i == 8 {
                0.82
            } else {
                0.20
            },
        })
        .collect();
    let heatmap = HeatmapCurve {
        source: HeatmapSource::MacroMarkersListEntity,
        peak_windows: detect_retention_peaks(&buckets),
        buckets,
    };
    let forensics = VideoForensicsExt {
        video_id: video.video_id.clone(),
        chapters: Vec::new(),
        comment_insights: CommentInsights::default(),
        heatmap: Some(heatmap),
        storyboard: None,
        sponsor_segments: Vec::new(),
        pacing: None,
        production_hints: Vec::new(),
        fetched_at_unix: 1_766_400_000,
    };

    let dossier = build_source_dossier(
        &[SourceDossierInput {
            outlier: video,
            materials: Some(TeardownMaterials {
                video_id: "vidDOSS0001".to_owned(),
                comments,
                transcript,
                fetched_at_unix: 1_766_400_000,
            }),
            forensics: Some(forensics),
            study_note: Some(VideoStudyNote {
                video_id: "vidDOSS0001".to_owned(),
                workflow_status: StudyWorkflowStatus::Adaptable,
                takeaway_note: "Verify SQLite WAL benchmark claim".to_owned(),
                tags: vec!["sqlite".to_owned()],
                updated_at_unix: 1_766_400_100,
            }),
        }],
        1_766_400_200,
    )
    .unwrap_or_else(|e| panic!("single dossier build failed: {e}"));

    assert_eq!(dossier.schema_version, SOURCE_DOSSIER_SCHEMA_VERSION);
    assert_eq!(dossier.scope, DossierScope::Single);
    assert_eq!(dossier.video_count, 1);
    assert!(dossier.cross_source_synthesis.is_none());

    let src = &dossier.sources[0];
    assert_eq!(src.metrics.views_per_hour, 6_667);
    assert_eq!(src.chapters.len(), 3);
    assert_eq!(src.transcript_sections.len(), 3);
    assert_eq!(
        src.transcript_sections[1].chapter_title,
        "Architecture Deep Dive"
    );
    assert_eq!(src.description_references.len(), 2);
    assert_eq!(src.retention_peaks.len(), 2);
    assert!(
        src.retention_peaks[0]
            .verbatim_quote
            .as_deref()
            .is_some_and(|q| q.contains("local SQLite WAL"))
    );
    assert_eq!(src.audience_questions_and_debates.len(), 2);

    let md_en = render_source_dossier_markdown(&dossier, Locale::En);
    assert!(md_en.contains("outspike.source_dossier.v1"));
    assert!(md_en.contains("6.7K/h"));
    assert!(md_en.contains("https://github.com/outspike/demo-agent"));
    assert!(md_en.contains("Architecture Deep Dive"));
    assert!(md_en.contains("Total monthly server bill dropped from $1,200 to $19."));
    assert!(md_en.contains("You forgot to mention backup snapshots"));
    // Tool-agnostic check: zero downstream prompt directives or narrative template lock-in
    assert!(!md_en.contains("Required Deliverables"));
    assert!(!md_en.contains("Act 1"));
    for loc in Locale::ALL {
        let md_loc = render_source_dossier_markdown(&dossier, loc);
        assert!(md_loc.contains("outspike.source_dossier.v1"));
        assert!(!contains_forbidden_emoji(&md_loc));
    }

    let json_str = serialize_source_dossier_json(&dossier)
        .unwrap_or_else(|e| panic!("dossier json serialize failed: {e}"));
    let roundtrip: SourceDossier = serde_json::from_str(&json_str)
        .unwrap_or_else(|e| panic!("dossier json roundtrip failed: {e}"));
    assert_eq!(roundtrip.video_count, 1);
    assert_eq!(roundtrip.sources[0].metrics.views_per_hour, 6_667);
}

#[test]
fn multi_source_dossier_merges_shared_links_pain_points_and_rejects_out_of_bounds_counts() {
    // 0 videos -> error
    assert!(build_source_dossier(&[], 1_766_400_000).is_err());

    let v1 = sample_video(
        "vidM0000001",
        "Cursor vs Windsurf Speed Test",
        "00:00 Start\n04:00 Test\nTool: https://cursor.com/?utm_source=a\nRepo: https://github.com/org/bench",
        180_000,
        5_000,
    );
    let v2 = sample_video(
        "vidM0000002",
        "Real Cost of Cursor AI Agents",
        "00:00 Hook\n05:00 Pricing\nCursor: https://www.cursor.com/\nBilling: https://stripe.com/pricing",
        360_000,
        10_000,
    );

    let c1 = vec![HotComment {
        comment_id: "mc1".to_owned(),
        author: "user_a".to_owned(),
        text: "What about context pricing and token limits on large monorepos?".to_owned(),
        like_count: 150,
        reply_count: 7,
        published_at: "2026-12-22".to_owned(),
    }];
    let c2 = vec![HotComment {
        comment_id: "mc2".to_owned(),
        author: "user_b".to_owned(),
        text: "You forgot to measure real monthly pricing and token limits for teams.".to_owned(),
        like_count: 240,
        reply_count: 12,
        published_at: "2026-12-22".to_owned(),
    }];

    let multi = build_source_dossier(
        &[
            SourceDossierInput {
                outlier: v1,
                materials: Some(TeardownMaterials {
                    video_id: "vidM0000001".to_owned(),
                    comments: c1,
                    transcript: vec![TranscriptSegment::new(0.0, 10.0, "Source one transcript.")],
                    fetched_at_unix: 1_766_400_000,
                }),
                forensics: None,
                study_note: None,
            },
            SourceDossierInput {
                outlier: v2,
                materials: Some(TeardownMaterials {
                    video_id: "vidM0000002".to_owned(),
                    comments: c2,
                    transcript: vec![TranscriptSegment::new(0.0, 10.0, "Source two transcript.")],
                    fetched_at_unix: 1_766_400_000,
                }),
                forensics: None,
                study_note: None,
            },
        ],
        1_766_400_500,
    )
    .unwrap_or_else(|e| panic!("multi dossier build failed: {e}"));

    assert_eq!(multi.scope, DossierScope::MultiSource);
    assert_eq!(multi.video_count, 2);
    let syn = multi
        .cross_source_synthesis
        .as_ref()
        .unwrap_or_else(|| panic!("expected cross_source_synthesis"));
    assert_eq!(syn.metrics_summary.max_views_per_hour, 10_000);
    assert_eq!(syn.shared_references.len(), 1);
    assert_eq!(syn.shared_references[0].domain, "cursor.com");
    assert_eq!(syn.shared_references[0].source_video_ids.len(), 2);
    assert_eq!(syn.all_unique_references.len(), 3);
    assert_eq!(syn.shared_pain_points.len(), 2);
    assert!(
        syn.shared_pain_point_keywords
            .iter()
            .any(|k| k == "pricing" || k == "token" || k == "limits")
    );

    let md = render_source_dossier_markdown(&multi, Locale::En);
    assert!(md.contains("Cross-Source Dossier (2 Videos)"));
    assert!(md.contains("Links Cited Across Multiple Sources"));
    assert!(md.contains("Source one transcript."));
    assert!(md.contains("Source two transcript."));
    for loc in Locale::ALL {
        let md_loc = render_source_dossier_markdown(&multi, loc);
        assert!(md_loc.contains("vidM0000001"));
        assert!(md_loc.contains("vidM0000002"));
        assert!(!contains_forbidden_emoji(&md_loc));
    }

    // 6 distinct videos -> rejected cleanly
    let six: Vec<SourceDossierInput> = (1..=6)
        .map(|i| SourceDossierInput {
            outlier: sample_video(&format!("vidX000000{i}"), "Title", "", 10_000, 500),
            materials: None,
            forensics: None,
            study_note: None,
        })
        .collect();
    assert!(build_source_dossier(&six, 1_766_400_500).is_err());
}

#[test]
fn heading_above_url_unchaptered_transcript_and_discovery_reports_render_zero_emoji() {
    use crate::{
        briefing::{
            ScanDiscoveryReport, WatchlistHotReport, render_scan_discovery_markdown,
            render_watchlist_hot_markdown,
        },
        models::{RadarMode, SortBy, WatchlistDurationMode},
    };

    let desc = "Try Raycast Launcher:\nhttps://raycast.com/?utm_source=yt\n\n";
    let refs = extract_description_references(desc);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].label, "Try Raycast Launcher");
    assert_eq!(refs[0].url, "https://raycast.com");

    // Unchaptered video keeps complete verbatim transcript in a single section without truncation
    let bare = sample_video("vidUNCH0001", "Unchaptered Deep Dive", desc, 90_000, 2_500);
    let segs = vec![
        TranscriptSegment::new(0.0, 10.0, "Line one opening."),
        TranscriptSegment::new(620.0, 12.0, "Line two late ending takeaway."),
    ];
    let dossier = build_source_dossier(
        &[SourceDossierInput {
            outlier: bare.clone(),
            materials: Some(TeardownMaterials {
                video_id: bare.video_id.clone(),
                comments: Vec::new(),
                transcript: segs,
                fetched_at_unix: 1_766_400_000,
            }),
            forensics: None,
            study_note: None,
        }],
        1_766_400_000,
    )
    .unwrap_or_else(|e| panic!("unchaptered dossier failed: {e}"));
    assert_eq!(dossier.sources[0].transcript_sections.len(), 1);
    assert_eq!(dossier.sources[0].transcript_sections[0].segments.len(), 2);
    let md = render_source_dossier_markdown(&dossier, Locale::En);
    assert!(md.contains("Line two late ending takeaway."));
    assert!(!contains_forbidden_emoji(&md));

    // WatchlistHotReport & ScanDiscoveryReport Markdown rendering in EN & ZH
    let wl_report = WatchlistHotReport {
        platform: PLATFORM_YOUTUBE.to_owned(),
        data_source: "cache_offline".to_owned(),
        days: 5,
        group: Some("AI & Dev".to_owned()),
        duration_mode: WatchlistDurationMode::LongformOnly,
        sort_by: SortBy::ViewsPerHour,
        tracked_channel_count: 3,
        video_count: 1,
        quota_units_spent: 0,
        rss_probed_channels: 0,
        rss_failed_channels: Vec::new(),
        videos: vec![bare.clone()],
        generated_at_unix: 1_766_400_000,
    };
    let scan_report = ScanDiscoveryReport {
        platform: PLATFORM_YOUTUBE.to_owned(),
        target_input: "tech_ai".to_owned(),
        target_kind: "pack".to_owned(),
        pack_id: "tech_ai".to_owned(),
        pack_name: "Tech, AI & Coding".to_owned(),
        mode: RadarMode::FreshBreakout,
        days: 7,
        search_order: crate::models::SearchOrder::ViewCount,
        include_long: false,
        sort_by: SortBy::ViewsPerHour,
        from_cache: true,
        data_source: "cache_offline".to_owned(),
        quota_units_spent: 0,
        video_count: 1,
        videos: vec![bare],
        generated_at_unix: 1_766_400_000,
    };
    for loc in Locale::ALL {
        let wl_md = render_watchlist_hot_markdown(&wl_report, loc);
        let sc_md = render_scan_discovery_markdown(&scan_report, loc);
        assert!(wl_md.contains("vidUNCH0001"));
        assert!(sc_md.contains("vidUNCH0001"));
        assert!(!contains_forbidden_emoji(&wl_md));
        assert!(!contains_forbidden_emoji(&sc_md));
    }

    // Bracketed timestamp line + balanced-parenthesis Markdown link + HTML-escaped YouTube redirect
    let desc_tricky = "[02:15] Check https://cursor.com/?utm_source=yt and [Rust Wiki](https://en.wikipedia.org/wiki/Rust_(programming_language)) plus https://www.youtube.com/redirect?event=video_description&amp;q=https%3A%2F%2Fgithub.com%2Foutspike%2Fcore%3Ftab%3Dreadme";
    let tricky_refs = extract_description_references(desc_tricky);
    assert_eq!(
        tricky_refs.len(),
        3,
        "expected all 3 links extracted cleanly: {tricky_refs:?}"
    );
    assert!(tricky_refs.iter().any(|r| r.url == "https://cursor.com"));
    assert!(
        tricky_refs
            .iter()
            .any(|r| r.url == "https://en.wikipedia.org/wiki/Rust_(programming_language)")
    );
    assert!(
        tricky_refs
            .iter()
            .any(|r| r.url == "https://github.com/outspike/core?tab=readme")
    );
}
