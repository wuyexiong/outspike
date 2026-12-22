use crate::{
    models::{ChannelRecentUpload, ContentStyle, FilterSpec, SortBy, VideoOutlier},
    niche_presets::{
        PACK_BIZ_FINANCE, PACK_INDIE_SAAS, PACK_TECH_AI, TECH_BIZ_ANCHORS, domain_anchors_for_pack,
    },
};
use std::{collections::HashMap, sync::Arc};

/// Reason a candidate video was rejected by the v2.1 hygiene guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropReason {
    ShortsOrTooShort,
    NonTargetLanguage,
    PaidAdFakeSpike,
    OffTopicNoise,
    BelowOutlierThreshold,
}

/// Threshold parameters controlling dual-track outlier qualification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlierThresholds {
    pub min_duration_sec: u32,
    pub min_multiplier: f64,
    pub min_views_to_subs: f64,
}

impl Default for OutlierThresholds {
    fn default() -> Self {
        Self {
            min_duration_sec: 180,
            min_multiplier: 3.5,
            min_views_to_subs: 3.0,
        }
    }
}

/// Computed outlier baseline metrics for a single candidate video against its channel's recent uploads.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlierMetrics {
    pub median_views: u64,
    pub recent_longform_count: usize,
    pub outlier_multiplier: f64,
    pub views_to_subs: f64,
    pub is_consistent_winner: bool,
    pub effective_outlier_score: f64,
    pub teardown_priority_score: f64,
}

/// Minimum elapsed-hour denominator when calculating VPH / daily run-rate so newly published
/// videos (`< 15 min` old) or minor clock skew never divide by zero or explode into noise.
pub const MIN_VELOCITY_AGE_HOURS: f64 = 0.25;

/// Minimum channel baseline hourly velocity (`1.0 VPH` == `24 views/day`) used as denominator floor
/// when computing [`VideoOutlier::velocity_multiplier`] so dormant micro-channels never explode into noise.
pub const MIN_BASELINE_VPH_FLOOR: f64 = 1.0;

/// Age threshold in hours below which a video is flagged as a fresh surging hit in the UI.
pub const FRESH_HOT_MAX_AGE_HOURS: f64 = 48.0;

/// Exact sub-day age and hourly/daily velocity metrics for a YouTube video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoVelocityMetrics {
    pub age_hours: f64,
    pub age_days: f64,
    pub views_per_hour: u64,
    pub views_per_day: u64,
}

#[inline]
pub fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

/// Computes exact publish age (preserving `< 24h` hours without `.max(1.0)` day flattening),
/// hourly velocity (`views_per_hour` / VPH), and consistent daily run-rate (`views_per_day`).
pub fn compute_video_velocity(
    published_at_raw: &str,
    now_utc: chrono::DateTime<chrono::Utc>,
    default_days: u32,
    views: u64,
) -> VideoVelocityMetrics {
    let raw_hours = chrono::DateTime::parse_from_rfc3339(published_at_raw.trim()).map_or_else(
        |_| f64::from(default_days.max(1)) * 24.0,
        |dt| {
            let secs = (now_utc - dt.with_timezone(&chrono::Utc))
                .num_seconds()
                .max(0);
            secs as f64 / 3_600.0
        },
    );
    let clamped_hours = raw_hours.max(MIN_VELOCITY_AGE_HOURS);
    let age_hours = round2(clamped_hours);
    let age_days = round2(clamped_hours / 24.0);
    let views_per_hour = if views == 0 {
        0
    } else {
        (views as f64 / clamped_hours).round().max(0.0) as u64
    };
    let views_per_day = if views == 0 {
        0
    } else {
        let velocity_days = clamped_hours / 24.0;
        (views as f64 / velocity_days).round().max(0.0) as u64
    };

    VideoVelocityMetrics {
        age_hours,
        age_days,
        views_per_hour,
        views_per_day,
    }
}

/// Parses an ISO-8601 duration string (e.g. `"PT16M9S"`, `"PT1H2M3S"`, `"P1DT2H"`) into seconds.
pub fn parse_iso8601_duration(dur: &str) -> u32 {
    let trimmed = dur.trim();
    let Some(rest) = trimmed.strip_prefix('P') else {
        return 0;
    };
    if rest.is_empty() {
        return 0;
    }

    let (date_part, time_part) = if let Some((d, t)) = rest.split_once('T') {
        if t.is_empty() {
            return 0;
        }
        (d, t)
    } else {
        (rest, "")
    };

    let mut days: u32 = 0;
    if !date_part.is_empty() {
        let Some(day_digits) = date_part.strip_suffix('D') else {
            return 0;
        };
        let Ok(parsed_days) = day_digits.parse::<u32>() else {
            return 0;
        };
        days = parsed_days;
    }

    let mut hours: u32 = 0;
    let mut mins: u32 = 0;
    let mut secs: u32 = 0;
    let mut acc = String::new();
    let mut seen_unit = !date_part.is_empty();

    for ch in time_part.chars() {
        if ch.is_ascii_digit() {
            acc.push(ch);
        } else {
            if acc.is_empty() {
                return 0;
            }
            let Ok(num) = acc.parse::<u32>() else {
                return 0;
            };
            acc.clear();
            seen_unit = true;
            match ch {
                'H' => hours = num,
                'M' => mins = num,
                'S' => secs = num,
                _ => return 0,
            }
        }
    }

    if !acc.is_empty() || !seen_unit {
        return 0;
    }

    days.saturating_mul(86_400)
        .saturating_add(hours.saturating_mul(3_600))
        .saturating_add(mins.saturating_mul(60))
        .saturating_add(secs)
}

/// Formats duration in seconds into tabular `"MM:SS"` or `"H:MM:SS"`.
pub fn format_duration(sec: u32) -> String {
    if sec >= 3_600 {
        format!("{}:{:02}:{:02}", sec / 3_600, (sec % 3_600) / 60, sec % 60)
    } else {
        format!("{:02}:{:02}", sec / 60, sec % 60)
    }
}

/// Formats large view/subscriber integers into compact `"1.89M"` / `"10.5K"` / `"842"`.
pub fn format_compact_views(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Tokenizes text into lowercase ASCII/Latin word tokens (preserving apostrophes inside words).
fn tokenize_words(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || (ch == '\'' && !cur.is_empty()) {
            for lower in ch.to_lowercase() {
                cur.push(lower);
            }
        } else if !cur.is_empty() {
            let trimmed = cur.trim_end_matches('\'');
            if !trimmed.is_empty() {
                tokens.push(trimmed.to_owned());
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_end_matches('\'');
        if !trimmed.is_empty() {
            tokens.push(trimmed.to_owned());
        }
    }
    tokens
}

fn contains_word_seq(tokens: &[String], seq: &[&str]) -> bool {
    if seq.is_empty() || tokens.len() < seq.len() {
        return false;
    }
    tokens
        .windows(seq.len())
        .any(|win| win.iter().zip(seq.iter()).all(|(a, b)| a == b))
}

fn starts_with_word_seq(tokens: &[String], seq: &[&str]) -> bool {
    tokens.len() >= seq.len()
        && tokens[..seq.len()]
            .iter()
            .zip(seq.iter())
            .all(|(a, b)| a == b)
}

fn has_non_latin_script(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch,
            '\u{0400}'..='\u{04FF}' // Cyrillic
            | '\u{0600}'..='\u{06FF}' // Arabic
            | '\u{0900}'..='\u{0DFF}' // Indic (Hindi, Telugu, Tamil, Bengali, etc.)
            | '\u{0E00}'..='\u{0E7F}' // Thai
            | '\u{3040}'..='\u{30FF}' // Hiragana & Katakana
            | '\u{4E00}'..='\u{9FFF}' // CJK Unified Ideographs
            | '\u{AC00}'..='\u{D7AF}' // Hangul
        )
    })
}

const NON_EN_SINGLE_MARKERS: &[&str] = &[
    "lakh",
    "lakhs",
    "crore",
    "crores",
    "auxquelles",
    "rapportent",
    "chesi",
    "kaisa",
    "kaise",
    "mein",
];

const NON_EN_PHRASE_MARKERS: &[&[&str]] = &[
    &["les", "apps"],
    &["como", "criar"],
    &["por", "mes"],
    &["por", "m\u{00ea}s"],
    &["ganhar", "dinheiro"],
    &["tho", "app"],
    &["para", "ganar"],
];

fn has_non_english_marker(title: &str, tokens: &[String]) -> bool {
    if title.contains('\u{20B9}') {
        return true;
    }
    // Brazilian Real currency prefix "R$" / "r$"
    let lower_bytes = title.as_bytes();
    for idx in 0..lower_bytes.len().saturating_sub(1) {
        if (lower_bytes[idx] == b'R' || lower_bytes[idx] == b'r') && lower_bytes[idx + 1] == b'$' {
            let prev_is_alpha = idx > 0 && lower_bytes[idx - 1].is_ascii_alphabetic();
            if !prev_is_alpha {
                return true;
            }
        }
    }

    for marker in NON_EN_SINGLE_MARKERS {
        if tokens.iter().any(|t| t == marker) {
            return true;
        }
    }

    NON_EN_PHRASE_MARKERS
        .iter()
        .any(|seq| contains_word_seq(tokens, seq))
}

/// Hard English video validator (1:1 port of `outlier_hunter.py` `is_english_video`).
/// When `allow_non_en` is `true` (automatically enabled for non-`en` `--lang` searches), passes all languages.
pub fn is_english_video(
    title: &str,
    default_audio_language: Option<&str>,
    default_language: Option<&str>,
    allow_non_en: bool,
) -> bool {
    if allow_non_en {
        return true;
    }

    for raw in [default_audio_language, default_language]
        .into_iter()
        .flatten()
    {
        let lang = raw.trim().to_ascii_lowercase();
        if !lang.is_empty() && !lang.starts_with("en") && lang != "zxx" {
            return false;
        }
    }

    if has_non_latin_script(title) {
        return false;
    }

    let tokens = tokenize_words(title);
    if has_non_english_marker(title, &tokens) {
        return false;
    }

    let accented_count = title
        .chars()
        .filter(|ch| "éèêàùçñãõâîôûáíóúüÉÈÊÀÙÇÑÃÕÁÍÓÚÜ".contains(*ch))
        .count();
    accented_count < 2
}

fn contains_dollar_amount(text: &str) -> bool {
    let bytes = text.as_bytes();
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == b'$' && bytes[i + 1].is_ascii_digit() {
            return true;
        }
    }
    false
}

const OFF_TOPIC_SINGLE: &[&str] = &["trimester", "hezbollah", "mossad"];

const OFF_TOPIC_PHRASES: &[&[&str]] = &[
    &["your", "boss", "fired"],
    &["your", "boss", "replaced"],
    &["your", "boss", "denied"],
    &["your", "boss", "promoted"],
    &["your", "boss", "forced"],
    &["conception", "to", "birth"],
    &["baby", "is", "born"],
    &["one", "cell", "to", "birth"],
    &["military", "command"],
    &["saudi", "prince"],
    &["cracked", "neet"],
    &["creepiest", "photos"],
    &["creepiest", "internet"],
    &["creepy", "photos"],
    &["viral", "memes", "explained"],
    &["legendary", "memes", "explained"],
];

fn matches_off_topic_noise(title: &str, channel_title: &str) -> bool {
    if title.trim_start().to_ascii_lowercase().starts_with("pov:") {
        return true;
    }

    let combined = format!("{title} | {channel_title}");
    let tokens = tokenize_words(&combined);

    if OFF_TOPIC_SINGLE
        .iter()
        .any(|w| tokens.iter().any(|t| t == w))
    {
        return true;
    }

    if OFF_TOPIC_PHRASES
        .iter()
        .any(|seq| contains_word_seq(&tokens, seq))
    {
        return true;
    }

    // Check `neet in <digits> months`
    for win in tokens.windows(4) {
        if win[0] == "neet"
            && win[1] == "in"
            && win[2].chars().all(|c| c.is_ascii_digit())
            && win[3] == "months"
        {
            return true;
        }
    }

    false
}

fn matches_any_anchor(
    haystack: &str,
    tokens: &[String],
    anchors: &[&str],
    allow_dollar: bool,
) -> bool {
    if allow_dollar && contains_dollar_amount(haystack) {
        return true;
    }
    for anchor in anchors {
        if anchor.contains(' ') || anchor.contains('-') {
            let anchor_tokens = tokenize_words(anchor);
            let refs: Vec<&str> = anchor_tokens.iter().map(String::as_str).collect();
            if contains_word_seq(tokens, &refs) {
                return true;
            }
        } else if tokens.iter().any(|t| t == anchor) {
            return true;
        }
    }
    false
}

/// Paid-ad fake spike (<0.15% like/view ratio when likes > 0 and views >= 15,000) and domain relevance check.
/// Custom queries pass `enforce_domain_anchor = false` to unlock all topics while still blocking paid-ad spikes.
pub fn check_on_topic_and_organic(
    title: &str,
    description: &str,
    channel_title: &str,
    views: u64,
    likes: u64,
    pack_id: &str,
    enforce_domain_anchor: bool,
) -> Result<(), DropReason> {
    if likes > 0 && views >= 15_000 && (likes as f64 / views as f64) < 0.0015 {
        return Err(DropReason::PaidAdFakeSpike);
    }

    if !enforce_domain_anchor {
        return Ok(());
    }

    if matches_off_topic_noise(title, channel_title) {
        return Err(DropReason::OffTopicNoise);
    }

    let anchors = if pack_id.is_empty() {
        Some(TECH_BIZ_ANCHORS)
    } else {
        domain_anchors_for_pack(pack_id)
    };

    if let Some(anchor_list) = anchors {
        let desc_head: String = description.chars().take(200).collect();
        let combined = format!("{title} {desc_head}");
        let tokens = tokenize_words(&combined);
        let allow_dollar = matches!(
            pack_id,
            "" | PACK_INDIE_SAAS | PACK_TECH_AI | PACK_BIZ_FINANCE
        );
        if !matches_any_anchor(&combined, &tokens, anchor_list, allow_dollar) {
            return Err(DropReason::OffTopicNoise);
        }
    }

    Ok(())
}

const TEARDOWN_PHRASES: &[&[&str]] = &[
    &["how", "this"],
    &["we", "studied"],
    &["i", "studied"],
    &["we", "investigated"],
    &["i", "investigated"],
    &["we", "analyzed"],
    &["i", "analyzed"],
    &["we", "reverse", "engineered"],
    &["i", "reverse", "engineered"],
    &["the", "real", "math"],
    &["the", "dark", "side"],
    &["the", "hidden"],
    &["the", "secret"],
    &["the", "truth"],
    &["the", "rise"],
    &["the", "fall"],
    &["the", "business", "behind"],
    &["unit", "economics"],
    &["business", "model"],
    &["teardown"],
    &["breakdown"],
    &["quietly", "makes"],
    &["quietly", "printing"],
    &["what", "the", "heck", "is"],
    &["stupidly", "simple", "app"],
    &["boring", "app"],
    &["boring", "saas"],
    &["boring", "website"],
    &["boring", "github"],
];

const VLOG_PREFIXES: &[&[&str]] = &[
    &["how", "i"],
    &["how", "i'd"],
    &["if", "i", "was"],
    &["if", "i", "were"],
    &["if", "i", "had"],
    &["my", "exact"],
    &["my", "simple"],
    &["my", "honest"],
    &["i", "tried"],
    &["i", "built", "a", "new"],
    &["i", "quit"],
    &["i", "made", "my", "first"],
    &["watch", "me", "build"],
];

/// Classifies video title into third-person `Teardown` vs first-person `Vlog` (1:1 with `outlier_hunter.py`).
pub fn classify_content_style(title: &str) -> ContentStyle {
    let tokens = tokenize_words(title);

    // 1. Check explicit forensic teardown signals first
    if TEARDOWN_PHRASES
        .iter()
        .any(|seq| contains_word_seq(&tokens, seq))
    {
        return ContentStyle::Teardown;
    }

    // `why (?!i\b)[a-z0-9]` or `rebuilt [a-z0-9]+`
    for win in tokens.windows(2) {
        if win[0] == "why" && win[1] != "i" && !win[1].starts_with("i'") {
            return ContentStyle::Teardown;
        }
        if win[0] == "rebuilt" && !win[1].is_empty() {
            return ContentStyle::Teardown;
        }
    }

    // 2. Check leading first-person guru/vlog prefixes
    if VLOG_PREFIXES
        .iter()
        .any(|seq| starts_with_word_seq(&tokens, seq))
    {
        return ContentStyle::Vlog;
    }

    // 3. Default third-person (no i / my / me) -> Teardown, otherwise Vlog
    let has_first_person = tokens
        .iter()
        .any(|t| matches!(t.as_str(), "i" | "i'd" | "i'm" | "i've" | "my" | "me"));
    if has_first_person {
        ContentStyle::Vlog
    } else {
        ContentStyle::Teardown
    }
}

/// Computes integer median matching Python's `int(statistics.median(...))`.
pub fn compute_median_u64(values: &[u64]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted.get(mid).copied()
    } else {
        let low = sorted.get(mid - 1).copied()?;
        let high = sorted.get(mid).copied()?;
        Some(low + (high - low) / 2)
    }
}

/// Computes exact `f64` median across finite non-negative values.
pub fn compute_median_f64(values: &[f64]) -> Option<f64> {
    let mut clean: Vec<f64> = values
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    if clean.is_empty() {
        return None;
    }
    clean.sort_by(f64::total_cmp);
    let mid = clean.len() / 2;
    if clean.len() % 2 == 1 {
        clean.get(mid).copied()
    } else {
        let low = clean.get(mid - 1).copied()?;
        let high = clean.get(mid).copied()?;
        Some(f64::midpoint(low, high))
    }
}

/// Parses either an RFC 3339 timestamp (`"2026-12-22T11:37:00Z"`) or a `"YYYY-MM-DD"` date
/// into `DateTime<Utc>` (`"YYYY-MM-DD"` resolves to `00:00:00Z`).
pub fn parse_published_datetime_utc(raw: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&chrono::Utc));
    }
    let ymd = trimmed.get(..10)?;
    let date = chrono::NaiveDate::parse_from_str(ymd, "%Y-%m-%d").ok()?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc())
}

/// Reconstructs the snapshot reference clock (`published_at + age_hours`) for legacy cached
/// `VideoOutlier` records so sibling upload velocities remain deterministic across wall-clock drift.
pub fn derive_snapshot_reference_utc(
    published_at: &str,
    age_hours: f64,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let pub_dt = parse_published_datetime_utc(published_at)?;
    let safe_hours = if age_hours.is_finite() && age_hours > 0.0 {
        age_hours
    } else {
        24.0
    };
    let delta_secs = (safe_hours * 3_600.0).round() as i64;
    Some(pub_dt + chrono::Duration::seconds(delta_secs.max(900)))
}

/// Computes a single upload's hourly velocity (`VPH`, or daily-converted hourly run-rate when
/// `published_at` has `"YYYY-MM-DD"` day-only resolution) at `now_utc`.
pub fn compute_upload_hourly_velocity_at(
    views: u64,
    published_at: &str,
    now_utc: chrono::DateTime<chrono::Utc>,
) -> Option<f64> {
    if views == 0 {
        return None;
    }
    let trimmed = published_at.trim();
    let pub_dt = parse_published_datetime_utc(trimmed)?;
    let elapsed_hours = (now_utc - pub_dt).num_seconds().max(0) as f64 / 3_600.0;
    // Day-only strings ("YYYY-MM-DD", len <= 10) represent daily resolution (`>= 1.0d == 24.0h`),
    // whereas full RFC 3339 timestamps preserve exact sub-day hour precision (`>= 0.25h`).
    let effective_hours = if trimmed.len() <= 10 {
        elapsed_hours.max(24.0)
    } else {
        elapsed_hours.max(MIN_VELOCITY_AGE_HOURS)
    };
    Some(views as f64 / effective_hours)
}

/// Computes relative hourly velocity multiplier (`candidate_vph` vs median hourly velocity of
/// the channel's recent 15 cleaned long-form uploads).
///
/// Falls back cleanly to `fallback_outlier_multiplier` (or `1.0`) when `recent_uploads` lacks
/// parseable timestamps (e.g. legacy or synthetic records with empty `recent_uploads`).
pub fn compute_velocity_multiplier(
    target_video_id: &str,
    candidate_vph: f64,
    recent_uploads: &[ChannelRecentUpload],
    min_duration_sec: u32,
    now_utc: chrono::DateTime<chrono::Utc>,
    fallback_outlier_multiplier: f64,
) -> f64 {
    if !candidate_vph.is_finite() || candidate_vph <= 0.0 {
        return 0.0;
    }

    let mut other_vphs: Vec<f64> = Vec::with_capacity(recent_uploads.len());
    let mut all_vphs: Vec<f64> = Vec::with_capacity(recent_uploads.len());

    for u in recent_uploads {
        if u.duration_sec < min_duration_sec || u.views == 0 {
            continue;
        }
        if let Some(vph) = compute_upload_hourly_velocity_at(u.views, &u.published_at, now_utc) {
            all_vphs.push(vph);
            if u.video_id != target_video_id {
                other_vphs.push(vph);
            }
        }
    }

    let baseline_median_vph = if other_vphs.len() >= 2 {
        compute_median_f64(&other_vphs)
    } else {
        compute_median_f64(&all_vphs)
    };

    if let Some(med_vph) = baseline_median_vph {
        let safe_base = med_vph.max(MIN_BASELINE_VPH_FLOOR);
        round2(candidate_vph / safe_base)
    } else if fallback_outlier_multiplier.is_finite() && fallback_outlier_multiplier > 0.0 {
        round2(fallback_outlier_multiplier)
    } else {
        1.0
    }
}

/// Computes true long-form historical channel median, Streak Winner flag, and dual-track qualification.
/// Returns `None` if the candidate passes neither `vs_median >= min_multiplier` nor `views_to_subs >= min_views_to_subs`.
pub fn evaluate_outlier_metrics(
    target_video_id: &str,
    candidate_views: u64,
    subs: u64,
    content_style: ContentStyle,
    recent_uploads: &[ChannelRecentUpload],
    thresholds: OutlierThresholds,
) -> Option<OutlierMetrics> {
    let longform: Vec<(&str, u64)> = recent_uploads
        .iter()
        .filter(|u| u.duration_sec >= thresholds.min_duration_sec && u.views > 0)
        .map(|u| (u.video_id.as_str(), u.views))
        .collect();

    let other_views: Vec<u64> = longform
        .iter()
        .filter(|(vid, _)| *vid != target_video_id)
        .map(|(_, v)| *v)
        .collect();
    let all_lf_views: Vec<u64> = longform.iter().map(|(_, v)| *v).collect();

    let median_views = if other_views.len() >= 2 {
        compute_median_u64(&other_views).unwrap_or_else(|| subs.max(1))
    } else if let Some(med) = compute_median_u64(&all_lf_views) {
        med
    } else {
        subs.max(1)
    };

    let safe_median = median_views.max(100) as f64;
    let outlier_multiplier = round2(candidate_views as f64 / safe_median);
    let views_to_subs = if subs == 0 {
        0.0
    } else {
        round2(candidate_views as f64 / subs as f64)
    };
    let is_consistent_winner =
        subs > 0 && (median_views as f64 / subs as f64) >= 2.0 && all_lf_views.len() >= 3;

    let passes_median =
        thresholds.min_multiplier <= 0.0 || outlier_multiplier >= thresholds.min_multiplier;
    let passes_v2s = thresholds.min_views_to_subs <= 0.0
        || (subs > 0 && views_to_subs >= thresholds.min_views_to_subs);
    if !(passes_median || passes_v2s) {
        return None;
    }

    let effective_outlier_score = round2(outlier_multiplier.max(views_to_subs * 1.15));
    let teardown_priority_score = if content_style == ContentStyle::Teardown {
        round2(effective_outlier_score * 1.15)
    } else {
        effective_outlier_score
    };

    Some(OutlierMetrics {
        median_views,
        recent_longform_count: all_lf_views.len(),
        outlier_multiplier,
        views_to_subs,
        is_consistent_winner,
        effective_outlier_score,
        teardown_priority_score,
    })
}

/// Applies millisecond in-memory filters, multi-dimensional sort, and per-channel anti-flooding cap.
pub fn apply_local_filters(raw: &[Arc<VideoOutlier>], spec: &FilterSpec) -> Vec<Arc<VideoOutlier>> {
    let kw = spec.keyword.trim().to_ascii_lowercase();
    let max_age_hours = f64::from(spec.max_age_days) * 24.0;

    let mut filtered: Vec<Arc<VideoOutlier>> = raw
        .iter()
        .filter(|item| {
            if spec.max_subs > 0 && item.subs > spec.max_subs {
                return false;
            }
            if item.views < spec.min_views {
                return false;
            }
            if spec.min_multiplier > 0.0 || spec.min_views_to_subs > 0.0 {
                let passes_median =
                    spec.min_multiplier <= 0.0 || item.outlier_multiplier >= spec.min_multiplier;
                let passes_v2s = spec.min_views_to_subs <= 0.0
                    || (item.subs > 0 && item.views_to_subs >= spec.min_views_to_subs);
                if !(passes_median || passes_v2s) {
                    return false;
                }
            }
            if spec.max_age_days > 0 && item.effective_age_hours() > max_age_hours {
                return false;
            }
            if let Some(style) = spec.style
                && item.content_style != style
            {
                return false;
            }
            if let Some(ref pid) = spec.pack_id
                && !pid.is_empty()
                && item.pack_id != *pid
            {
                return false;
            }
            if spec.only_streak_winners && !item.is_consistent_winner {
                return false;
            }
            if !kw.is_empty() {
                let in_title = item.title.to_ascii_lowercase().contains(&kw);
                let in_channel = item.channel_title.to_ascii_lowercase().contains(&kw);
                let in_handle = item.channel_handle.to_ascii_lowercase().contains(&kw);
                if !(in_title || in_channel || in_handle) {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect();

    sort_outliers(&mut filtered, spec.sort_by);

    if spec.max_per_channel == 0 {
        return filtered;
    }

    let mut channel_counts: HashMap<String, usize> = HashMap::new();
    let mut capped = Vec::with_capacity(filtered.len());
    for item in &filtered {
        let count = channel_counts.get(&item.channel_id).copied().unwrap_or(0);
        if count < spec.max_per_channel {
            channel_counts.insert(item.channel_id.clone(), count + 1);
            capped.push(Arc::clone(item));
        }
    }
    capped
}

/// Applies local filters and returns an `O(1)`-cloneable immutable `imbl::Vector` snapshot for 120Hz rendering.
pub fn apply_local_filters_snapshot(
    raw: &[Arc<VideoOutlier>],
    spec: &FilterSpec,
) -> imbl::Vector<Arc<VideoOutlier>> {
    imbl::Vector::from(apply_local_filters(raw, spec))
}

/// Computes the Pacific Time (`America/Los_Angeles`) date (`YYYY-MM-DD`) and seconds until PT midnight reset.
pub fn pacific_date_and_seconds_until_reset(
    now_utc: chrono::DateTime<chrono::Utc>,
) -> (String, u64) {
    use chrono::TimeZone as _;
    use chrono_tz::America::Los_Angeles;

    let now_pt = now_utc.with_timezone(&Los_Angeles);
    let pt_date = now_pt.format("%Y-%m-%d").to_string();
    let seconds_until_reset = now_pt
        .date_naive()
        .succ_opt()
        .and_then(|next_day| next_day.and_hms_opt(0, 0, 0))
        .and_then(|naive_midnight| {
            Los_Angeles
                .from_local_datetime(&naive_midnight)
                .earliest()
                .or_else(|| Los_Angeles.from_local_datetime(&naive_midnight).latest())
        })
        .map_or_else(
            || {
                let elapsed = (now_pt.timestamp().rem_euclid(86_400)) as u64;
                86_400_u64.saturating_sub(elapsed)
            },
            |next_midnight_pt| {
                let diff = (next_midnight_pt.with_timezone(&chrono::Utc) - now_utc).num_seconds();
                u64::try_from(diff.max(0)).unwrap_or(0)
            },
        );
    (pt_date, seconds_until_reset)
}

/// Sorts outlier cards deterministically according to `SortBy`.
pub fn sort_outliers(items: &mut [Arc<VideoOutlier>], sort_by: SortBy) {
    items.sort_by(|a, b| {
        let primary = match sort_by {
            SortBy::TeardownPriority => b
                .teardown_priority_score
                .total_cmp(&a.teardown_priority_score),
            SortBy::OutlierMultiplier => b.outlier_multiplier.total_cmp(&a.outlier_multiplier),
            SortBy::VelocityMultiplier => b
                .effective_velocity_multiplier()
                .total_cmp(&a.effective_velocity_multiplier()),
            SortBy::ViewsPerHour => b
                .effective_views_per_hour()
                .cmp(&a.effective_views_per_hour()),
            SortBy::ViewsToSubs => b.views_to_subs.total_cmp(&a.views_to_subs),
            SortBy::TotalViews => b.views.cmp(&a.views),
            SortBy::ViewsPerDay => b.views_per_day.cmp(&a.views_per_day),
            SortBy::Newest => a.effective_age_hours().total_cmp(&b.effective_age_hours()),
            SortBy::LowestSubs => a.subs.cmp(&b.subs),
        };
        primary
            .then_with(|| b.views.cmp(&a.views))
            .then_with(|| a.video_id.cmp(&b.video_id))
    });
}
