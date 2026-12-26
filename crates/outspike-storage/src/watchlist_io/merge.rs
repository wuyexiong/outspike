//! Deduplicated Watchlist import planning, resolved stub coalescing, and batch group assignment.

use super::{WatchlistImportEntry, validate_group_name};
use crate::StorageResult;
use outspike_core::{
    models::WatchedChannel,
    youtube_api::{ChannelLookupRef, clean_channel_handle},
};
use std::collections::HashSet;

/// Deterministic merge plan produced by [`plan_watchlist_import_merge`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchlistImportMergePlan {
    pub immediate_channels: Vec<WatchedChannel>,
    pub preserved_existing_count: usize,
    pub newly_added_count: usize,
    pub upgraded_ungrouped_count: usize,
    pub to_resolve_online: Vec<(ChannelLookupRef, String)>,
}

fn find_matching_existing_channel<'a>(
    existing: &'a [WatchedChannel],
    entry: &WatchlistImportEntry,
) -> Option<&'a WatchedChannel> {
    let entry_id = match &entry.lookup {
        ChannelLookupRef::Id(cid) => cid.as_str(),
        ChannelLookupRef::Handle(_) => "",
    };
    let entry_handle = entry
        .channel_handle
        .as_deref()
        .or(match &entry.lookup {
            ChannelLookupRef::Handle(h) => Some(h.as_str()),
            ChannelLookupRef::Id(_) => None,
        })
        .unwrap_or("");
    existing
        .iter()
        .find(|ch| ch.matches_id_or_handle(entry_id, entry_handle))
}

/// Plans a deduplicated batch Watchlist import against `existing` tracked channels.
pub fn plan_watchlist_import_merge(
    existing: &[WatchedChannel],
    incoming: &[WatchlistImportEntry],
    added_at_unix: i64,
) -> WatchlistImportMergePlan {
    let mut plan = WatchlistImportMergePlan::default();
    let mut seen_incoming_keys: HashSet<String> = HashSet::with_capacity(incoming.len());

    for (offset, entry) in incoming.iter().enumerate() {
        let key = entry.canonical_key();
        if !seen_incoming_keys.insert(key) {
            continue;
        }
        let incoming_group = entry.group_name.trim();

        if let Some(matched) = find_matching_existing_channel(existing, entry) {
            let effective_group =
                if matched.normalized_group().is_empty() && !incoming_group.is_empty() {
                    incoming_group.to_owned()
                } else {
                    matched.group_name.clone()
                };
            let group_upgraded =
                matched.normalized_group().is_empty() && !effective_group.trim().is_empty();

            let merged_title = if matched.channel_title.trim().is_empty()
                || matched.channel_title == matched.channel_id
            {
                entry
                    .channel_title
                    .clone()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| matched.channel_title.clone())
            } else {
                matched.channel_title.clone()
            };
            let merged_handle = if matched.channel_handle.trim().is_empty()
                || matched.channel_handle == matched.channel_id
            {
                entry
                    .channel_handle
                    .clone()
                    .filter(|h| !h.trim().is_empty())
                    .unwrap_or_else(|| matched.channel_handle.clone())
            } else {
                matched.channel_handle.clone()
            };
            let merged_subs = if matched.subs > 0 {
                matched.subs
            } else {
                entry.subs
            };
            let merged_median = if matched.median_views > 0 {
                matched.median_views
            } else {
                entry.median_views
            };

            let updated_record = WatchedChannel {
                channel_id: matched.channel_id.clone(),
                channel_title: merged_title,
                channel_handle: merged_handle,
                subs: merged_subs,
                median_views: merged_median,
                group_name: effective_group.clone(),
                added_at_unix: matched.added_at_unix,
            };

            if group_upgraded {
                plan.upgraded_ungrouped_count += 1;
                plan.immediate_channels.push(updated_record);
            } else if updated_record != *matched {
                plan.preserved_existing_count += 1;
                plan.immediate_channels.push(updated_record);
            } else {
                plan.preserved_existing_count += 1;
            }

            if matched.is_handle_stub()
                && let Some(h) = clean_channel_handle(&matched.channel_handle)
                    .or_else(|| clean_channel_handle(&matched.channel_id))
            {
                plan.to_resolve_online
                    .push((ChannelLookupRef::Handle(h), effective_group));
            }
            continue;
        }

        let stamp = added_at_unix.saturating_add(i64::try_from(offset).unwrap_or(0));
        let stub = entry.to_watched_channel_or_stub(stamp);
        if stub.channel_id.trim().is_empty() {
            continue;
        }
        plan.newly_added_count += 1;
        plan.immediate_channels.push(stub.clone());

        let has_rich_uc_meta = !stub.is_handle_stub()
            && entry.subs > 0
            && entry
                .channel_title
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty() && t != stub.channel_id);
        if !has_rich_uc_meta {
            plan.to_resolve_online
                .push((entry.lookup.clone(), entry.group_name.trim().to_owned()));
        }
    }

    plan
}

/// Merges incoming/resolved [`WatchedChannel`] records into `existing` in place, coalescing any
/// `@handle` stubs that were upgraded to `UC...` IDs while preserving existing non-empty user
/// `group_name`s and non-zero `subs` / `median_views` baselines.
pub fn merge_resolved_watchlist_channels(
    existing: &mut Vec<WatchedChannel>,
    incoming: Vec<WatchedChannel>,
) -> Vec<String> {
    merge_resolved_watchlist_channels_inner(existing, incoming, true)
}

/// Updates only currently tracked channels in `existing` (never inserting newly added rows),
/// preventing completed background Watchlist RSS/Deep Sync/Resolve jobs from resurrecting
/// channels that the user deleted while the background job was in flight.
pub fn merge_existing_watchlist_channels_only(
    existing: &mut Vec<WatchedChannel>,
    incoming: Vec<WatchedChannel>,
) -> Vec<String> {
    merge_resolved_watchlist_channels_inner(existing, incoming, false)
}

fn merge_resolved_watchlist_channels_inner(
    existing: &mut Vec<WatchedChannel>,
    incoming: Vec<WatchedChannel>,
    allow_inserts: bool,
) -> Vec<String> {
    let mut obsolete_stub_ids: Vec<String> = Vec::new();
    let mut newly_added: Vec<WatchedChannel> = Vec::new();

    for updated in incoming {
        if updated.channel_id.trim().is_empty() {
            continue;
        }
        let matching_indices: Vec<usize> = existing
            .iter()
            .enumerate()
            .filter_map(|(ix, cur)| {
                cur.matches_id_or_handle(&updated.channel_id, &updated.channel_handle)
                    .then_some(ix)
            })
            .collect();

        if matching_indices.is_empty() {
            if allow_inserts {
                newly_added.push(updated);
            }
            continue;
        }

        let primary_ix = matching_indices[0];
        let mut merged_group = existing[primary_ix].group_name.clone();
        let mut merged_subs = existing[primary_ix].subs;
        let mut merged_median = existing[primary_ix].median_views;
        let mut merged_title = existing[primary_ix].channel_title.clone();
        let mut merged_handle = existing[primary_ix].channel_handle.clone();
        let merged_added = existing[primary_ix].added_at_unix;

        let updated_is_stub = updated.is_handle_stub();
        for &ix in &matching_indices {
            let row = &existing[ix];
            if merged_group.trim().is_empty() && !row.group_name.trim().is_empty() {
                merged_group.clone_from(&row.group_name);
            }
            if merged_subs == 0 && row.subs > 0 {
                merged_subs = row.subs;
            }
            if merged_median == 0 && row.median_views > 0 {
                merged_median = row.median_views;
            }
            if !updated_is_stub && row.channel_id != updated.channel_id {
                obsolete_stub_ids.push(row.channel_id.clone());
            }
        }

        if allow_inserts && merged_group.trim().is_empty() && !updated.group_name.trim().is_empty()
        {
            merged_group = updated.group_name;
        }
        if updated.subs > 0 {
            merged_subs = updated.subs;
        }
        if updated.median_views > 0 {
            merged_median = updated.median_views;
        }
        if !updated.channel_title.trim().is_empty() && updated.channel_title != updated.channel_id {
            merged_title = updated.channel_title;
        }
        if !updated.channel_handle.trim().is_empty() && updated.channel_handle != updated.channel_id
        {
            merged_handle = updated.channel_handle;
        }
        let target_cid = if updated_is_stub {
            existing[primary_ix].channel_id.clone()
        } else {
            updated.channel_id
        };

        existing[primary_ix] = WatchedChannel {
            channel_id: target_cid,
            channel_title: merged_title,
            channel_handle: merged_handle,
            subs: merged_subs,
            median_views: merged_median,
            group_name: merged_group,
            added_at_unix: merged_added,
        };

        for &dup_ix in matching_indices[1..].iter().rev() {
            existing.remove(dup_ix);
        }
    }

    if allow_inserts {
        newly_added.sort_by(|a, b| {
            b.added_at_unix
                .cmp(&a.added_at_unix)
                .then_with(|| a.channel_id.cmp(&b.channel_id))
        });
        for ch in newly_added.into_iter().rev() {
            existing.insert(0, ch);
        }
    }

    obsolete_stub_ids.sort();
    obsolete_stub_ids.dedup();
    obsolete_stub_ids
}

/// Explicitly assigns a batch of discovered channels into `group_name` (`""` = Ungrouped).
pub fn assign_channels_to_group_deduped(
    existing: &mut Vec<WatchedChannel>,
    targets: &[WatchedChannel],
    group_name: &str,
    added_at_unix: i64,
) -> StorageResult<(Vec<WatchedChannel>, Vec<String>)> {
    let clean_group = validate_group_name(group_name)?;

    let mut deduped_targets: Vec<WatchedChannel> = Vec::with_capacity(targets.len());
    for raw in targets {
        let cid = raw.channel_id.trim();
        let handle = raw.channel_handle.trim();
        if cid.is_empty() && handle.is_empty() {
            continue;
        }
        let normalized_cid = if !cid.is_empty() {
            if cid.starts_with('@') {
                format!("@{}", cid.trim_start_matches('@').to_ascii_lowercase())
            } else {
                cid.to_owned()
            }
        } else if let Some(h) = clean_channel_handle(handle) {
            format!("@{}", h.trim_start_matches('@').to_ascii_lowercase())
        } else {
            continue;
        };
        let normalized_title = if raw.channel_title.trim().is_empty() {
            if handle.is_empty() {
                normalized_cid.clone()
            } else {
                handle.to_owned()
            }
        } else {
            raw.channel_title.trim().to_owned()
        };
        let normalized_handle = if handle.is_empty() {
            normalized_cid.clone()
        } else {
            handle.to_owned()
        };

        if let Some(prev) = deduped_targets
            .iter_mut()
            .find(|c| c.matches_id_or_handle(&normalized_cid, &normalized_handle))
        {
            if prev.is_handle_stub() && !normalized_cid.starts_with('@') {
                prev.channel_id.clone_from(&normalized_cid);
            }
            prev.subs = prev.subs.max(raw.subs);
            prev.median_views = prev.median_views.max(raw.median_views);
        } else {
            let offset = i64::try_from(deduped_targets.len()).unwrap_or(0);
            deduped_targets.push(WatchedChannel {
                channel_id: normalized_cid,
                channel_title: normalized_title,
                channel_handle: normalized_handle,
                subs: raw.subs,
                median_views: raw.median_views,
                group_name: clean_group.clone(),
                added_at_unix: added_at_unix.saturating_add(offset),
            });
        }
    }

    let mut obsolete_stub_ids: Vec<String> = Vec::new();
    let mut upserted: Vec<WatchedChannel> = Vec::with_capacity(deduped_targets.len());
    let mut newly_added: Vec<WatchedChannel> = Vec::new();

    for target in deduped_targets {
        let matching_indices: Vec<usize> = existing
            .iter()
            .enumerate()
            .filter_map(|(ix, cur)| {
                cur.matches_id_or_handle(&target.channel_id, &target.channel_handle)
                    .then_some(ix)
            })
            .collect();

        if matching_indices.is_empty() {
            upserted.push(target.clone());
            newly_added.push(target);
            continue;
        }

        let primary_ix = matching_indices[0];
        let mut merged_subs = existing[primary_ix].subs.max(target.subs);
        let mut merged_median = if target.median_views > 0 {
            target.median_views
        } else {
            existing[primary_ix].median_views
        };
        for &ix in &matching_indices {
            let row = &existing[ix];
            merged_subs = merged_subs.max(row.subs);
            if merged_median == 0 && row.median_views > 0 {
                merged_median = row.median_views;
            }
            if !target.is_handle_stub() && row.channel_id != target.channel_id {
                obsolete_stub_ids.push(row.channel_id.clone());
            }
        }

        let final_cid = if target.is_handle_stub() {
            existing[primary_ix].channel_id.clone()
        } else {
            target.channel_id.clone()
        };
        let final_title = if !target.channel_title.trim().is_empty()
            && target.channel_title != target.channel_id
        {
            target.channel_title
        } else {
            existing[primary_ix].channel_title.clone()
        };
        let final_handle = if !target.channel_handle.trim().is_empty()
            && target.channel_handle != target.channel_id
        {
            target.channel_handle
        } else {
            existing[primary_ix].channel_handle.clone()
        };

        let merged_row = WatchedChannel {
            channel_id: final_cid,
            channel_title: final_title,
            channel_handle: final_handle,
            subs: merged_subs,
            median_views: merged_median,
            group_name: clean_group.clone(),
            added_at_unix: existing[primary_ix].added_at_unix,
        };
        existing[primary_ix] = merged_row.clone();
        upserted.push(merged_row);

        for &dup_ix in matching_indices[1..].iter().rev() {
            existing.remove(dup_ix);
        }
    }

    newly_added.sort_by(|a, b| {
        b.added_at_unix
            .cmp(&a.added_at_unix)
            .then_with(|| a.channel_id.cmp(&b.channel_id))
    });
    for ch in newly_added.into_iter().rev() {
        existing.insert(0, ch);
    }

    obsolete_stub_ids.sort();
    obsolete_stub_ids.dedup();
    Ok((upserted, obsolete_stub_ids))
}
