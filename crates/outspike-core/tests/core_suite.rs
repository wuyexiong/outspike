//! Single-binary integration test suite for `outspike-core`.
//!
//! Cargo compiles every `.rs` file directly inside `tests/` into a separate executable, so
//! `core_suite.rs` remains the sole top-level entry point and shares common fixture helpers across
//! focused domain test modules in `core_cases/`:
//! - `direct_scout_proxy`: OS proxy parsers (`scutil`, WinINET), 50-video batching, Quick Search
//!   target routing, direct single-video/`@handle` channel scout, and Creator Lab DNA fetch.
//! - `forensics_retention`: description chapters, timedtext/WebVTT transcript parsers & 45s Golden
//!   Hook, comment insights, `Most Replayed` heatmap/storyboard/pacing, and lazy HTTP degradation.
//! - `funnel_modes`: 4-stage deep-mining funnel, 24h Fresh Breakout mode, `SearchOrder` cache
//!   isolation, `include_long`, and `velocity_multiplier` scoring.
//! - `prompts_models`: 4 bilingual AI prompt templates, full chaptered transcript injection,
//!   legacy `VideoOutlier`/`NichePack` JSON fallbacks, Top-45 VPH guardrail, and quota estimator.
//! - `scoring_presets`: duration/view formatting, VPH hourly velocity boundaries, Shorts/paid-ad
//!   guards, 15-upload median & streak rescue, built-in Niche Packs, and RFC 4180 CSV/JSON export.
//! - `watchlist_creator`: Watchlist RSS XML parser, 0-quota RSS fast scan, 50-upload deep refresh,
//!   curated 80-channel seed catalog, and Watchlist SNR channel health diagnostics.

mod core_cases;

use outspike_core::{
    models::{ChannelRecentUpload, ContentStyle, SourceMode, VideoOutlier},
    niche_presets::PACK_INDIE_SAAS,
};
use std::sync::Arc;

/// Standard error-returning test alias shared across `core_cases` modules.
pub(crate) type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Builds a deterministic baseline [`VideoOutlier`] fixture for scoring, filter, export,
/// Watchlist health, retention cross-binding, and bilingual prompt tests.
pub(crate) fn sample_outlier(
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
