use crate::{StorageError, StorageResult};
use outspike_core::{
    models::WatchedChannel,
    niche_presets::contains_forbidden_emoji,
    watchlist::{builtin_curated_seed_groups, select_curated_seed_channels},
    youtube_api::{
        ChannelLookupRef, QuickSearchTarget, clean_channel_handle, is_valid_channel_id,
        parse_quick_search_target,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Single normalized channel reference parsed from a TXT or JSON batch import list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchlistImportEntry {
    pub lookup: ChannelLookupRef,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub channel_title: Option<String>,
    #[serde(default)]
    pub channel_handle: Option<String>,
    #[serde(default)]
    pub subs: u64,
    #[serde(default)]
    pub median_views: u64,
}

impl WatchlistImportEntry {
    /// Stable deduplication key (`id:UC...` or lowercased `handle:@...`).
    pub fn canonical_key(&self) -> String {
        match &self.lookup {
            ChannelLookupRef::Id(cid) => format!("id:{cid}"),
            ChannelLookupRef::Handle(h) => format!("handle:{}", h.to_ascii_lowercase()),
        }
    }

    /// Converts an entry that already carries a concrete `UC...` channel ID into a [`WatchedChannel`]
    /// usable immediately at 0 YouTube API quota (e.g. offline import or exported JSON restore).
    pub fn to_direct_watched_channel(&self, added_at_unix: i64) -> Option<WatchedChannel> {
        let ChannelLookupRef::Id(ref cid) = self.lookup else {
            return None;
        };
        let handle = self
            .channel_handle
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(cid.as_str())
            .to_owned();
        let title = self
            .channel_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(handle.as_str())
            .to_owned();
        Some(WatchedChannel {
            channel_id: cid.clone(),
            channel_title: title,
            channel_handle: handle,
            subs: self.subs,
            median_views: self.median_views,
            group_name: self.group_name.trim().to_owned(),
            added_at_unix,
        })
    }

    /// Converts any import entry into an immediately persistable [`WatchedChannel`]:
    /// - `ChannelLookupRef::Id(UC...)` -> concrete `UC...` channel record;
    /// - `ChannelLookupRef::Handle(@...)` -> canonical lowercased `@handle` stub (`channel_id = "@..."`)
    ///   that renders immediately at 0 quota and upgrades transparently to `UC...` when resolved online.
    pub fn to_watched_channel_or_stub(&self, added_at_unix: i64) -> WatchedChannel {
        if let Some(direct) = self.to_direct_watched_channel(added_at_unix) {
            return direct;
        }
        let ChannelLookupRef::Handle(ref h) = self.lookup else {
            return WatchedChannel {
                channel_id: String::new(),
                channel_title: String::new(),
                channel_handle: String::new(),
                subs: self.subs,
                median_views: self.median_views,
                group_name: self.group_name.trim().to_owned(),
                added_at_unix,
            };
        };
        let display_handle = self
            .channel_handle
            .as_deref()
            .and_then(clean_channel_handle)
            .unwrap_or_else(|| h.clone());
        let canonical_stub_id = format!(
            "@{}",
            display_handle.trim_start_matches('@').to_ascii_lowercase()
        );
        let title = self
            .channel_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(display_handle.as_str())
            .to_owned();
        WatchedChannel {
            channel_id: canonical_stub_id,
            channel_title: title,
            channel_handle: display_handle,
            subs: self.subs,
            median_views: self.median_views,
            group_name: self.group_name.trim().to_owned(),
            added_at_unix,
        }
    }
}

/// Summary produced by [`parse_watchlist_import_text`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchlistImportParseReport {
    pub entries: Vec<WatchlistImportEntry>,
    pub skipped_lines: Vec<String>,
}

fn validate_group_name(raw: &str) -> StorageResult<String> {
    let trimmed = raw.trim();
    if contains_forbidden_emoji(trimmed) {
        return Err(StorageError::Validation(
            "Watchlist group name must not contain Unicode emoji (Zero-Emoji policy).".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

/// Extracts a YouTube channel `@handle` or `UC...` ID from a single token or URL.
pub fn parse_channel_reference_token(raw: &str) -> Option<ChannelLookupRef> {
    let cleaned = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '<' | '>' | ',' | ';' | ')'))
        .trim_start_matches('(')
        .trim();
    if cleaned.is_empty() {
        return None;
    }

    if let Some(target) = parse_quick_search_target(cleaned) {
        match target {
            QuickSearchTarget::ChannelHandle(h) => return Some(ChannelLookupRef::Handle(h)),
            QuickSearchTarget::ChannelId(cid) => return Some(ChannelLookupRef::Id(cid)),
            QuickSearchTarget::VideoId(_) | QuickSearchTarget::Keyword(_) => {}
        }
    }

    if let Some(handle) = clean_channel_handle(cleaned) {
        return Some(ChannelLookupRef::Handle(handle));
    }
    if is_valid_channel_id(cleaned) {
        return Some(ChannelLookupRef::Id(cleaned.to_owned()));
    }
    None
}

fn push_deduped_entry(
    entries: &mut Vec<WatchlistImportEntry>,
    index_by_key: &mut HashMap<String, usize>,
    entry: WatchlistImportEntry,
) {
    let key = entry.canonical_key();
    if let Some(&existing_idx) = index_by_key.get(&key) {
        let existing = &mut entries[existing_idx];
        if existing.group_name.is_empty() && !entry.group_name.is_empty() {
            existing.group_name = entry.group_name;
        }
        if existing.channel_title.is_none() && entry.channel_title.is_some() {
            existing.channel_title = entry.channel_title;
        }
        if existing.channel_handle.is_none() && entry.channel_handle.is_some() {
            existing.channel_handle = entry.channel_handle;
        }
        if existing.subs == 0 && entry.subs > 0 {
            existing.subs = entry.subs;
        }
        if existing.median_views == 0 && entry.median_views > 0 {
            existing.median_views = entry.median_views;
        }
    } else {
        let idx = entries.len();
        entries.push(entry);
        index_by_key.insert(key, idx);
    }
}

fn parse_json_item_value(
    value: &Value,
    default_group: &str,
) -> StorageResult<Option<WatchlistImportEntry>> {
    match value {
        Value::String(s) => {
            let Some(lookup) = parse_channel_reference_token(s) else {
                return Ok(None);
            };
            let handle = match &lookup {
                ChannelLookupRef::Handle(h) => Some(h.clone()),
                ChannelLookupRef::Id(_) => None,
            };
            Ok(Some(WatchlistImportEntry {
                lookup,
                group_name: default_group.to_owned(),
                channel_title: None,
                channel_handle: handle,
                subs: 0,
                median_views: 0,
            }))
        }
        Value::Object(map) => {
            let group_raw = map
                .get("group_name")
                .or_else(|| map.get("group"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(default_group);
            let group_name = validate_group_name(group_raw)?;

            let channel_title = map
                .get("channel_title")
                .or_else(|| map.get("title"))
                .or_else(|| map.get("name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);

            let explicit_handle = map
                .get("channel_handle")
                .or_else(|| map.get("handle"))
                .and_then(Value::as_str)
                .and_then(|s| match parse_channel_reference_token(s) {
                    Some(ChannelLookupRef::Handle(h)) => Some(h),
                    _ => clean_channel_handle(s),
                });

            let explicit_cid = map
                .get("channel_id")
                .or_else(|| map.get("id"))
                .and_then(Value::as_str)
                .and_then(|s| match parse_channel_reference_token(s) {
                    Some(ChannelLookupRef::Id(cid)) => Some(cid),
                    _ if is_valid_channel_id(s.trim()) => Some(s.trim().to_owned()),
                    _ => None,
                });

            let url_lookup = map
                .get("url")
                .or_else(|| map.get("channel_url"))
                .and_then(Value::as_str)
                .and_then(parse_channel_reference_token);

            let lookup = if let Some(cid) = explicit_cid {
                ChannelLookupRef::Id(cid)
            } else if let Some(h) = explicit_handle.clone() {
                ChannelLookupRef::Handle(h)
            } else if let Some(ul) = url_lookup {
                ul
            } else {
                return Ok(None);
            };

            let channel_handle = explicit_handle.or_else(|| match &lookup {
                ChannelLookupRef::Handle(h) => Some(h.clone()),
                ChannelLookupRef::Id(_) => None,
            });
            let subs = map.get("subs").and_then(Value::as_u64).unwrap_or(0);
            let median_views = map.get("median_views").and_then(Value::as_u64).unwrap_or(0);

            Ok(Some(WatchlistImportEntry {
                lookup,
                group_name,
                channel_title,
                channel_handle,
                subs,
                median_views,
            }))
        }
        _ => Ok(None),
    }
}

fn parse_watchlist_json(
    raw: &str,
    default_group: &str,
) -> StorageResult<WatchlistImportParseReport> {
    let parsed: Value = serde_json::from_str(raw)?;
    let mut report = WatchlistImportParseReport::default();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();

    match parsed {
        Value::Array(items) => {
            for item in &items {
                if let Some(entry) = parse_json_item_value(item, default_group)? {
                    push_deduped_entry(&mut report.entries, &mut index_by_key, entry);
                } else {
                    report.skipped_lines.push(item.to_string());
                }
            }
        }
        Value::Object(obj) => {
            if let Some(Value::Array(items)) = obj
                .get("channels")
                .or_else(|| obj.get("watched_channels"))
                .or_else(|| obj.get("items"))
            {
                for item in items {
                    if let Some(entry) = parse_json_item_value(item, default_group)? {
                        push_deduped_entry(&mut report.entries, &mut index_by_key, entry);
                    } else {
                        report.skipped_lines.push(item.to_string());
                    }
                }
            }
            if let Some(Value::Object(groups_map)) = obj.get("groups") {
                for (grp_key, grp_val) in groups_map {
                    let clean_grp = validate_group_name(grp_key)?;
                    if let Value::Array(items) = grp_val {
                        for item in items {
                            if let Some(entry) = parse_json_item_value(item, &clean_grp)? {
                                push_deduped_entry(&mut report.entries, &mut index_by_key, entry);
                            } else {
                                report.skipped_lines.push(item.to_string());
                            }
                        }
                    }
                }
            }
            if report.entries.is_empty()
                && report.skipped_lines.is_empty()
                && let Some(single) = parse_json_item_value(&Value::Object(obj), default_group)?
            {
                push_deduped_entry(&mut report.entries, &mut index_by_key, single);
            }
        }
        _ => {
            return Err(StorageError::Validation(
                "JSON Watchlist import must be an array or an object with `channels` / `groups`."
                    .to_owned(),
            ));
        }
    }

    Ok(report)
}

fn parse_group_header_line(trimmed: &str) -> Option<&str> {
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let name = inner.trim();
        if !name.is_empty() {
            return Some(name);
        }
    }
    if let Some(rest) = trimmed
        .strip_prefix("# group:")
        .or_else(|| trimmed.strip_prefix("#group:"))
        .or_else(|| trimmed.strip_prefix("## "))
    {
        let name = rest.trim();
        if !name.is_empty() {
            return Some(name);
        }
    }
    None
}

/// Parses a TXT or JSON Watchlist channel list into deduplicated channel references & groups.
///
/// Supported TXT syntax:
/// - Newline-separated `@handle`, `youtube.com/@handle`, `youtube.com/channel/UC...`, or `UC...`
/// - Optional `[Group Name]` section headers (or `# group: Group Name`)
/// - Optional inline `target | Group Name`, `target, Group Name`, or `target\tGroup Name`
/// - Blank lines and `#` / `//` comment lines are ignored
///
/// Supported JSON syntax:
/// - Outspike-exported `Vec<WatchedChannel>` JSON array
/// - Array of strings (`["@handle", "https://youtube.com/channel/UC..."]`)
/// - Object wrappers `{"channels": [...]}` or `{"groups": {"AI & Dev": [...]}}`
pub fn parse_watchlist_import_text(
    raw: &str,
    default_group: &str,
) -> StorageResult<WatchlistImportParseReport> {
    let base_group = validate_group_name(default_group)?;
    let trimmed = raw.trim_start_matches('\u{FEFF}').trim();
    if trimmed.is_empty() {
        return Ok(WatchlistImportParseReport::default());
    }

    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        // Distinguish JSON array (`["@foo"]`, `[{"channel_id":...}]`) from a single TXT `[Group]` header.
        if let Ok(json_report) = parse_watchlist_json(trimmed, &base_group) {
            return Ok(json_report);
        }
        if trimmed.contains('"') || trimmed.contains('{') {
            // Looks like malformed JSON array -> return structured serde_json error instead of silent skip.
            return parse_watchlist_json(trimmed, &base_group);
        }
    } else if trimmed.starts_with('{') {
        return parse_watchlist_json(trimmed, &base_group);
    }

    let mut report = WatchlistImportParseReport::default();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut active_group = base_group;

    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(hdr_group) = parse_group_header_line(line) {
            active_group = validate_group_name(hdr_group)?;
            continue;
        }
        if line.starts_with('#') || line.starts_with("//") {
            continue;
        }

        // Check inline `target | Group`, `target\tGroup`, or `target, Group` where exactly one side is a valid channel ref.
        let mut parsed_inline = false;
        for sep in ['|', '\t', ','] {
            if let Some((left, right)) = line.split_once(sep) {
                let l_trim = left.trim();
                let r_trim = right.trim();
                if let Some(lookup) = parse_channel_reference_token(l_trim)
                    && parse_channel_reference_token(r_trim).is_none()
                    && !r_trim.is_empty()
                {
                    let grp = validate_group_name(r_trim)?;
                    let handle = match &lookup {
                        ChannelLookupRef::Handle(h) => Some(h.clone()),
                        ChannelLookupRef::Id(_) => None,
                    };
                    push_deduped_entry(
                        &mut report.entries,
                        &mut index_by_key,
                        WatchlistImportEntry {
                            lookup,
                            group_name: grp,
                            channel_title: None,
                            channel_handle: handle,
                            subs: 0,
                            median_views: 0,
                        },
                    );
                    parsed_inline = true;
                    break;
                }
                if let Some(lookup) = parse_channel_reference_token(r_trim)
                    && parse_channel_reference_token(l_trim).is_none()
                    && !l_trim.is_empty()
                {
                    let grp = validate_group_name(l_trim)?;
                    let handle = match &lookup {
                        ChannelLookupRef::Handle(h) => Some(h.clone()),
                        ChannelLookupRef::Id(_) => None,
                    };
                    push_deduped_entry(
                        &mut report.entries,
                        &mut index_by_key,
                        WatchlistImportEntry {
                            lookup,
                            group_name: grp,
                            channel_title: None,
                            channel_handle: handle,
                            subs: 0,
                            median_views: 0,
                        },
                    );
                    parsed_inline = true;
                    break;
                }
            }
        }
        if parsed_inline {
            continue;
        }

        // Otherwise split by whitespace / commas / semicolons to support multiple handles per line.
        let mut line_found_any = false;
        for token in line.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';')) {
            if let Some(lookup) = parse_channel_reference_token(token) {
                let handle = match &lookup {
                    ChannelLookupRef::Handle(h) => Some(h.clone()),
                    ChannelLookupRef::Id(_) => None,
                };
                push_deduped_entry(
                    &mut report.entries,
                    &mut index_by_key,
                    WatchlistImportEntry {
                        lookup,
                        group_name: active_group.clone(),
                        channel_title: None,
                        channel_handle: handle,
                        subs: 0,
                        median_views: 0,
                    },
                );
                line_found_any = true;
            }
        }
        if !line_found_any {
            report.skipped_lines.push(line.to_owned());
        }
    }

    Ok(report)
}

/// Formats tracked Watchlist channels as a clean newline-separated TXT manifest grouped by
/// `[Group Name]` headers (losslessly round-trippable through [`parse_watchlist_import_text`]).
pub fn serialize_watchlist_txt(channels: &[WatchedChannel]) -> String {
    let mut ungrouped: Vec<&WatchedChannel> = Vec::new();
    let mut grouped: BTreeMap<String, Vec<&WatchedChannel>> = BTreeMap::new();

    for ch in channels {
        let grp = ch.normalized_group();
        if grp.is_empty() {
            ungrouped.push(ch);
        } else {
            grouped.entry(grp.to_owned()).or_default().push(ch);
        }
    }

    let format_channel_line = |ch: &WatchedChannel| -> String {
        let handle = ch.channel_handle.trim();
        if handle.starts_with('@') {
            format!("https://www.youtube.com/{handle}")
        } else {
            format!("https://www.youtube.com/channel/{}", ch.channel_id.trim())
        }
    };

    let mut lines: Vec<String> = Vec::new();
    for ch in ungrouped {
        lines.push(format_channel_line(ch));
    }
    for (group_name, members) in grouped {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("[{group_name}]"));
        for ch in members {
            lines.push(format_channel_line(ch));
        }
    }

    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

/// Serializes tracked Watchlist channels as pretty-printed UTF-8 JSON (losslessly round-trippable
/// with 0 YouTube API quota on re-import).
pub fn serialize_watchlist_json(channels: &[WatchedChannel]) -> StorageResult<String> {
    Ok(serde_json::to_string_pretty(channels)?)
}

// ── Step 5.2: Built-in Curated Watchlist Seed Pack Conversion & Baseline-Preserving Merge ──

/// Converts all 80 channels across the 5 built-in curated vertical seed groups into deduplicated
/// [`WatchlistImportEntry`] items ready for batch import.
pub fn builtin_curated_seed_import_entries() -> StorageResult<Vec<WatchlistImportEntry>> {
    let all_ids: Vec<&str> = builtin_curated_seed_groups().iter().map(|g| g.id).collect();
    curated_seed_entries_for_groups(&all_ids)
}

/// Converts the requested built-in curated seed groups (by group `id` or `group_name`) into
/// deduplicated [`WatchlistImportEntry`] items while validating Zero-Emoji group invariants.
pub fn curated_seed_entries_for_groups<S: AsRef<str>>(
    selected_groups: &[S],
) -> StorageResult<Vec<WatchlistImportEntry>> {
    let selected = select_curated_seed_channels(selected_groups);
    let mut entries = Vec::with_capacity(selected.len());
    let mut index_by_key = HashMap::with_capacity(selected.len());
    for seed in selected {
        let group_name = validate_group_name(&seed.group_name)?;
        let Some(handle) = clean_channel_handle(&seed.handle) else {
            return Err(StorageError::Validation(format!(
                "Invalid curated seed @handle `{}`",
                seed.handle
            )));
        };
        push_deduped_entry(
            &mut entries,
            &mut index_by_key,
            WatchlistImportEntry {
                lookup: ChannelLookupRef::Handle(handle.clone()),
                group_name,
                channel_title: Some(seed.title),
                channel_handle: Some(handle),
                subs: 0,
                median_views: 0,
            },
        );
    }
    Ok(entries)
}

/// Renders the selected built-in curated seed groups as a clean `[Group Name]` TXT manifest
/// (compatible with [`parse_watchlist_import_text`]) so users can preview or hand-edit before importing.
pub fn serialize_curated_seed_groups_txt<S: AsRef<str>>(selected_groups: &[S]) -> String {
    let wanted: Vec<&str> = selected_groups
        .iter()
        .map(|s| s.as_ref().trim())
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for group in builtin_curated_seed_groups() {
        let matched = wanted
            .iter()
            .any(|w| group.id.eq_ignore_ascii_case(w) || group.group_name.eq_ignore_ascii_case(w));
        if !matched {
            continue;
        }
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("[{}]", group.group_name));
        for ch in &group.channels {
            lines.push(format!("https://www.youtube.com/{}", ch.handle));
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

/// Deterministic merge plan produced by [`plan_watchlist_import_merge`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchlistImportMergePlan {
    /// Channels ready to be written immediately to memory & SQLite at 0 API quota
    /// (new `UC...` or `@handle` stubs, plus existing ungrouped channels upgraded to a group).
    pub immediate_channels: Vec<WatchedChannel>,
    /// Incoming entries that matched an already-tracked channel whose non-empty user group
    /// and existing `subs` / `median_views` baseline were preserved untouched.
    pub preserved_existing_count: usize,
    /// Newly added channels not previously tracked in `existing`.
    pub newly_added_count: usize,
    /// Previously ungrouped tracked channels assigned to an incoming non-empty group.
    pub upgraded_ungrouped_count: usize,
    /// Unresolved `@handle` (or metadata-less `UC...`) lookups eligible for online API resolution.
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

/// Plans a deduplicated batch Watchlist import against `existing` tracked channels:
/// - Never overwrites a user's existing non-empty `group_name` (e.g. renamed groups stay intact);
/// - Never clobbers existing non-zero `subs` or `median_views` baselines;
/// - Avoids spending YouTube API quota re-resolving `@handle`s that are already tracked with a `UC...` ID;
/// - Emits immediate `@handle` stubs for brand-new `@handle` entries so imports succeed even offline
///   or before API key setup, while queueing `to_resolve_online` for background `UC...` resolution when online.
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

            // Only resolve online if the existing record is still an unresolved `@handle` stub.
            if matched.is_handle_stub()
                && let Some(h) = clean_channel_handle(&matched.channel_handle)
                    .or_else(|| clean_channel_handle(&matched.channel_id))
            {
                plan.to_resolve_online
                    .push((ChannelLookupRef::Handle(h), effective_group));
            }
            continue;
        }

        // Brand-new channel not yet in `existing`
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
/// `@handle` stubs that were upgraded to `UC...` IDs while strictly preserving existing non-empty
/// user `group_name`s and non-zero `subs` / `median_views` baselines.
///
/// Returns any obsolete `@handle` stub `channel_id`s that were replaced by concrete `UC...` IDs
/// so SQLite persistence can delete those stub rows atomically.
pub fn merge_resolved_watchlist_channels(
    existing: &mut Vec<WatchedChannel>,
    incoming: Vec<WatchedChannel>,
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
            newly_added.push(updated);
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

        if merged_group.trim().is_empty() && !updated.group_name.trim().is_empty() {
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

        // Remove any secondary duplicate rows (in reverse index order) if both `@handle` stub and `UC...` existed.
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
    obsolete_stub_ids
}

/// Explicitly assigns a batch of discovered channels (e.g. from Radar cards or Multi-Video Compare)
/// into `group_name` (`""` = Ungrouped), deduplicating duplicate channels within `targets`,
/// validating Zero-Emoji policy, updating existing channels' `group_name` to the user-selected
/// target group, and preserving richer `subs` / `median_views` baselines.
///
/// Returns `(upserted_channels, obsolete_stub_ids)`.
pub fn assign_channels_to_group_deduped(
    existing: &mut Vec<WatchedChannel>,
    targets: &[WatchedChannel],
    group_name: &str,
    added_at_unix: i64,
) -> StorageResult<(Vec<WatchedChannel>, Vec<String>)> {
    let clean_group = validate_group_name(group_name)?;

    // 1. Deduplicate `targets` across both `channel_id` and lowercased `@handle`.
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

    // 2. Apply explicit group assignment onto `existing`, upgrading any `@handle` stubs if `targets` carries `UC...`.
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
