mod batch_assign_dialog;
mod group_dialog;
mod import_dialog;

pub use batch_assign_dialog::{WatchlistBatchAssignFormView, open_watchlist_batch_assign_dialog};
pub use group_dialog::{WatchlistGroupEditorFormView, open_watchlist_group_dialog};
pub use import_dialog::{WatchlistImportFormView, open_watchlist_import_dialog};

use outspike_core::{
    models::{VideoOutlier, WatchedChannel},
    watchlist::curated_seed_group_names,
};
use std::sync::Arc;

/// Extracts and deduplicates [`WatchedChannel`] candidates from a slice of [`VideoOutlier`] items.
pub fn watched_channels_from_videos(videos: &[Arc<VideoOutlier>]) -> Vec<WatchedChannel> {
    let now_unix = chrono::Utc::now().timestamp();
    let mut out: Vec<WatchedChannel> = Vec::with_capacity(videos.len());
    for (idx, v) in videos.iter().enumerate() {
        let cid = v.channel_id.trim();
        let handle = v.channel_handle.trim();
        if cid.is_empty() && handle.is_empty() {
            continue;
        }
        if let Some(prev) = out.iter_mut().find(|c| c.matches_id_or_handle(cid, handle)) {
            prev.subs = prev.subs.max(v.subs);
            if prev.median_views == 0 && v.median_views > 0 {
                prev.median_views = v.median_views;
            }
        } else {
            out.push(WatchedChannel {
                channel_id: if cid.is_empty() {
                    format!("@{}", handle.trim_start_matches('@').to_ascii_lowercase())
                } else {
                    cid.to_owned()
                },
                channel_title: v.channel_title.clone(),
                channel_handle: v.channel_handle.clone(),
                subs: v.subs,
                median_views: v.median_views,
                group_name: String::new(),
                added_at_unix: now_unix.saturating_add(i64::try_from(idx).unwrap_or(0)),
            });
        }
    }
    out
}

pub(super) fn deduplicate_channel_list(channels: &[WatchedChannel]) -> Vec<WatchedChannel> {
    let mut deduped: Vec<WatchedChannel> = Vec::with_capacity(channels.len());
    for ch in channels {
        let cid = ch.channel_id.trim();
        let handle = ch.channel_handle.trim();
        if cid.is_empty() && handle.is_empty() {
            continue;
        }
        if let Some(prev) = deduped
            .iter_mut()
            .find(|c| c.matches_id_or_handle(cid, handle))
        {
            prev.subs = prev.subs.max(ch.subs);
            if prev.median_views == 0 && ch.median_views > 0 {
                prev.median_views = ch.median_views;
            }
        } else {
            deduped.push(ch.clone());
        }
    }
    deduped
}

pub(super) fn suggested_curated_groups(existing_groups: &[(String, usize)]) -> Vec<&'static str> {
    curated_seed_group_names()
        .into_iter()
        .filter(|cand| {
            !existing_groups
                .iter()
                .any(|(g, _)| g.eq_ignore_ascii_case(cand))
        })
        .collect()
}
