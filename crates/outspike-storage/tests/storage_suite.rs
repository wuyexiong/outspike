mod storage_cases;

use outspike_core::{
    models::{ChannelRecentUpload, ContentStyle, SourceMode, VideoOutlier},
    niche_presets::PACK_INDIE_SAAS,
};
use std::sync::Arc;

pub(crate) type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(crate) fn make_test_outlier(
    video_id: &str,
    channel_id: &str,
    thumb_url: &str,
) -> Arc<VideoOutlier> {
    Arc::new(VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: format!("Outlier Case Study {video_id}"),
        description: "Forensic teardown sample".to_owned(),
        channel_id: channel_id.to_owned(),
        channel_title: "Rough Cut Pete".to_owned(),
        channel_handle: "@roughcutpete".to_owned(),
        channel_url: "https://www.youtube.com/@roughcutpete".to_owned(),
        published_at: "2026-12-10".to_owned(),
        age_days: 7.0,
        age_hours: 168.0,
        duration_sec: 969,
        duration_fmt: "16:09".to_owned(),
        views: 1_890_000,
        likes: 74_000,
        comments: 4_100,
        views_per_day: 270_000,
        views_per_hour: 11_250,
        thumbnail_url: thumb_url.to_owned(),
        local_thumb_path: None,
        pack_id: PACK_INDIE_SAAS.to_owned(),
        lane_label: "Indie SaaS & Apps".to_owned(),
        matched_query: "how this simple app makes month".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs: 10_500,
        channel_video_count: 19,
        median_views: 7_660,
        recent_longform_count: 12,
        outlier_multiplier: 246.74,
        velocity_multiplier: 246.74,
        views_to_subs: 180.0,
        is_consistent_winner: false,
        effective_outlier_score: 246.74,
        teardown_priority_score: 283.75,
        recent_uploads: vec![ChannelRecentUpload {
            video_id: "b1".to_owned(),
            title: "Earlier upload".to_owned(),
            views: 7_660,
            duration_sec: 610,
            published_at: "2026-11-20".to_owned(),
        }],
        is_bookmarked: false,
    })
}
