use super::tab_comments::escape_markdown_literal;
use super::{
    FILM_STRIP_BIN_COUNT, InspectorTab, build_film_study_strip_bins, build_upload_chart_bars,
    filter_transcript_segments, format_raw_transcript, youtube_url_at_seconds,
};
use outspike_core::{
    forensics::{CommentInsights, CommentQuote, CommentTimeAnchor, VideoChapter},
    i18n::Locale,
    models::{ChannelRecentUpload, ContentStyle, SourceMode, TranscriptSegment, VideoOutlier},
    retention::{HeatmapBucket, HeatmapCurve, HeatmapSource},
};

fn make_outlier_with_uploads(uploads: Vec<ChannelRecentUpload>) -> VideoOutlier {
    VideoOutlier {
        video_id: "vid_spike".to_owned(),
        url: "https://www.youtube.com/watch?v=vid_spike".to_owned(),
        title: "Adobe Charged Him to Cancel".to_owned(),
        description: "FTC complaint breakdown".to_owned(),
        channel_id: "UC_pete".to_owned(),
        channel_title: "Rough Cut Pete".to_owned(),
        channel_handle: "@roughcutpete".to_owned(),
        channel_url: "https://www.youtube.com/@roughcutpete".to_owned(),
        published_at: "2026-11-20".to_owned(),
        age_days: 28.0,
        age_hours: 672.0,
        duration_sec: 969,
        duration_fmt: "16:09".to_owned(),
        views: 1_890_000,
        likes: 77_400,
        comments: 3_100,
        views_per_day: 67_500,
        views_per_hour: 2_813,
        thumbnail_url: "https://i.ytimg.com/vi/vid_spike/hqdefault.jpg".to_owned(),
        local_thumb_path: None,
        pack_id: "biz_finance".to_owned(),
        lane_label: "Biz & Forensics".to_owned(),
        matched_query: "the hidden business model of".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs: 10_500,
        channel_video_count: 32,
        median_views: 7_660,
        recent_longform_count: 15,
        outlier_multiplier: 246.7,
        velocity_multiplier: 246.7,
        views_to_subs: 180.0,
        is_consistent_winner: false,
        effective_outlier_score: 246.7,
        teardown_priority_score: 290.0,
        recent_uploads: uploads,
        is_bookmarked: false,
    }
}

#[test]
fn upload_chart_bars_orders_chronologically_and_highlights_target_outlier() {
    let fallback_outlier = make_outlier_with_uploads(Vec::new());
    let two_bars = build_upload_chart_bars(&fallback_outlier, Locale::En);
    assert_eq!(two_bars.len(), 2);
    assert!(!two_bars[0].is_target_outlier);
    assert_eq!(two_bars[0].video_id, None);
    assert!(two_bars[1].is_target_outlier);
    assert_eq!(two_bars[1].video_id.as_deref(), Some("vid_spike"));

    let mut fifteen: Vec<ChannelRecentUpload> = (1..=15)
        .map(|i| ChannelRecentUpload {
            video_id: format!("vid_base_{i}"),
            title: format!("Baseline Upload {i}"),
            views: 6_000 + (i as u64 * 100),
            duration_sec: 640,
            published_at: format!("2026-11-{i:02}"),
        })
        .collect();
    fifteen.reverse();

    let outlier = make_outlier_with_uploads(fifteen);
    let bars = build_upload_chart_bars(&outlier, Locale::En);
    assert_eq!(bars.len(), 15);
    assert_eq!(bars[0].slot_label.as_ref(), "#1");
    assert_eq!(bars[0].video_id.as_deref(), Some("vid_base_2"));
    assert_eq!(bars[14].slot_label.as_ref(), "#15");
    assert_eq!(bars[14].video_id.as_deref(), Some("vid_spike"));
    assert_eq!(bars.iter().filter(|b| b.is_target_outlier).count(), 1);
    assert!(bars[14].is_target_outlier);
    assert!((bars[14].views - 1_890_000.0).abs() < f64::EPSILON);
}

#[test]
fn youtube_url_at_seconds_formats_exact_timestamp_query() {
    assert_eq!(
        youtube_url_at_seconds("dQw4w9WgXcQ", 522),
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=522s"
    );
    assert_eq!(
        youtube_url_at_seconds(" vid_spike ", 0),
        "https://www.youtube.com/watch?v=vid_spike&t=0s"
    );
}

#[test]
fn transcript_filter_and_raw_export_isolate_golden_hook_cleanly() {
    let segs = vec![
        TranscriptSegment::new(0.0, 7.0, "When Mark clicked Cancel Plan on Creative Cloud."),
        TranscriptSegment::new(14.0, 9.0, "A red popup demanded $294.80 termination fee."),
        TranscriptSegment::new(68.0, 10.0, "Open page 41 of the FTC complaint filing."),
    ];

    let (hook_all, full_all) = filter_transcript_segments(&segs, "");
    assert_eq!(hook_all.len(), 2);
    assert_eq!(full_all.len(), 3);

    let (hook_ftc, full_ftc) = filter_transcript_segments(&segs, "FTC");
    assert_eq!(hook_ftc.len(), 0);
    assert_eq!(full_ftc.len(), 1);
    assert_eq!(full_ftc[0].timestamp_label(), "01:08");

    let (hook_ts, full_ts) = filter_transcript_segments(&segs, "01:05");
    assert_eq!(hook_ts.len(), 0);
    assert_eq!(full_ts.len(), 1);
    assert_eq!(full_ts[0].timestamp_label(), "01:08");

    let raw = format_raw_transcript(&segs);
    assert!(raw.contains("[00:00] When Mark clicked Cancel Plan"));
    assert!(raw.contains("[01:08] Open page 41 of the FTC complaint filing."));

    let escaped = escape_markdown_literal("Great *hook* at <02:14> #1!");
    assert!(escaped.contains("\\*hook\\*"));
    assert!(escaped.contains("\\<02:14\\>"));

    assert_eq!(
        InspectorTab::from_index(InspectorTab::Prompt.index()),
        InspectorTab::Prompt
    );
}

#[test]
fn film_study_strip_bins_align_heatmap_chapters_and_comment_hotspots() {
    let curve = HeatmapCurve {
        source: HeatmapSource::MacroMarkersListEntity,
        buckets: vec![
            HeatmapBucket {
                start_sec: 0.0,
                duration_sec: 150.0,
                intensity: 0.35,
            },
            HeatmapBucket {
                start_sec: 150.0,
                duration_sec: 150.0,
                intensity: 0.94,
            },
            HeatmapBucket {
                start_sec: 300.0,
                duration_sec: 300.0,
                intensity: 0.40,
            },
        ],
        peak_windows: Vec::new(),
    };
    let chapters = vec![
        VideoChapter {
            start_sec: 0,
            end_sec: Some(180),
            title: "Opening Hook".to_owned(),
        },
        VideoChapter {
            start_sec: 180,
            end_sec: Some(600),
            title: "Pricing Reveal".to_owned(),
        },
    ];
    let insights = CommentInsights {
        timestamp_anchors: vec![CommentTimeAnchor {
            bucket_start_sec: 210,
            anchor_sec: 210,
            mention_count: 5,
            total_likes: 320,
            sample_quotes: vec![CommentQuote {
                comment_id: "c_quote_1".to_owned(),
                author: "indie_kai".to_owned(),
                like_count: 180,
                reply_count: 4,
                excerpt: "03:30 chart explains everything!".to_owned(),
            }],
        }],
        demand_signals: Vec::new(),
    };

    let bins = build_film_study_strip_bins(600, Some(&curve), &chapters, &insights);
    assert_eq!(bins.len(), FILM_STRIP_BIN_COUNT);
    assert!(bins[0].is_chapter_start);
    assert_eq!(bins[0].chapter_title.as_deref(), Some("Opening Hook"));
    assert!(bins[12].is_chapter_start);
    assert_eq!(bins[12].chapter_title.as_deref(), Some("Pricing Reveal"));
    assert!(bins[14].intensity >= 0.93);
    assert_eq!(bins[14].comment_mentions, 5);
    assert_eq!(bins[14].comment_likes, 320);
    assert_eq!(bins[14].comment_author.as_deref(), Some("indie_kai"));
}
