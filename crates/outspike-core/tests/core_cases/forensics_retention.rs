//! Domain tests for description chapters, timedtext/WebVTT transcript parsers & 45s Golden Hook,
//! comment insights, `Most Replayed` dual-path heatmap/peaks/storyboard/pacing, and lazy HTTP forensics degradation.

use crate::{TestResult, sample_outlier};
use outspike_core::{
    i18n::Locale,
    models::{ContentStyle, HotComment, PromptTemplateKind, TeardownMaterials, TranscriptSegment},
    prompt_builder::{PromptContext, build_forensic_prompt},
    transcript::{
        choose_best_caption_track, extract_caption_tracks_from_html, parse_timedtext_json3,
        parse_timedtext_xml, parse_webvtt, partition_golden_hook,
    },
    youtube_api::build_proxied_agent,
};
use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
};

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
fn transcript_srv3_cjk_rolling_vtt_timedtext_429_and_lis_chapters_regressions_pass() -> TestResult {
    use outspike_core::{
        CoreError,
        forensics::parse_description_chapters,
        transcript::{
            decode_xml_caption_text, extract_caption_tracks_from_html,
            fetch_video_transcript_with_watch_base, finalize_and_split_golden_hook,
            is_valid_youtube_video_id, parse_webvtt, sort_subtitle_candidates,
        },
    };
    use std::path::PathBuf;

    // 1. SRV3 per-character `<s>` tags must NOT insert spaces between CJK characters
    let srv3 = "<p t=\"1000\" d=\"2500\"><s>今</s><s t=\"180\">天</s><s>拆</s><s>解</s></p>";
    assert_eq!(decode_xml_caption_text(srv3), "今天拆解");

    // 2. Rolling 2-line YouTube auto-sub WebVTT deduplicates repeated karaoke lines
    let rolling_vtt = "\
WEBVTT

00:00:01.000 --> 00:00:03.000
This solo app makes fifty grand

00:00:03.000 --> 00:00:05.500
This solo app makes fifty grand
with zero paid marketing

00:00:05.500 --> 00:00:08.000
with zero paid marketing
and one SQLite file
";
    let vtt_segs = parse_webvtt(rolling_vtt)?;
    assert_eq!(vtt_segs.len(), 3);
    assert_eq!(vtt_segs[0].text, "This solo app makes fifty grand");
    assert_eq!(vtt_segs[1].text, "with zero paid marketing");
    assert_eq!(vtt_segs[2].text, "and one SQLite file");

    // 3. Overlapping `timedtext` display durations straddling `45.0s` stay strictly monotonic
    let split_segs = finalize_and_split_golden_hook(vec![
        (42.0, 6.0, "first cue before forty four".to_owned()),
        (
            44.0,
            4.0,
            "second cue crossing forty five boundary".to_owned(),
        ),
    ]);
    for pair in split_segs.windows(2) {
        assert!(
            pair[0].start_sec <= pair[1].start_sec,
            "non-monotonic split timestamps: {split_segs:?}"
        );
    }

    // 4. `extract_caption_tracks_from_html` skips earlier text mentions of `"captionTracks"`
    let html_with_mention = r#"<html><title>Debugging "captionTracks" [2026]</title><script>var p={"captionTracks":[{"baseUrl":"/api/timedtext?v=dQw4w9WgXcQ","languageCode":"en"}]};</script></html>"#;
    let tracks = extract_caption_tracks_from_html(html_with_mention)?;
    assert_eq!(tracks.len(), 1);

    // 5. LIS description chapter parser ignores an early out-of-order teaser timestamp
    let desc = "\
00:00 Hook
19:30 Jump to final GitHub repo
01:30 Problem Setup
04:20 Architecture
09:10 Live Benchmark
15:00 Takeaways";
    let chapters = parse_description_chapters(desc, Some(1_200));
    assert_eq!(chapters.len(), 5);
    assert_eq!(chapters[1].start_sec, 90);

    // 6. `video_id` allowlist rejects traversal/template injection while accepting `-`-prefixed 11-char IDs
    assert!(is_valid_youtube_video_id("-Y7_abc1234"));
    assert!(!is_valid_youtube_video_id("../evil"));
    assert!(!is_valid_youtube_video_id("abc%(ext)s"));

    // 7. Subtitle candidate sorting deterministically prefers preferred-lang manual `.json3` over `.en.vtt`
    let mut paths = vec![
        PathBuf::from("/tmp/sub.en.vtt"),
        PathBuf::from("/tmp/sub.zh-Hans.vtt"),
        PathBuf::from("/tmp/sub.zh-Hans.json3"),
    ];
    sort_subtitle_candidates(&mut paths, "zh");
    assert_eq!(
        paths[0].file_name().and_then(|s| s.to_str()),
        Some("sub.zh-Hans.json3")
    );

    // 8. HTTP 429 on `/api/timedtext` returns `CoreError::Http` (never `TranscriptUnavailable`)
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let server = std::thread::spawn(move || {
        for idx in 0..3 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let (status, body) = if idx == 0 {
                    (
                        "200 OK",
                        r#"<html><script>{"captionTracks":[{"baseUrl":"/api/timedtext?v=-Y7_abc1234","languageCode":"en"}]}</script></html>"#,
                    )
                } else {
                    ("429 Too Many Requests", "<html>Too Many Requests</html>")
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
    let agent = build_proxied_agent("none")?;
    let base = format!("http://{addr}");
    let bundle =
        fetch_video_transcript_with_watch_base(&agent, &base, "-Y7_abc1234", "en", "none", false);
    let _ = server.join();
    assert!(bundle.watch_html.is_some());
    assert!(
        matches!(bundle.transcript, Err(CoreError::Http { ref endpoint, .. }) if endpoint == "timedtext"),
        "expected CoreError::Http on timedtext 429 so negative cache is not poisoned, got {:?}",
        bundle.transcript
    );

    // 9. SSRF host-allowlist guard rejects RFC 3986 `userinfo@` confusion, protocol-relative URLs, and untrusted storyboard hosts
    let ssrf_listener = TcpListener::bind("127.0.0.1:0")?;
    let ssrf_addr = ssrf_listener.local_addr()?;
    let ssrf_server = std::thread::spawn(move || {
        for idx in 0..2 {
            if let Ok((mut stream, _)) = ssrf_listener.accept() {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf);
                let body = if idx == 0 {
                    r#"<html><script>{"captionTracks":[{"baseUrl":"http://youtube.com:80@127.0.0.1:9/secret","languageCode":"en"}]}</script></html>"#
                } else {
                    r#"<html><script>{"captionTracks":[{"baseUrl":"//evil.example/timedtext","languageCode":"en"}]}</script></html>"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });
    let ssrf_base = format!("http://{ssrf_addr}");
    let userinfo_bundle = fetch_video_transcript_with_watch_base(
        &agent,
        &ssrf_base,
        "-Y7_abc1234",
        "en",
        "none",
        false,
    );
    assert!(matches!(
        userinfo_bundle.transcript,
        Err(CoreError::InvalidInput(_))
    ));
    let proto_rel_bundle = fetch_video_transcript_with_watch_base(
        &agent,
        &ssrf_base,
        "-Y7_abc1234",
        "en",
        "none",
        false,
    );
    let _ = ssrf_server.join();
    assert!(matches!(
        proto_rel_bundle.transcript,
        Err(CoreError::InvalidInput(_))
    ));

    assert!(
        outspike_core::retention::parse_storyboard_spec_string(
            "https://ytimg.com:443@127.0.0.1:9000/sb/v1/L$L/$N.jpg|160#90#20#5#4#30000#M$M#rs$SIG"
        )
        .is_none(),
        "storyboard spec must reject userinfo@ authority confusion"
    );
    assert!(
        outspike_core::retention::parse_storyboard_spec_string(
            "https://evil.example/sb/v1/L$L/$N.jpg|160#90#20#5#4#30000#M$M#rs$SIG"
        )
        .is_none(),
        "storyboard spec must reject untrusted CDN hosts"
    );

    Ok(())
}
