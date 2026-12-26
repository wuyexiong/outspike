//! Zero-quota local forensic signal extractors (Step 1.1):
//! - Official YouTube chapter parsing from `VideoOutlier.description`
//! - Dual-track audience comment mining (10-second timestamp anchors + unmet demand/question signals)
//! - Transcript timestamp lookup helpers for cross-referencing audience reactions with spoken lines

use crate::{
    i18n::{Locale, tr::inspector},
    models::{HotComment, TranscriptSegment},
    scoring::format_duration,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// A single official video chapter parsed from a YouTube video description.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoChapter {
    pub start_sec: u32,
    pub end_sec: Option<u32>,
    pub title: String,
}

impl VideoChapter {
    /// Formats `start_sec` as tabular `MM:SS` or `H:MM:SS`.
    pub fn timestamp_label(&self) -> String {
        format_duration(self.start_sec)
    }

    /// Returns chapter length in seconds when `end_sec` is known.
    pub const fn duration_sec(&self) -> Option<u32> {
        match self.end_sec {
            Some(end) if end > self.start_sec => Some(end - self.start_sec),
            _ => None,
        }
    }
}

/// Compact viewer quote attached to a timestamp anchor cluster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentQuote {
    pub comment_id: String,
    pub author: String,
    pub like_count: u64,
    pub reply_count: u32,
    pub excerpt: String,
}

/// 10-second bucket clustering viewer comments that cite a specific moment in the video.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentTimeAnchor {
    pub bucket_start_sec: u32,
    pub anchor_sec: u32,
    pub mention_count: usize,
    pub total_likes: u64,
    pub sample_quotes: Vec<CommentQuote>,
}

impl CommentTimeAnchor {
    /// Formats the representative cited timestamp (`anchor_sec`) as `MM:SS` or `H:MM:SS`.
    pub fn timestamp_label(&self) -> String {
        format_duration(self.anchor_sec)
    }
}

/// Classification of high-leverage creator insights mined from audience comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DemandSignalKind {
    /// Viewer explicitly asks for a follow-up video, tutorial, or deeper breakdown.
    FollowUpRequest,
    /// Viewer raises a concrete unanswered question or workflow confusion.
    UnansweredQuestion,
    /// Viewer highlights an omitted caveat, counterpoint, or sparks multi-reply debate.
    OmissionOrDebate,
}

impl DemandSignalKind {
    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::FollowUpRequest => inspector::demand_follow_up(locale),
            Self::UnansweredQuestion => inspector::demand_question(locale),
            Self::OmissionOrDebate => inspector::demand_omission_debate(locale),
        }
    }
}

/// Single high-signal viewer comment surfaced as next-video demand or differentiation ammo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudienceDemandSignal {
    pub comment_id: String,
    pub author: String,
    pub kind: DemandSignalKind,
    pub like_count: u64,
    pub reply_count: u32,
    pub excerpt: String,
    pub signal_score: f64,
}

/// Dual-track local insights extracted at zero extra API quota from `HotComment`s.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CommentInsights {
    pub timestamp_anchors: Vec<CommentTimeAnchor>,
    pub demand_signals: Vec<AudienceDemandSignal>,
}

impl CommentInsights {
    pub fn is_empty(&self) -> bool {
        self.timestamp_anchors.is_empty() && self.demand_signals.is_empty()
    }
}

const MAX_ANCHOR_BUCKETS: usize = 8;
const MAX_QUOTES_PER_ANCHOR: usize = 2;
const MAX_DEMAND_SIGNALS: usize = 8;
const MAX_EXCERPT_CHARS: usize = 240;

// ── Shared Timestamp & Text Helpers ──

/// Parses a strict `M:SS`, `MM:SS`, `MMM:SS`, `H:MM:SS`, or `HH:MM:SS` token into seconds.
pub fn parse_timestamp_token(token: &str) -> Option<u32> {
    let mut parts = token.split(':');
    let first = parts.next()?;
    let second = parts.next()?;
    let third = parts.next();
    if parts.next().is_some() {
        return None;
    }

    match third {
        None => {
            if !(1..=3).contains(&first.len())
                || second.len() != 2
                || !first.bytes().all(|b| b.is_ascii_digit())
                || !second.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let mins: u32 = first.parse().ok()?;
            let secs: u32 = second.parse().ok()?;
            if secs >= 60 {
                return None;
            }
            mins.checked_mul(60)?.checked_add(secs)
        }
        Some(sec_str) => {
            if !(1..=2).contains(&first.len())
                || second.len() != 2
                || sec_str.len() != 2
                || !first.bytes().all(|b| b.is_ascii_digit())
                || !second.bytes().all(|b| b.is_ascii_digit())
                || !sec_str.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let hours: u32 = first.parse().ok()?;
            let mins: u32 = second.parse().ok()?;
            let secs: u32 = sec_str.parse().ok()?;
            if mins >= 60 || secs >= 60 {
                return None;
            }
            hours
                .checked_mul(3_600)?
                .checked_add(mins.checked_mul(60)?)?
                .checked_add(secs)
        }
    }
}

fn is_clock_meridiem_suffix(after: &str) -> bool {
    let trimmed = after.trim_start_matches([' ', '\t', ')', ']']);
    let word: String = trimmed
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect();
    word.eq_ignore_ascii_case("am") || word.eq_ignore_ascii_case("pm")
}

fn collapse_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let collapsed = collapse_whitespace(text);
    let mut chars = collapsed.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", taken.trim_end())
    } else {
        taken
    }
}

fn strip_list_bullet_prefix(line: &str) -> &str {
    let trimmed = line.trim_start();
    // Bullet prefixes like "- ", "* ", "• ", "· "
    for prefix in ["- ", "* ", "• ", "· ", "> "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }
    // Numbered list prefixes like "1. " or "02) " (never strip "1:05")
    let digit_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=2).contains(&digit_len) {
        let after_digits = &trimmed[digit_len..];
        if let Some(rest) = after_digits
            .strip_prefix(". ")
            .or_else(|| after_digits.strip_prefix(") "))
        {
            return rest.trim_start();
        }
    }
    trimmed
}

fn is_separator_char(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t' | '-' | '–' | '—' | ':' | '|' | '·' | '•' | '/' | '>'
    )
}

fn clean_chapter_title(raw: &str) -> Option<String> {
    let stripped = raw
        .trim()
        .trim_start_matches(is_separator_char)
        .trim_end_matches(is_separator_char)
        .trim();
    if stripped.is_empty() {
        return None;
    }
    let collapsed = collapse_whitespace(stripped);
    let lower = collapsed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.") {
        return None;
    }
    let char_count = collapsed.chars().count();
    if char_count == 0 || char_count > 180 {
        return None;
    }
    Some(collapsed)
}

fn parse_leading_chapter_line(line: &str) -> Option<(u32, String)> {
    let working = strip_list_bullet_prefix(line);
    let (closer, after_open) = if let Some(rest) = working.strip_prefix('[') {
        (Some(']'), rest)
    } else if let Some(rest) = working.strip_prefix('(') {
        (Some(')'), rest)
    } else {
        (None, working)
    };

    let ts_len = after_open
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b':')
        .count();
    if ts_len < 4 {
        return None;
    }

    let ts_slice = &after_open[..ts_len];
    let start_sec = parse_timestamp_token(ts_slice)?;
    let mut rest = &after_open[ts_len..];

    if let Some(expected_close) = closer {
        rest = rest.strip_prefix(expected_close)?;
    }

    if is_clock_meridiem_suffix(rest) {
        return None;
    }

    // Require clean boundary after the timestamp (separator, whitespace, '.', or non-ASCII text like CJK).
    // Reject decimal numbers like "12:30.5" or URLs/paths like "12:30/foo".
    if let Some(first_ch) = rest.chars().next() {
        let dot_before_digit = first_ch == '.'
            && rest
                .chars()
                .nth(1)
                .is_some_and(|next_ch| next_ch.is_ascii_digit());
        if first_ch.is_ascii_alphanumeric() || matches!(first_ch, '/' | ':') || dot_before_digit {
            return None;
        }
    }
    if let Some(after_dot) = rest.strip_prefix('.') {
        rest = after_dot;
    }

    // Handle range timestamps like "00:00 - 01:30 Intro" or "00:00 to 01:30 Intro".
    let trimmed_rest = rest.trim_start_matches(is_separator_char);
    let after_range_prefix = trimmed_rest
        .strip_prefix("to ")
        .or_else(|| trimmed_rest.strip_prefix("TO "))
        .or_else(|| trimmed_rest.strip_prefix("~"))
        .map_or(trimmed_rest, str::trim_start);

    let final_title_slice = {
        let end_ts_len = after_range_prefix
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b':')
            .count();
        if end_ts_len >= 4
            && let Some(end_sec) = parse_timestamp_token(&after_range_prefix[..end_ts_len])
            && end_sec > start_sec
        {
            let tail = &after_range_prefix[end_ts_len..];
            if tail
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '/' | ':'))
            {
                tail
            } else {
                rest
            }
        } else {
            rest
        }
    };

    let title = clean_chapter_title(final_title_slice)?;
    Some((start_sec, title))
}

fn parse_trailing_chapter_line(line: &str) -> Option<(u32, String)> {
    let working = strip_list_bullet_prefix(line).trim_end();
    if working.len() < 5 {
        return None;
    }

    let (opener, before_close) = if let Some(rest) = working.strip_suffix(']') {
        (Some('['), rest)
    } else if let Some(rest) = working.strip_suffix(')') {
        (Some('('), rest)
    } else {
        (None, working)
    };

    let ts_start = before_close
        .bytes()
        .rposition(|b| !(b.is_ascii_digit() || b == b':'))
        .map_or(0, |pos| pos + 1);
    let ts_slice = &before_close[ts_start..];
    let start_sec = parse_timestamp_token(ts_slice)?;

    let mut head = &before_close[..ts_start];
    if let Some(expected_open) = opener {
        head = head.strip_suffix(expected_open)?;
    }

    // Require a non-alphanumeric boundary before the trailing timestamp (and avoid "$10:00" or URLs).
    let prev_ch = head.chars().next_back()?;
    if prev_ch.is_ascii_alphanumeric() || matches!(prev_ch, '.' | '/' | ':' | '$') {
        return None;
    }

    let title = clean_chapter_title(head)?;
    Some((start_sec, title))
}

/// Parses official YouTube video chapters from a video `description` at zero extra API quota.
///
/// Supports leading (`00:00 Intro`, `[01:42] - Setup`, `00:00 - 01:30 Intro`) and trailing
/// (`Intro (00:00)`, `The Twist - 04:15`) formats, filters out URLs/clock times/out-of-range
/// numbers, and selects the longest monotonically increasing chapter block starting at `<= 15s`.
pub fn parse_description_chapters(
    description: &str,
    video_duration_sec: Option<u32>,
) -> Vec<VideoChapter> {
    let mut candidates: Vec<(u32, String)> = Vec::new();
    for raw_line in description.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            continue;
        }
        if let Some(parsed) =
            parse_leading_chapter_line(line).or_else(|| parse_trailing_chapter_line(line))
        {
            if let Some(dur) = video_duration_sec
                && dur > 0
                && parsed.0 >= dur
            {
                continue;
            }
            candidates.push(parsed);
        }
    }

    if candidates.len() < 2 {
        return Vec::new();
    }

    // Dynamic-programming Longest Increasing Subsequence (LIS) over candidate chapter lines,
    // anchored at any candidate starting at `<= 15s` so a single out-of-order teaser timestamp
    // (e.g. `19:30 Skip to repo` near the top) never drops the real chapter list below it.
    let n = candidates.len();
    let mut dp_len = vec![0usize; n];
    let mut dp_start_sec = vec![u32::MAX; n];
    let mut dp_prev: Vec<Option<usize>> = vec![None; n];

    for i in 0..n {
        if candidates[i].0 <= 15 {
            dp_len[i] = 1;
            dp_start_sec[i] = candidates[i].0;
        }
        for j in 0..i {
            if dp_len[j] > 0 && candidates[i].0 > candidates[j].0 {
                let cand_len = dp_len[j] + 1;
                let cand_start = dp_start_sec[j];
                if cand_len > dp_len[i] || (cand_len == dp_len[i] && cand_start < dp_start_sec[i]) {
                    dp_len[i] = cand_len;
                    dp_start_sec[i] = cand_start;
                    dp_prev[i] = Some(j);
                }
            }
        }
    }

    let mut best_end: Option<usize> = None;
    for i in 0..n {
        if dp_len[i] < 2 {
            continue;
        }
        let is_better = match best_end {
            None => true,
            Some(cur) => {
                dp_len[i] > dp_len[cur]
                    || (dp_len[i] == dp_len[cur] && dp_start_sec[i] < dp_start_sec[cur])
            }
        };
        if is_better {
            best_end = Some(i);
        }
    }

    let Some(mut cur_idx) = best_end else {
        return Vec::new();
    };
    let mut best_seq = Vec::with_capacity(dp_len[cur_idx]);
    loop {
        best_seq.push(candidates[cur_idx].clone());
        let Some(prev_idx) = dp_prev[cur_idx] else {
            break;
        };
        cur_idx = prev_idx;
    }
    best_seq.reverse();

    let len = best_seq.len();
    let mut chapters = Vec::with_capacity(len);
    for (idx, (start_sec, title)) in best_seq.iter().enumerate() {
        let end_sec = if idx + 1 < len {
            Some(best_seq[idx + 1].0)
        } else {
            video_duration_sec.filter(|&dur| dur > *start_sec)
        };
        chapters.push(VideoChapter {
            start_sec: *start_sec,
            end_sec,
            title: title.clone(),
        });
    }
    chapters
}

// ── Comment Dual-Track Insights Mining ──

/// Extracts all valid video timestamps embedded anywhere inside a free-form comment text.
pub fn extract_timestamps_from_text(text: &str, video_duration_sec: Option<u32>) -> Vec<u32> {
    let mut results = Vec::new();

    for raw_word in text.split_whitespace() {
        let lower = raw_word.to_ascii_lowercase();
        if lower.contains("://") || lower.starts_with("www.") {
            continue;
        }

        let bytes = raw_word.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if !bytes[i].is_ascii_digit() {
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b':') {
                i += 1;
            }
            let end = i;
            let slice = &raw_word[start..end];
            if !slice.contains(':') {
                continue;
            }

            let prev_ok = raw_word[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '/' | ':' | '$'));
            let after_slice = &raw_word[end..];
            let next_ok = after_slice.chars().next().is_none_or(|c| {
                let dot_before_digit = c == '.'
                    && after_slice
                        .chars()
                        .nth(1)
                        .is_some_and(|n| n.is_ascii_digit());
                !c.is_ascii_alphanumeric() && !matches!(c, '/' | ':') && !dot_before_digit
            });

            if !prev_ok || !next_ok || is_clock_meridiem_suffix(after_slice) {
                continue;
            }

            if let Some(secs) = parse_timestamp_token(slice) {
                if let Some(dur) = video_duration_sec
                    && dur > 0
                    && secs > dur
                {
                    continue;
                }
                results.push(secs);
            }
        }
    }

    // Filter out clock times where AM/PM sits in the immediately following whitespace token
    // (e.g. "I woke up at 9:30 AM").
    if !results.is_empty() {
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut clock_vals = Vec::new();
        for pair in words.windows(2) {
            if pair[1]
                .trim_matches(|c: char| !c.is_ascii_alphabetic())
                .eq_ignore_ascii_case("am")
                || pair[1]
                    .trim_matches(|c: char| !c.is_ascii_alphabetic())
                    .eq_ignore_ascii_case("pm")
            {
                let trimmed = pair[0].trim_matches(|c: char| !(c.is_ascii_digit() || c == ':'));
                if let Some(secs) = parse_timestamp_token(trimmed) {
                    clock_vals.push(secs);
                }
            }
        }
        if !clock_vals.is_empty() {
            for clock_sec in clock_vals {
                if let Some(pos) = results.iter().position(|&v| v == clock_sec) {
                    results.remove(pos);
                }
            }
        }
    }

    results
}

const SPAM_QUESTION_MARKERS: &[&str] = &[
    "who's watching in 202",
    "who is watching in 202",
    "whos watching in 202",
    "anyone watching in 202",
    "anyone else watching in",
    "anyone here in 202",
    "who else is here in 202",
    "anyone in 202",
    "谁在202",
    "还有人在202",
    "有人202",
];

const FOLLOW_UP_MARKERS: &[&str] = &[
    "make a video",
    "do a video",
    "next video",
    "part 2",
    "part two",
    "follow up",
    "follow-up",
    "tutorial on",
    "breakdown on",
    "breakdown of",
    "deep dive on",
    "deep dive into",
    "would love to see",
    "please cover",
    "please make",
    "can you cover",
    "can you review",
    "can you test",
    "can you explain",
    "could you make",
    "could you do",
    "should do a video",
    "出一期",
    "做一期",
    "下期",
    "催更",
    "求更",
    "求教程",
    "求分享",
    "讲讲",
    "展开讲",
    "能不能做",
    "能不能讲",
    "可以拆解",
];

const OMISSION_MARKERS: &[&str] = &[
    "you forgot",
    "you missed",
    "didn't mention",
    "did not mention",
    "never mentioned",
    "left out",
    "the catch is",
    "the downside",
    "the problem with",
    "i disagree",
    "misleading",
    "in reality",
    "worth noting",
    "major flaw",
    "biggest flaw",
    "one flaw",
    "actually,",
    "没提到",
    "漏了",
    "忽略了",
    "误区",
    "漏洞",
    "问题是",
    "缺点是",
    "其实不是",
    "不同意",
    "太片面",
    "补充一点",
    "还有一个坑",
];

const QUESTION_MARKERS: &[&str] = &[
    "how do you",
    "how did you",
    "how can i",
    "what tool",
    "which tool",
    "what software",
    "where can i",
    "why didn't",
    "why did",
    "why does",
    "does this work",
    "is this worth",
    "what about ",
    "anyone know",
    "wondering if",
    "请问",
    "怎么用",
    "怎么做",
    "如何",
    "用什么软件",
    "什么工具",
    "为什么不",
    "有没有替代",
];

fn classify_comment_demand(comment: &HotComment) -> Option<(DemandSignalKind, f64)> {
    let collapsed = collapse_whitespace(&comment.text);
    let char_count = collapsed.chars().count();
    if char_count < 14 {
        return None;
    }

    let lower: String = collapsed
        .chars()
        .map(crate::scoring::normalize_apostrophe)
        .flat_map(char::to_lowercase)
        .collect();
    if SPAM_QUESTION_MARKERS.iter().any(|m| lower.contains(m)) {
        return None;
    }

    let has_follow_up = FOLLOW_UP_MARKERS.iter().any(|m| lower.contains(m));
    let has_omission = OMISSION_MARKERS.iter().any(|m| lower.contains(m));
    let has_question_mark =
        (collapsed.contains('?') || collapsed.contains('？')) && char_count >= 18;
    let has_question_phrase = QUESTION_MARKERS.iter().any(|m| lower.contains(m));
    let is_high_reply_debate = comment.reply_count >= 5 && char_count >= 30;

    let (kind, base_weight) = if has_follow_up {
        (DemandSignalKind::FollowUpRequest, 32.0)
    } else if has_omission {
        (DemandSignalKind::OmissionOrDebate, 24.0)
    } else if has_question_mark || has_question_phrase {
        (DemandSignalKind::UnansweredQuestion, 18.0)
    } else if is_high_reply_debate {
        (DemandSignalKind::OmissionOrDebate, 16.0)
    } else {
        return None;
    };

    let like_boost = ((comment.like_count as f64) + 1.0).ln() * 10.0;
    let reply_boost = (f64::from(comment.reply_count) + 1.0).ln() * 14.0;
    let score = ((base_weight + like_boost + reply_boost) * 100.0).round() / 100.0;
    Some((kind, score))
}

#[derive(Default)]
struct AnchorBucketAcc {
    anchor_sec: u32,
    best_quote_likes: u64,
    mention_count: usize,
    total_likes: u64,
    quotes: Vec<CommentQuote>,
}

/// Extracts dual-track creator insights from already-loaded audience comments at zero API quota:
/// 1. `timestamp_anchors`: 10-second clustered viewer-cited moments sorted by resonance;
/// 2. `demand_signals`: follow-up requests, unanswered questions, and omission/debate triggers.
pub fn extract_comment_insights(
    comments: &[HotComment],
    video_duration_sec: Option<u32>,
) -> CommentInsights {
    if comments.is_empty() {
        return CommentInsights::default();
    }

    let mut buckets: BTreeMap<u32, AnchorBucketAcc> = BTreeMap::new();
    let mut demands: Vec<AudienceDemandSignal> = Vec::new();
    let mut seen_demand_ids: HashSet<&str> = HashSet::new();

    for comment in comments {
        // Track 1: 10-second timestamp buckets (deduplicated per comment per bucket)
        let timestamps = extract_timestamps_from_text(&comment.text, video_duration_sec);
        let mut seen_buckets_in_comment: HashSet<u32> = HashSet::new();
        for ts in timestamps {
            let bucket_start = (ts / 10) * 10;
            if !seen_buckets_in_comment.insert(bucket_start) {
                continue;
            }
            let acc = buckets.entry(bucket_start).or_default();
            if acc.mention_count == 0 || comment.like_count > acc.best_quote_likes {
                acc.anchor_sec = ts;
                acc.best_quote_likes = comment.like_count;
            }
            acc.mention_count += 1;
            acc.total_likes = acc.total_likes.saturating_add(comment.like_count);
            acc.quotes.push(CommentQuote {
                comment_id: comment.comment_id.clone(),
                author: comment.author.clone(),
                like_count: comment.like_count,
                reply_count: comment.reply_count,
                excerpt: truncate_chars(&comment.text, MAX_EXCERPT_CHARS),
            });
        }

        // Track 2: Unmet viewer demands, questions & debate triggers
        if seen_demand_ids.insert(comment.comment_id.as_str())
            && let Some((kind, signal_score)) = classify_comment_demand(comment)
        {
            demands.push(AudienceDemandSignal {
                comment_id: comment.comment_id.clone(),
                author: comment.author.clone(),
                kind,
                like_count: comment.like_count,
                reply_count: comment.reply_count,
                excerpt: truncate_chars(&comment.text, MAX_EXCERPT_CHARS),
                signal_score,
            });
        }
    }

    let mut timestamp_anchors: Vec<CommentTimeAnchor> = buckets
        .into_iter()
        .map(|(bucket_start_sec, mut acc)| {
            acc.quotes.sort_by(|a, b| {
                b.like_count
                    .cmp(&a.like_count)
                    .then_with(|| b.reply_count.cmp(&a.reply_count))
                    .then_with(|| a.comment_id.cmp(&b.comment_id))
            });
            acc.quotes.truncate(MAX_QUOTES_PER_ANCHOR);
            CommentTimeAnchor {
                bucket_start_sec,
                anchor_sec: acc.anchor_sec,
                mention_count: acc.mention_count,
                total_likes: acc.total_likes,
                sample_quotes: acc.quotes,
            }
        })
        .collect();

    timestamp_anchors.sort_by(|a, b| {
        b.total_likes
            .cmp(&a.total_likes)
            .then_with(|| b.mention_count.cmp(&a.mention_count))
            .then_with(|| a.bucket_start_sec.cmp(&b.bucket_start_sec))
    });
    timestamp_anchors.truncate(MAX_ANCHOR_BUCKETS);

    demands.sort_by(|a, b| {
        b.signal_score
            .total_cmp(&a.signal_score)
            .then_with(|| b.like_count.cmp(&a.like_count))
            .then_with(|| b.reply_count.cmp(&a.reply_count))
            .then_with(|| a.comment_id.cmp(&b.comment_id))
    });
    demands.truncate(MAX_DEMAND_SIGNALS);

    CommentInsights {
        timestamp_anchors,
        demand_signals: demands,
    }
}

/// Finds the closest spoken transcript excerpt around `target_sec` (within `[-5s, +12s]`)
/// so comment-cited timestamps can be cross-referenced directly against what the creator said.
pub fn find_transcript_excerpt_at(
    segments: &[TranscriptSegment],
    target_sec: u32,
) -> Option<String> {
    if segments.is_empty() {
        return None;
    }
    let target = f64::from(target_sec);
    let win_start = (target - 5.0).max(0.0);
    let win_end = target + 12.0;

    let mut matched: Vec<&str> = Vec::new();
    for seg in segments {
        let seg_end = seg.start_sec + seg.duration_sec.max(2.0);
        if seg_end >= win_start && seg.start_sec <= win_end {
            let trimmed = seg.text.trim();
            if !trimmed.is_empty() {
                matched.push(trimmed);
                if matched.len() >= 2 {
                    break;
                }
            }
        }
    }

    if matched.is_empty() {
        return None;
    }
    Some(truncate_chars(&matched.join(" "), 160))
}
