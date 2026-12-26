//! Language, off-topic noise, paid-ad fake spike, and domain-anchor hygiene guards.

use crate::niche_presets::{
    PACK_BIZ_FINANCE, PACK_INDIE_SAAS, TECH_BIZ_ANCHORS, domain_anchors_for_pack,
};

/// Reason a candidate video was rejected by the v2.1 hygiene guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropReason {
    ShortsOrTooShort,
    NonTargetLanguage,
    PaidAdFakeSpike,
    OffTopicNoise,
    BelowOutlierThreshold,
}

#[inline]
pub(crate) const fn normalize_apostrophe(ch: char) -> char {
    match ch {
        '\u{2018}' | '\u{2019}' | '\u{02BC}' => '\'',
        other => other,
    }
}

/// Tokenizes text into lowercase word tokens (preserving apostrophes inside ASCII words and
/// splitting cleanly at transitions between ASCII Latin/digits and CJK/non-ASCII scripts so
/// mixed titles like `"如何用Claude写代码"` emit `"claude"` as a distinct token).
pub(crate) fn tokenize_words(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut cur_is_ascii: Option<bool> = None;

    let flush = |cur: &mut String, cur_is_ascii: &mut Option<bool>, tokens: &mut Vec<String>| {
        if !cur.is_empty() {
            let trimmed = cur.trim_end_matches('\'');
            if !trimmed.is_empty() {
                tokens.push(trimmed.to_owned());
            }
            cur.clear();
        }
        *cur_is_ascii = None;
    };

    for raw_ch in text.chars() {
        let ch = normalize_apostrophe(raw_ch);
        if ch == '\'' && cur_is_ascii == Some(true) && !cur.is_empty() {
            cur.push('\'');
        } else if ch.is_alphanumeric() {
            let is_ascii = ch.is_ascii_alphanumeric();
            if let Some(prev_ascii) = cur_is_ascii
                && prev_ascii != is_ascii
            {
                flush(&mut cur, &mut cur_is_ascii, &mut tokens);
            }
            cur_is_ascii = Some(is_ascii);
            for lower in ch.to_lowercase() {
                cur.push(lower);
            }
        } else {
            flush(&mut cur, &mut cur_is_ascii, &mut tokens);
        }
    }
    flush(&mut cur, &mut cur_is_ascii, &mut tokens);
    tokens
}

pub(crate) fn contains_word_seq(tokens: &[String], seq: &[&str]) -> bool {
    if seq.is_empty() || tokens.len() < seq.len() {
        return false;
    }
    tokens
        .windows(seq.len())
        .any(|win| win.iter().zip(seq.iter()).all(|(a, b)| a == b))
}

pub(crate) fn starts_with_word_seq(tokens: &[String], seq: &[&str]) -> bool {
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
    "cibil",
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
/// Custom queries and non-English searches pass `enforce_domain_anchor = false` to unlock all topics
/// while still blocking paid-ad spikes.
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
        let allow_dollar = matches!(pack_id, "" | PACK_INDIE_SAAS | PACK_BIZ_FINANCE);
        if !matches_any_anchor(&combined, &tokens, anchor_list, allow_dollar) {
            return Err(DropReason::OffTopicNoise);
        }
    }

    Ok(())
}
