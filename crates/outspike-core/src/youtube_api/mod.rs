mod batch;
mod client;
mod direct_lookup;
mod funnel;
mod proxy;
mod watchlist_rss;
mod watchlist_sync;

use std::time::Duration;

pub const YOUTUBE_API_BASE: &str = "https://www.googleapis.com/youtube/v3";
pub const YOUTUBE_CHANNEL_RSS_BASE: &str = "https://www.youtube.com/feeds/videos.xml";
pub const GOOGLE_GENERATE_204_URL: &str = "https://www.googleapis.com/generate_204";
pub const DEFAULT_LOCAL_PROXY: &str = "http://127.0.0.1:7897";

pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const GLOBAL_TIMEOUT: Duration = Duration::from_secs(25);
pub(super) const SYSTEM_PROXY_CACHE_TTL: Duration = Duration::from_secs(60);

pub use ureq::Agent as HttpAgent;

pub use self::{
    client::{
        ApiCacheStore, ChannelsListResponse, MemoryApiCache, NoopApiCache, VideosListResponse,
        YouTubeApiClient, YtChannelContentDetails, YtChannelItem, YtChannelSnippet,
        YtChannelStatistics, YtRelatedPlaylists, YtThumbUrl, YtThumbnails, YtVideoContentDetails,
        YtVideoItem, YtVideoSnippet, YtVideoStatistics, build_api_cache_key, percent_encode_query,
    },
    direct_lookup::{
        ChannelLookupRef, ChannelScoutResult, QuickSearchTarget, clean_channel_handle,
        fetch_channel_dna_profile, fetch_channel_dna_profile_with_client, inspect_single_video,
        inspect_single_video_with_client, is_valid_channel_id, parse_quick_search_target,
        scout_channel_uploads, scout_channel_uploads_with_client,
    },
    funnel::{
        ScanStage, build_published_after_rfc3339, run_four_stage_funnel,
        run_four_stage_funnel_with_client, run_four_stage_funnel_with_client_and_progress,
        run_four_stage_funnel_with_params, run_four_stage_funnel_with_progress,
    },
    proxy::{
        build_proxied_agent, parse_scutil_proxy_output, parse_windows_reg_proxy_output,
        parse_wininet_proxy_server, ping_youtube_proxy, redact_proxy_credentials_in_text,
        redact_proxy_uri, resolve_effective_proxy_uri, resolve_proxy_setting,
    },
    watchlist_rss::{
        RssChannelFailure, RssChannelVideoEntry, fast_scan_watchlist_rss,
        fast_scan_watchlist_rss_with_client, fetch_channel_rss_entries, parse_channel_rss_xml,
    },
    watchlist_sync::{
        BatchResolveChannelsResult, WatchlistRefreshResult, refresh_watchlist_channels,
        refresh_watchlist_channels_with_client, resolve_channels_for_watchlist,
        resolve_channels_for_watchlist_with_client,
    },
};
