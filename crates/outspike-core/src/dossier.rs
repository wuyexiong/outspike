//! Tool-agnostic, objective `SourceDossier` fact-pack builder & renderer (Stage 4 / Step 4.3).
//!
//! Strictly decoupled from any downstream storytelling methodology, AI agent framework, prompt
//! rubric, or video renderer: emits pure high-density facts in UTF-8 JSON and clean Markdown
//! for either a single video (`1`) or a cross-source cohort (`2..=5` videos):
//! - Objective packaging & performance metrics (views, VPH, daily velocity, channel median,
//!   outlier multiplier, subs, publish time & age, duration, like/comment counts)
//! - Deduplicated & cleaned product / tool / repo / reference links mined from descriptions
//! - Official YouTube chapter outline
//! - Complete verbatim chapter-segmented timeline transcript (zero truncation)
//! - `Most Replayed` Top 3 retention peak windows with verbatim spoken quotes
//! - Audience questions, follow-up requests, omission/debate signals & timestamp hotspots

use crate::{
    CoreError, CoreResult,
    briefing::CompareVideoInput,
    forensics::{
        AudienceDemandSignal, CommentInsights, CommentTimeAnchor, VideoChapter,
        extract_comment_insights, parse_description_chapters,
    },
    i18n::Locale,
    models::{
        ContentStyle, HotComment, PLATFORM_YOUTUBE, TeardownMaterials, TranscriptSegment,
        VideoOutlier, VideoStudyNote,
    },
    retention::{
        PacingTelemetry, RetentionPeakWindow, SponsorSummary, VideoForensicsExt,
        bind_retention_peaks, compute_pacing_telemetry, summarize_sponsor_segments,
    },
    scoring::{compute_median_u64, format_compact_views, format_duration, round2},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

/// Schema identifier stamped onto serialized [`SourceDossier`] payloads.
pub const SOURCE_DOSSIER_SCHEMA_VERSION: &str = "outspike.source_dossier.v1";
/// Minimum videos required for a [`SourceDossier`] (single-video fact sheet).
pub const MIN_DOSSIER_VIDEOS: usize = 1;
/// Maximum videos allowed in a single cross-source [`SourceDossier`].
pub const MAX_DOSSIER_VIDEOS: usize = 5;

const MAX_REFERENCES_PER_VIDEO: usize = 40;
const MAX_SHARED_PAIN_POINTS: usize = 16;
const MAX_SHARED_PAIN_KEYWORDS: usize = 12;

fn default_platform_youtube() -> String {
    PLATFORM_YOUTUBE.to_owned()
}

fn default_schema_version() -> String {
    SOURCE_DOSSIER_SCHEMA_VERSION.to_owned()
}

// ── Description Product / Tool / Reference Link Extractor ──

/// Objective category of an external link extracted from a video description.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceLinkKind {
    CodeRepo,
    AppStore,
    ProductOrTool,
    ShortLink,
    VideoOrSocial,
}

impl ReferenceLinkKind {
    pub const fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::CodeRepo => locale.pick("Code / Package", "代码仓库 / 包"),
            Self::AppStore => locale.pick("App / Extension Store", "应用商店 / 插件"),
            Self::ProductOrTool => locale.pick("Product / Tool / Reference", "产品 / 工具 / 参考"),
            Self::ShortLink => locale.pick("Short / Affiliate Link", "短链 / 跳转链接"),
            Self::VideoOrSocial => locale.pick("Video / Social", "视频 / 社交主页"),
        }
    }

    const fn sort_rank(self) -> u8 {
        match self {
            Self::CodeRepo => 0,
            Self::AppStore => 1,
            Self::ProductOrTool => 2,
            Self::ShortLink => 3,
            Self::VideoOrSocial => 4,
        }
    }
}

/// Cleaned, deduplicated product, tool, code repo, or reference link parsed from a video description.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescriptionReference {
    pub label: String,
    pub url: String,
    pub domain: String,
    pub kind: ReferenceLinkKind,
}

const TRACKING_QUERY_KEYS: &[&str] = &[
    "fbclid",
    "gclid",
    "yclid",
    "mc_cid",
    "mc_eid",
    "si",
    "feature",
    "pp",
    "ref_src",
    "ref_url",
    "igshid",
    "_hsenc",
    "_hsmi",
    "spm",
    "vd_source",
    "share_source",
    "via",
];

const CODE_REPO_DOMAINS: &[&str] = &[
    "github.com",
    "gitlab.com",
    "codeberg.org",
    "bitbucket.org",
    "huggingface.co",
    "crates.io",
    "npmjs.com",
    "pypi.org",
    "pkg.go.dev",
];

const APP_STORE_DOMAINS: &[&str] = &[
    "apps.apple.com",
    "play.google.com",
    "chromewebstore.google.com",
    "chrome.google.com",
    "marketplace.visualstudio.com",
    "addons.mozilla.org",
    "store.steampowered.com",
];

const SHORT_LINK_DOMAINS: &[&str] = &[
    "bit.ly",
    "tinyurl.com",
    "t.co",
    "amzn.to",
    "geni.us",
    "dub.sh",
    "rebrand.ly",
    "ow.ly",
    "is.gd",
    "rb.gy",
    "cutt.ly",
    "shrsl.com",
    "go.magik.ly",
    "s.click.aliexpress.com",
];

const SOCIAL_OR_VIDEO_DOMAINS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "x.com",
    "twitter.com",
    "linkedin.com",
    "instagram.com",
    "tiktok.com",
    "facebook.com",
    "threads.net",
    "bsky.app",
    "discord.gg",
    "discord.com",
    "reddit.com",
    "t.me",
    "patreon.com",
    "buymeacoffee.com",
    "ko-fi.com",
    "linktr.ee",
    "beacons.ai",
];

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn domain_matches_any(domain: &str, patterns: &[&str]) -> bool {
    patterns
        .iter()
        .any(|pat| domain == *pat || domain.ends_with(&format!(".{pat}")))
}

fn classify_domain(domain: &str) -> ReferenceLinkKind {
    if domain_matches_any(domain, CODE_REPO_DOMAINS) {
        ReferenceLinkKind::CodeRepo
    } else if domain_matches_any(domain, APP_STORE_DOMAINS) {
        ReferenceLinkKind::AppStore
    } else if domain_matches_any(domain, SHORT_LINK_DOMAINS) {
        ReferenceLinkKind::ShortLink
    } else if domain_matches_any(domain, SOCIAL_OR_VIDEO_DOMAINS) {
        ReferenceLinkKind::VideoOrSocial
    } else {
        ReferenceLinkKind::ProductOrTool
    }
}

fn trim_trailing_url_punctuation(raw: &str) -> &str {
    let mut s = raw.trim();
    loop {
        let before = s;
        s = s.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '"', '`', '>', '}', ']']);
        if let Some(stripped) = s.strip_suffix(')') {
            let opens = stripped.chars().filter(|&c| c == '(').count();
            let closes = stripped.chars().filter(|&c| c == ')').count();
            if closes >= opens {
                s = stripped;
            }
        }
        if s == before {
            break;
        }
    }
    s
}

fn unwrap_youtube_redirect(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if !lower.contains("youtube.com/redirect") {
        return None;
    }
    let query_start = url.find('?')?;
    let query = &url[query_start + 1..];
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("q=") {
            let decoded = percent_decode_utf8(val);
            let trimmed = decoded.trim();
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

struct CleanedUrl {
    clean_url: String,
    dedup_key: String,
    domain: String,
    path: String,
}

fn clean_and_parse_url(raw_candidate: &str) -> Option<CleanedUrl> {
    let trimmed = trim_trailing_url_punctuation(raw_candidate);
    if trimmed.is_empty() {
        return None;
    }

    let with_scheme = if trimmed.len() >= 8
        && (trimmed[..7].eq_ignore_ascii_case("http://")
            || trimmed[..8].eq_ignore_ascii_case("https://"))
    {
        trimmed.to_owned()
    } else if trimmed.len() > 4 && trimmed[..4].eq_ignore_ascii_case("www.") {
        format!("https://{trimmed}")
    } else {
        return None;
    };

    let unwrapped = unwrap_youtube_redirect(&with_scheme).unwrap_or(with_scheme);
    let scheme_end = unwrapped.find("://")?;
    let scheme = unwrapped[..scheme_end].to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }

    let after_scheme = &unwrapped[scheme_end + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }

    let host_port = authority.to_ascii_lowercase();
    let host = host_port
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.');
    if host.len() < 3
        || !host.contains('.')
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    let tld = host.rsplit('.').next().unwrap_or("");
    if tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }

    let rest = &after_scheme[authority_end..];
    let (before_frag, _frag) = match rest.find('#') {
        Some(pos) => (&rest[..pos], Some(&rest[pos + 1..])),
        None => (rest, None),
    };
    let (raw_path, raw_query) = match before_frag.find('?') {
        Some(pos) => (&before_frag[..pos], Some(&before_frag[pos + 1..])),
        None => (before_frag, None),
    };

    let canonical_domain = host.strip_prefix("www.").unwrap_or(host).to_owned();
    let is_code_host = domain_matches_any(&canonical_domain, CODE_REPO_DOMAINS);

    let cleaned_query = raw_query.and_then(|q| {
        let kept: Vec<&str> = q
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter(|pair| {
                let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
                if key.is_empty() || key.starts_with("utm_") {
                    return false;
                }
                if key == "ref" && !is_code_host {
                    return false;
                }
                !TRACKING_QUERY_KEYS.contains(&key.as_str())
            })
            .collect();
        if kept.is_empty() {
            None
        } else {
            Some(kept.join("&"))
        }
    });

    let normalized_path = if raw_path == "/" {
        String::new()
    } else {
        raw_path.trim_end_matches('/').to_owned()
    };

    let mut clean_url = format!("{scheme}://{host_port}{normalized_path}");
    if let Some(ref q) = cleaned_query {
        clean_url.push('?');
        clean_url.push_str(q);
    }

    let mut dedup_key = format!("{canonical_domain}{normalized_path}");
    if let Some(ref q) = cleaned_query {
        dedup_key.push('?');
        dedup_key.push_str(q);
    }
    let dedup_key = dedup_key.to_ascii_lowercase();

    Some(CleanedUrl {
        clean_url,
        dedup_key,
        domain: canonical_domain,
        path: normalized_path,
    })
}

fn is_self_video_link(parsed: &CleanedUrl, self_video_id: Option<&str>) -> bool {
    let Some(vid) = self_video_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if parsed.domain == "youtu.be" && parsed.path.trim_start_matches('/') == vid {
        return true;
    }
    if (parsed.domain == "youtube.com" || parsed.domain == "m.youtube.com")
        && parsed.clean_url.contains(&format!("v={vid}"))
    {
        return true;
    }
    false
}

fn clean_context_label(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    for prefix in ["- ", "* ", "• ", "· ", "> ", "— ", "– "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
        }
    }
    // Strip leading "1. " or "02) "
    let digit_len = s.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=2).contains(&digit_len) {
        let after = &s[digit_len..];
        if let Some(rest) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
        {
            s = rest.trim_start();
        }
    }

    loop {
        let before = s;
        s = s
            .trim()
            .trim_end_matches([':', '：', '-', '–', '—', '|', '>', '=', '/', '(', '['])
            .trim_start_matches([':', '：', '-', '–', '—', '|', '(', '['])
            .trim();
        if s == before {
            break;
        }
    }

    if s.is_empty() {
        return None;
    }
    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = collapsed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.") {
        return None;
    }
    let char_count = collapsed.chars().count();
    if !(2..=96).contains(&char_count) {
        return None;
    }
    Some(collapsed)
}

fn fallback_label_from_url(parsed: &CleanedUrl) -> String {
    let segs: Vec<&str> = parsed
        .path
        .split('/')
        .filter(|s| !s.is_empty())
        .take(2)
        .collect();
    if domain_matches_any(&parsed.domain, CODE_REPO_DOMAINS) && segs.len() == 2 {
        return format!("{}/{}/{}", parsed.domain, segs[0], segs[1]);
    }
    if let Some(first) = segs.first()
        && !first.eq_ignore_ascii_case("watch")
        && first.len() <= 36
    {
        return format!("{}/{}", parsed.domain, first);
    }
    parsed.domain.clone()
}

fn extract_urls_on_line(line: &str) -> Vec<(Option<String>, String)> {
    let mut found: Vec<(Option<String>, String)> = Vec::new();
    let bytes = line.as_bytes();
    let mut cursor = 0usize;
    let mut label_start = 0usize;

    while cursor < bytes.len() {
        // 1. Markdown link `[label](url)`
        if bytes[cursor] == b'['
            && let Some(rel_close_bracket) = line[cursor + 1..].find("](")
        {
            let label_slice = &line[cursor + 1..cursor + 1 + rel_close_bracket];
            let url_start = cursor + 1 + rel_close_bracket + 2;
            if let Some(rel_close_paren) = line[url_start..].find(')') {
                let url_slice = &line[url_start..url_start + rel_close_paren];
                let url_lower = url_slice.trim().to_ascii_lowercase();
                if url_lower.starts_with("http://")
                    || url_lower.starts_with("https://")
                    || url_lower.starts_with("www.")
                {
                    found.push((
                        clean_context_label(label_slice),
                        url_slice.trim().to_owned(),
                    ));
                    cursor = url_start + rel_close_paren + 1;
                    label_start = cursor;
                    continue;
                }
            }
        }

        // 2. Plain `http://`, `https://`, or `www.` URL token
        let rest = &line[cursor..];
        let is_url_start = (rest.len() >= 8
            && (rest[..7].eq_ignore_ascii_case("http://")
                || rest[..8].eq_ignore_ascii_case("https://")))
            || (rest.len() > 4
                && rest[..4].eq_ignore_ascii_case("www.")
                && (cursor == 0
                    || !line[..cursor]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '.' || c == '/')));

        if is_url_start {
            let mut end = cursor;
            for (rel_idx, ch) in rest.char_indices() {
                if ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '`' | '，' | '。' | '、')
                {
                    break;
                }
                end = cursor + rel_idx + ch.len_utf8();
            }
            let raw_url = &line[cursor..end];
            let before_slice = &line[label_start..cursor];
            let label = clean_context_label(before_slice);
            found.push((label, raw_url.to_owned()));
            cursor = end;
            label_start = end;
            continue;
        }

        let step = rest.chars().next().map_or(1, char::len_utf8);
        cursor += step;
    }

    found
}

/// Extracts, cleans, categorizes, and deduplicates products, tools, repositories, and external
/// references from a YouTube video description at zero API quota.
pub fn extract_description_references(description: &str) -> Vec<DescriptionReference> {
    extract_description_references_for_video(description, None)
}

/// Same as [`extract_description_references`], additionally omitting self-links back to `video_id`.
pub fn extract_description_references_for_video(
    description: &str,
    self_video_id: Option<&str>,
) -> Vec<DescriptionReference> {
    if description.trim().is_empty() {
        return Vec::new();
    }

    let mut items: Vec<(usize, DescriptionReference)> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut prev_heading_line: Option<String> = None;

    for raw_line in description.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            prev_heading_line = None;
            continue;
        }

        let extracted = extract_urls_on_line(line);
        if extracted.is_empty() {
            // Remember a short heading line immediately above a standalone URL (e.g. "GitHub Repo:")
            let looks_like_heading = line.ends_with(':')
                || line.ends_with('：')
                || line.ends_with("->")
                || line.ends_with("=>");
            prev_heading_line = if looks_like_heading {
                clean_context_label(line)
            } else {
                None
            };
            continue;
        }

        let line_heading = prev_heading_line.take();
        let single_url_on_line = extracted.len() == 1;

        for (inline_label, raw_url) in extracted {
            let Some(parsed) = clean_and_parse_url(&raw_url) else {
                continue;
            };
            if is_self_video_link(&parsed, self_video_id) {
                continue;
            }

            let resolved_label = inline_label
                .or_else(|| {
                    if single_url_on_line {
                        line_heading.clone()
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| fallback_label_from_url(&parsed));
            let kind = classify_domain(&parsed.domain);

            if let Some(&existing_idx) = index_by_key.get(&parsed.dedup_key) {
                let existing = &mut items[existing_idx].1;
                let existing_is_fallback = existing.label == existing.domain
                    || existing.label.starts_with(&format!("{}/", existing.domain));
                let candidate_is_better = resolved_label != parsed.domain
                    && !resolved_label.starts_with(&format!("{}/", parsed.domain));
                if existing_is_fallback && candidate_is_better {
                    existing.label = resolved_label;
                }
                continue;
            }

            if items.len() >= MAX_REFERENCES_PER_VIDEO {
                break;
            }
            let ord = items.len();
            index_by_key.insert(parsed.dedup_key, ord);
            items.push((
                ord,
                DescriptionReference {
                    label: resolved_label,
                    url: parsed.clean_url,
                    domain: parsed.domain,
                    kind,
                },
            ));
        }
    }

    items.sort_by_key(|(ord, item)| (item.kind.sort_rank(), *ord));
    items.into_iter().map(|(_, item)| item).collect()
}

// ── Source Dossier Models ──

/// Whether a [`SourceDossier`] covers a single source video or a `2..=5` video cross-source synthesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DossierScope {
    Single,
    MultiSource,
}

/// Raw cached or live input bundle for one video entering [`build_source_dossier`].
#[derive(Clone, Debug)]
pub struct SourceDossierInput {
    pub outlier: VideoOutlier,
    pub materials: Option<TeardownMaterials>,
    pub forensics: Option<VideoForensicsExt>,
    pub study_note: Option<VideoStudyNote>,
}

impl From<CompareVideoInput> for SourceDossierInput {
    fn from(value: CompareVideoInput) -> Self {
        Self {
            outlier: value.outlier,
            materials: value.materials,
            forensics: value.forensics,
            study_note: value.study_note,
        }
    }
}

/// Purely objective packaging & performance metrics for one video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveVideoMetrics {
    pub views: u64,
    pub likes: u64,
    pub comments: u64,
    pub like_to_view_ratio_pct: f64,
    pub subs: u64,
    pub channel_median_views: u64,
    pub recent_longform_count: usize,
    pub outlier_multiplier: f64,
    #[serde(default)]
    pub velocity_multiplier: f64,
    pub views_to_subs: f64,
    pub views_per_hour: u64,
    pub views_per_day: u64,
    pub age_hours: f64,
    pub age_days: f64,
    pub published_at: String,
    pub duration_sec: u32,
    pub duration_fmt: String,
    pub is_consistent_winner: bool,
    pub is_fresh_hot_video: bool,
    pub content_style: ContentStyle,
}

/// Complete verbatim transcript lines belonging to one official chapter (or full unchaptered span).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChapterTranscriptSection {
    /// 1-based chapter index, or `None` for pre-chapter / unchaptered timeline.
    #[serde(default)]
    pub chapter_index: Option<usize>,
    pub chapter_title: String,
    pub start_sec: u32,
    #[serde(default)]
    pub end_sec: Option<u32>,
    pub timestamp_label: String,
    pub segments: Vec<TranscriptSegment>,
}

/// Single `Most Replayed` retention peak fact with verbatim transcript and optional comment anchor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetentionPeakFact {
    pub rank: usize,
    pub start_sec: u32,
    pub end_sec: u32,
    pub peak_sec: u32,
    pub time_range_label: String,
    pub peak_timestamp_label: String,
    pub intensity_pct: u32,
    #[serde(default)]
    pub chapter_title: Option<String>,
    #[serde(default)]
    pub verbatim_quote: Option<String>,
    #[serde(default)]
    pub comment_anchor_sec: Option<u32>,
    #[serde(default)]
    pub comment_anchor_mentions: usize,
    #[serde(default)]
    pub comment_anchor_likes: u64,
}

/// Honest coverage counters indicating which source signals were present locally/live.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DossierDataCoverage {
    pub has_chapters: bool,
    pub has_transcript: bool,
    pub transcript_segment_count: usize,
    pub has_comments: bool,
    pub comment_count: usize,
    pub has_retention_peaks: bool,
    pub reference_link_count: usize,
}

/// Objective per-video fact sheet inside a [`SourceDossier`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoSourceFactSheet {
    pub index: usize,
    pub video_id: String,
    pub url: String,
    pub thumbnail_url: String,
    pub title: String,
    pub channel_id: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub channel_url: String,
    pub metrics: ObjectiveVideoMetrics,
    #[serde(default)]
    pub description_references: Vec<DescriptionReference>,
    #[serde(default)]
    pub chapters: Vec<VideoChapter>,
    #[serde(default)]
    pub transcript_sections: Vec<ChapterTranscriptSection>,
    #[serde(default)]
    pub retention_peaks: Vec<RetentionPeakFact>,
    #[serde(default)]
    pub audience_questions_and_debates: Vec<AudienceDemandSignal>,
    #[serde(default)]
    pub comment_timestamp_hotspots: Vec<CommentTimeAnchor>,
    #[serde(default)]
    pub sponsor_summary: Option<SponsorSummary>,
    #[serde(default)]
    pub pacing: Option<PacingTelemetry>,
    #[serde(default)]
    pub study_note: Option<VideoStudyNote>,
    pub data_coverage: DossierDataCoverage,
}

/// Objective aggregate metrics across a `2..=5` video cross-source dossier.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrossSourceMetricsSummary {
    pub median_views: u64,
    pub max_views: u64,
    pub median_views_per_hour: u64,
    pub max_views_per_hour: u64,
    pub median_views_per_day: u64,
    pub max_views_per_day: u64,
    pub median_multiplier: f64,
    pub max_multiplier: f64,
    pub median_subs: u64,
    pub min_duration_sec: u32,
    pub avg_duration_sec: u32,
    pub max_duration_sec: u32,
    pub sources_with_transcript: usize,
    pub sources_with_comments: usize,
    pub sources_with_retention_peaks: usize,
}

/// Deduplicated product/tool/reference link merged across a `2..=5` video cohort.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggregatedReferenceLink {
    pub label: String,
    pub url: String,
    pub domain: String,
    pub kind: ReferenceLinkKind,
    pub source_video_ids: Vec<String>,
}

/// Audience question, follow-up request, or debate point attributed to its source video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossSourcePainPoint {
    pub kind: crate::forensics::DemandSignalKind,
    pub source_video_id: String,
    pub source_video_title: String,
    pub author: String,
    pub like_count: u64,
    pub reply_count: u32,
    pub signal_score: f64,
    pub excerpt: String,
}

/// Retention peak fact tagged with source video identity for cross-source comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossSourcePeakFact {
    pub source_video_id: String,
    pub source_video_title: String,
    pub rank: usize,
    pub time_range_label: String,
    pub peak_timestamp_label: String,
    pub intensity_pct: u32,
    #[serde(default)]
    pub chapter_title: Option<String>,
    #[serde(default)]
    pub verbatim_quote: Option<String>,
}

/// Cross-source factual synthesis populated when a [`SourceDossier`] merges `2..=5` videos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossSourceSynthesis {
    pub metrics_summary: CrossSourceMetricsSummary,
    #[serde(default)]
    pub shared_references: Vec<AggregatedReferenceLink>,
    #[serde(default)]
    pub all_unique_references: Vec<AggregatedReferenceLink>,
    #[serde(default)]
    pub shared_pain_points: Vec<CrossSourcePainPoint>,
    #[serde(default)]
    pub shared_pain_point_keywords: Vec<String>,
    #[serde(default)]
    pub cross_source_retention_peaks: Vec<CrossSourcePeakFact>,
}

/// Tool-agnostic, high-density factual Source Dossier for `1` video or `2..=5` merged videos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceDossier {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default = "default_platform_youtube")]
    pub platform: String,
    pub scope: DossierScope,
    pub video_count: usize,
    pub generated_at_unix: i64,
    pub sources: Vec<VideoSourceFactSheet>,
    #[serde(default)]
    pub cross_source_synthesis: Option<CrossSourceSynthesis>,
}

// ── Transcript Partitioning & Helper Functions ──

fn partition_transcript_by_chapters(
    transcript: &[TranscriptSegment],
    chapters: &[VideoChapter],
    video_duration_sec: u32,
) -> Vec<ChapterTranscriptSection> {
    if transcript.is_empty() {
        return Vec::new();
    }

    if chapters.is_empty() {
        let end_sec = (video_duration_sec > 0).then_some(video_duration_sec);
        return vec![ChapterTranscriptSection {
            chapter_index: None,
            chapter_title: "Full Transcript".to_owned(),
            start_sec: 0,
            end_sec,
            timestamp_label: "00:00".to_owned(),
            segments: transcript.to_vec(),
        }];
    }

    let mut pre_segments: Vec<TranscriptSegment> = Vec::new();
    let mut chapter_buckets: Vec<Vec<TranscriptSegment>> = vec![Vec::new(); chapters.len()];

    for seg in transcript {
        let threshold = seg.start_sec + 1.0;
        if let Some(ch_idx) = chapters
            .iter()
            .rposition(|ch| f64::from(ch.start_sec) <= threshold)
        {
            chapter_buckets[ch_idx].push(seg.clone());
        } else {
            pre_segments.push(seg.clone());
        }
    }

    let mut sections = Vec::with_capacity(chapters.len() + usize::from(!pre_segments.is_empty()));
    if !pre_segments.is_empty() {
        sections.push(ChapterTranscriptSection {
            chapter_index: None,
            chapter_title: "Opening (Pre-Chapter)".to_owned(),
            start_sec: 0,
            end_sec: chapters.first().map(|c| c.start_sec),
            timestamp_label: "00:00".to_owned(),
            segments: pre_segments,
        });
    }

    for (idx, (ch, segs)) in chapters.iter().zip(chapter_buckets).enumerate() {
        if segs.is_empty() {
            continue;
        }
        sections.push(ChapterTranscriptSection {
            chapter_index: Some(idx + 1),
            chapter_title: ch.title.clone(),
            start_sec: ch.start_sec,
            end_sec: ch.end_sec,
            timestamp_label: ch.timestamp_label(),
            segments: segs,
        });
    }

    sections
}

fn convert_retention_peak(peak: &RetentionPeakWindow) -> RetentionPeakFact {
    RetentionPeakFact {
        rank: peak.rank,
        start_sec: peak.start_sec.max(0.0).floor() as u32,
        end_sec: peak.end_sec.max(0.0).round() as u32,
        peak_sec: peak.peak_sec.max(0.0).floor() as u32,
        time_range_label: peak.time_range_label(),
        peak_timestamp_label: peak.peak_timestamp_label(),
        intensity_pct: peak.intensity_pct(),
        chapter_title: peak.chapter_title.clone(),
        verbatim_quote: peak
            .transcript_excerpt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        comment_anchor_sec: peak.comment_anchor_sec,
        comment_anchor_mentions: peak.comment_anchor_mentions,
        comment_anchor_likes: peak.comment_anchor_likes,
    }
}

fn compute_median_f64(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        round2(sorted[mid])
    } else {
        round2(f64::midpoint(sorted[mid - 1], sorted[mid]))
    }
}

const PAIN_STOPWORDS_EN: &[&str] = &[
    "the",
    "and",
    "for",
    "with",
    "that",
    "this",
    "from",
    "your",
    "you",
    "how",
    "why",
    "what",
    "when",
    "are",
    "was",
    "were",
    "into",
    "about",
    "after",
    "before",
    "over",
    "under",
    "just",
    "really",
    "actually",
    "using",
    "used",
    "make",
    "makes",
    "made",
    "video",
    "youtube",
    "channel",
    "would",
    "could",
    "should",
    "have",
    "has",
    "had",
    "will",
    "can",
    "please",
    "thank",
    "thanks",
    "great",
    "good",
    "very",
    "more",
    "most",
    "some",
    "than",
    "their",
    "they",
    "them",
    "there",
    "here",
    "also",
    "been",
    "does",
    "dont",
    "didnt",
    "forgot",
    "missed",
    "mention",
    "mentioned",
    "follow",
    "part",
    "next",
    "work",
    "does",
    "much",
    "many",
];

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
    )
}

fn extract_pain_point_terms(text: &str) -> HashSet<String> {
    let mut terms = HashSet::new();
    let lower = text.to_ascii_lowercase();
    for raw in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if raw.len() >= 4
            && !raw.bytes().all(|b| b.is_ascii_digit())
            && !PAIN_STOPWORDS_EN.contains(&raw)
        {
            terms.insert(raw.to_owned());
        }
    }
    let mut run: Vec<char> = Vec::new();
    let flush = |chars: &mut Vec<char>, out: &mut HashSet<String>| {
        if chars.len() >= 2 {
            for win in chars.windows(2) {
                let gram: String = win.iter().collect();
                out.insert(gram);
            }
        }
        chars.clear();
    };
    for ch in text.chars() {
        if is_cjk_char(ch) {
            run.push(ch);
        } else {
            flush(&mut run, &mut terms);
        }
    }
    flush(&mut run, &mut terms);
    terms
}

/// Builds a strictly tool-agnostic [`SourceDossier`] for `1` video or `2..=5` merged videos.
pub fn build_source_dossier(
    inputs: &[SourceDossierInput],
    generated_at_unix: i64,
) -> CoreResult<SourceDossier> {
    let mut seen_ids = HashSet::new();
    let mut deduped: Vec<&SourceDossierInput> = Vec::with_capacity(inputs.len());
    for item in inputs {
        let vid = item.outlier.video_id.trim();
        if !vid.is_empty() && seen_ids.insert(vid.to_owned()) {
            deduped.push(item);
        }
    }

    if deduped.len() < MIN_DOSSIER_VIDEOS || deduped.len() > MAX_DOSSIER_VIDEOS {
        return Err(CoreError::InvalidInput(format!(
            "SourceDossier requires {MIN_DOSSIER_VIDEOS} to {MAX_DOSSIER_VIDEOS} distinct videos (received {})",
            deduped.len()
        )));
    }

    let mut sources = Vec::with_capacity(deduped.len());
    for (idx, item) in deduped.iter().enumerate() {
        let v = &item.outlier;
        let comments: &[HotComment] = item
            .materials
            .as_ref()
            .map_or(&[], |m| m.comments.as_slice());
        let transcript: &[TranscriptSegment] = item
            .materials
            .as_ref()
            .map_or(&[], |m| m.transcript.as_slice());

        let chapters = {
            let parsed = parse_description_chapters(&v.description, Some(v.duration_sec));
            if parsed.is_empty() {
                item.forensics
                    .as_ref()
                    .map_or_else(Vec::new, |f| f.chapters.clone())
            } else {
                parsed
            }
        };

        let comment_insights = if comments.is_empty() {
            item.forensics
                .as_ref()
                .map_or_else(CommentInsights::default, |f| f.comment_insights.clone())
        } else {
            extract_comment_insights(comments, Some(v.duration_sec))
        };

        let retention_peaks: Vec<RetentionPeakFact> = item
            .forensics
            .as_ref()
            .and_then(|f| f.heatmap.clone())
            .map_or_else(Vec::new, |mut curve| {
                bind_retention_peaks(&mut curve, transcript, &chapters, &comment_insights);
                curve
                    .peak_windows
                    .iter()
                    .take(3)
                    .map(convert_retention_peak)
                    .collect()
            });

        let description_references =
            extract_description_references_for_video(&v.description, Some(&v.video_id));

        let transcript_sections =
            partition_transcript_by_chapters(transcript, &chapters, v.duration_sec);

        let sponsor_summary = item
            .forensics
            .as_ref()
            .and_then(|f| summarize_sponsor_segments(&f.sponsor_segments, v.duration_sec));

        let pacing = item
            .forensics
            .as_ref()
            .and_then(|f| f.pacing.clone())
            .or_else(|| compute_pacing_telemetry(transcript));

        let like_to_view_ratio_pct = if v.views > 0 {
            round2((v.likes as f64 / v.views as f64) * 100.0)
        } else {
            0.0
        };

        let metrics = ObjectiveVideoMetrics {
            views: v.views,
            likes: v.likes,
            comments: v.comments,
            like_to_view_ratio_pct,
            subs: v.subs,
            channel_median_views: v.median_views,
            recent_longform_count: v.recent_longform_count,
            outlier_multiplier: round2(v.outlier_multiplier),
            velocity_multiplier: round2(v.effective_velocity_multiplier()),
            views_to_subs: round2(v.views_to_subs),
            views_per_hour: v.effective_views_per_hour(),
            views_per_day: v.views_per_day,
            age_hours: round2(v.effective_age_hours()),
            age_days: round2(v.age_days),
            published_at: v.published_at.clone(),
            duration_sec: v.duration_sec,
            duration_fmt: v.duration_fmt.clone(),
            is_consistent_winner: v.is_consistent_winner,
            is_fresh_hot_video: v.is_fresh_hot_video(),
            content_style: v.content_style,
        };

        let data_coverage = DossierDataCoverage {
            has_chapters: !chapters.is_empty(),
            has_transcript: !transcript.is_empty(),
            transcript_segment_count: transcript.len(),
            has_comments: !comments.is_empty() || !comment_insights.is_empty(),
            comment_count: comments.len(),
            has_retention_peaks: !retention_peaks.is_empty(),
            reference_link_count: description_references.len(),
        };

        sources.push(VideoSourceFactSheet {
            index: idx + 1,
            video_id: v.video_id.clone(),
            url: v.url.clone(),
            thumbnail_url: v.thumbnail_url.clone(),
            title: v.title.clone(),
            channel_id: v.channel_id.clone(),
            channel_title: v.channel_title.clone(),
            channel_handle: v.channel_handle.clone(),
            channel_url: v.channel_url.clone(),
            metrics,
            description_references,
            chapters,
            transcript_sections,
            retention_peaks,
            audience_questions_and_debates: comment_insights.demand_signals,
            comment_timestamp_hotspots: comment_insights.timestamp_anchors,
            sponsor_summary,
            pacing,
            study_note: item.study_note.clone(),
            data_coverage,
        });
    }

    let (scope, cross_source_synthesis) = if sources.len() >= 2 {
        (
            DossierScope::MultiSource,
            Some(build_cross_source_synthesis(&sources)),
        )
    } else {
        (DossierScope::Single, None)
    };

    Ok(SourceDossier {
        schema_version: SOURCE_DOSSIER_SCHEMA_VERSION.to_owned(),
        platform: PLATFORM_YOUTUBE.to_owned(),
        scope,
        video_count: sources.len(),
        generated_at_unix,
        sources,
        cross_source_synthesis,
    })
}

fn build_cross_source_synthesis(sources: &[VideoSourceFactSheet]) -> CrossSourceSynthesis {
    let n = sources.len();
    let views: Vec<u64> = sources.iter().map(|s| s.metrics.views).collect();
    let hourly_rates: Vec<u64> = sources.iter().map(|s| s.metrics.views_per_hour).collect();
    let daily_rates: Vec<u64> = sources.iter().map(|s| s.metrics.views_per_day).collect();
    let mults: Vec<f64> = sources
        .iter()
        .map(|s| s.metrics.outlier_multiplier)
        .collect();
    let subs: Vec<u64> = sources.iter().map(|s| s.metrics.subs).collect();
    let durs: Vec<u32> = sources.iter().map(|s| s.metrics.duration_sec).collect();

    let metrics_summary = CrossSourceMetricsSummary {
        median_views: compute_median_u64(&views).unwrap_or(0),
        max_views: views.iter().copied().max().unwrap_or(0),
        median_views_per_hour: compute_median_u64(&hourly_rates).unwrap_or(0),
        max_views_per_hour: hourly_rates.iter().copied().max().unwrap_or(0),
        median_views_per_day: compute_median_u64(&daily_rates).unwrap_or(0),
        max_views_per_day: daily_rates.iter().copied().max().unwrap_or(0),
        median_multiplier: compute_median_f64(&mults),
        max_multiplier: round2(mults.iter().copied().fold(0.0_f64, f64::max)),
        median_subs: compute_median_u64(&subs).unwrap_or(0),
        min_duration_sec: durs.iter().copied().min().unwrap_or(0),
        avg_duration_sec: if n == 0 {
            0
        } else {
            (durs.iter().map(|&d| u64::from(d)).sum::<u64>() / n as u64) as u32
        },
        max_duration_sec: durs.iter().copied().max().unwrap_or(0),
        sources_with_transcript: sources
            .iter()
            .filter(|s| s.data_coverage.has_transcript)
            .count(),
        sources_with_comments: sources
            .iter()
            .filter(|s| s.data_coverage.has_comments)
            .count(),
        sources_with_retention_peaks: sources
            .iter()
            .filter(|s| s.data_coverage.has_retention_peaks)
            .count(),
    };

    // Merge description references by canonical URL key
    let mut merged_refs: Vec<(usize, AggregatedReferenceLink)> = Vec::new();
    let mut ref_idx_by_key: HashMap<String, usize> = HashMap::new();
    for src in sources {
        for r in &src.description_references {
            let key = clean_and_parse_url(&r.url)
                .map_or_else(|| r.url.to_ascii_lowercase(), |c| c.dedup_key);
            if let Some(&idx) = ref_idx_by_key.get(&key) {
                let entry = &mut merged_refs[idx].1;
                if !entry.source_video_ids.contains(&src.video_id) {
                    entry.source_video_ids.push(src.video_id.clone());
                }
            } else {
                let ord = merged_refs.len();
                ref_idx_by_key.insert(key, ord);
                merged_refs.push((
                    ord,
                    AggregatedReferenceLink {
                        label: r.label.clone(),
                        url: r.url.clone(),
                        domain: r.domain.clone(),
                        kind: r.kind,
                        source_video_ids: vec![src.video_id.clone()],
                    },
                ));
            }
        }
    }

    merged_refs.sort_by(|(ord_a, a), (ord_b, b)| {
        b.source_video_ids
            .len()
            .cmp(&a.source_video_ids.len())
            .then_with(|| a.kind.sort_rank().cmp(&b.kind.sort_rank()))
            .then_with(|| ord_a.cmp(ord_b))
    });

    let all_unique_references: Vec<AggregatedReferenceLink> =
        merged_refs.into_iter().map(|(_, item)| item).collect();
    let shared_references: Vec<AggregatedReferenceLink> = all_unique_references
        .iter()
        .filter(|r| r.source_video_ids.len() >= 2)
        .cloned()
        .collect();

    // Round-robin merge audience questions & debates across sources
    let per_source_pains: Vec<Vec<CrossSourcePainPoint>> = sources
        .iter()
        .map(|src| {
            src.audience_questions_and_debates
                .iter()
                .take(5)
                .map(|sig| CrossSourcePainPoint {
                    kind: sig.kind,
                    source_video_id: src.video_id.clone(),
                    source_video_title: src.title.clone(),
                    author: sig.author.clone(),
                    like_count: sig.like_count,
                    reply_count: sig.reply_count,
                    signal_score: sig.signal_score,
                    excerpt: sig.excerpt.clone(),
                })
                .collect()
        })
        .collect();

    let mut shared_pain_points = Vec::new();
    let max_slot = per_source_pains.iter().map(Vec::len).max().unwrap_or(0);
    for slot in 0..max_slot {
        let mut slot_items: Vec<CrossSourcePainPoint> = per_source_pains
            .iter()
            .filter_map(|list| list.get(slot).cloned())
            .collect();
        slot_items.sort_by(|a, b| {
            b.signal_score
                .total_cmp(&a.signal_score)
                .then_with(|| b.like_count.cmp(&a.like_count))
        });
        shared_pain_points.extend(slot_items);
        if shared_pain_points.len() >= MAX_SHARED_PAIN_POINTS {
            break;
        }
    }
    shared_pain_points.truncate(MAX_SHARED_PAIN_POINTS);

    // Objective cross-source recurring terms inside audience pain points (>= 2 distinct videos)
    let mut term_videos: HashMap<String, HashSet<&str>> = HashMap::new();
    for src in sources {
        let mut terms_in_src = HashSet::new();
        for sig in &src.audience_questions_and_debates {
            terms_in_src.extend(extract_pain_point_terms(&sig.excerpt));
        }
        for term in terms_in_src {
            term_videos
                .entry(term)
                .or_default()
                .insert(src.video_id.as_str());
        }
    }
    let mut shared_kw_pairs: Vec<(String, usize)> = term_videos
        .into_iter()
        .filter(|(_, vids)| vids.len() >= 2)
        .map(|(term, vids)| (term, vids.len()))
        .collect();
    shared_kw_pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let shared_pain_point_keywords: Vec<String> = shared_kw_pairs
        .into_iter()
        .take(MAX_SHARED_PAIN_KEYWORDS)
        .map(|(t, _)| t)
        .collect();

    let mut cross_source_retention_peaks = Vec::new();
    for src in sources {
        for peak in src.retention_peaks.iter().take(2) {
            cross_source_retention_peaks.push(CrossSourcePeakFact {
                source_video_id: src.video_id.clone(),
                source_video_title: src.title.clone(),
                rank: peak.rank,
                time_range_label: peak.time_range_label.clone(),
                peak_timestamp_label: peak.peak_timestamp_label.clone(),
                intensity_pct: peak.intensity_pct,
                chapter_title: peak.chapter_title.clone(),
                verbatim_quote: peak.verbatim_quote.clone(),
            });
        }
    }

    CrossSourceSynthesis {
        metrics_summary,
        shared_references,
        all_unique_references,
        shared_pain_points,
        shared_pain_point_keywords,
        cross_source_retention_peaks,
    }
}

// ── Serialization & Tool-Agnostic Markdown Renderer ──

/// Serializes a [`SourceDossier`] as pretty-printed UTF-8 JSON with a trailing newline.
pub fn serialize_source_dossier_json(dossier: &SourceDossier) -> CoreResult<String> {
    let mut payload = serde_json::to_string_pretty(dossier)?;
    payload.push('\n');
    Ok(payload)
}

fn format_age_label(metrics: &ObjectiveVideoMetrics, locale: Locale) -> String {
    if metrics.age_hours > 0.0 && metrics.age_hours < 48.0 {
        format!(
            "{:.1}{}",
            metrics.age_hours,
            locale.pick("h ago", " 小时前")
        )
    } else {
        format!(
            "{}{}",
            metrics.age_days.round() as u32,
            locale.pick("d ago", " 天前")
        )
    }
}

fn render_single_fact_sheet_sections(
    out: &mut String,
    src: &VideoSourceFactSheet,
    heading_prefix: &str,
    locale: Locale,
) {
    let m = &src.metrics;

    // 1. Objective Packaging & Performance Metrics
    let _ = writeln!(
        out,
        "{heading_prefix} {}",
        locale.pick("Objective Packaging & Hard Metrics", "客观打包硬指标")
    );
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {}",
        locale.pick("Channel", "频道"),
        src.channel_title,
        src.channel_handle,
        locale.pick("Subscribers", "订阅数"),
        format_compact_views(m.subs)
    );
    let _ = writeln!(
        out,
        "- {}: {} | {}: {}/h | {}: {}/d",
        locale.pick("Views", "播放量"),
        format_compact_views(m.views),
        locale.pick("VPH", "小时流速 VPH"),
        format_compact_views(m.views_per_hour),
        locale.pick("Daily Velocity", "日均流速"),
        format_compact_views(m.views_per_day)
    );
    let _ = writeln!(
        out,
        "- {}: {} ({} {}) | {}: {:.2}x | {}: {:.2}x | {}: {:.2}x",
        locale.pick("Channel Median", "频道长片中位数"),
        format_compact_views(m.channel_median_views),
        m.recent_longform_count,
        locale.pick("uploads", "期样本"),
        locale.pick("Channel Multiplier", "频道异常倍数"),
        m.outlier_multiplier,
        locale.pick("Velocity Multiplier", "相对流速倍数"),
        m.velocity_multiplier,
        locale.pick("Views/Subs", "播粉比"),
        m.views_to_subs
    );
    let _ = writeln!(
        out,
        "- {}: {} ({}) | {}: {} ({}s)",
        locale.pick("Published", "发布时间"),
        m.published_at,
        format_age_label(m, locale),
        locale.pick("Duration", "视频时长"),
        m.duration_fmt,
        m.duration_sec
    );
    let _ = writeln!(
        out,
        "- {}: {} likes ({:.2}%) / {} comments | {}: {}",
        locale.pick("Engagement", "互动数据"),
        format_compact_views(m.likes),
        m.like_to_view_ratio_pct,
        format_compact_views(m.comments),
        locale.pick("Thumbnail", "封面链接"),
        src.thumbnail_url
    );
    if let Some(ref sb) = src.sponsor_summary {
        let first = sb
            .first_sponsor_timestamp_label()
            .unwrap_or_else(|| "-".to_owned());
        let ratio = sb
            .effective_content_ratio_pct
            .map_or_else(|| "-".to_owned(), |r| format!("{r:.1}%"));
        let _ = writeln!(
            out,
            "- SponsorBlock: {} {} | {} {} ({:.0}s) | {}: {}",
            locale.pick("first segment at", "首个标记"),
            first,
            sb.segment_count,
            locale.pick("segments", "段"),
            sb.total_skippable_sec,
            locale.pick("non-sponsor ratio", "非赞助时长占比"),
            ratio
        );
    }
    if let Some(ref p) = src.pacing {
        let unit = p.unit.short_label(locale);
        let _ = writeln!(
            out,
            "- {}: {} {} {} / {} {} {} | {}: {}",
            locale.pick("Speaking Pace", "口播语速"),
            locale.pick("00:00-00:45", "前45秒"),
            p.hook_pace.round() as u64,
            unit,
            locale.pick("00:45+", "正片"),
            p.body_pace.round() as u64,
            unit,
            locale.pick("Numeric mentions", "数字提及次数"),
            p.numeric_evidence_count
        );
    }
    if let Some(ref note) = src.study_note
        && !note.takeaway_note.trim().is_empty()
    {
        let _ = writeln!(
            out,
            "- {}: [{}] {}",
            locale.pick("Saved Note", "本地备注"),
            note.workflow_status.label(locale),
            note.takeaway_note.trim()
        );
    }

    // 2. Description Products, Tools & Reference Links
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Extracted Products, Tools & Reference Links",
            "简介提取的产品、工具与参考外链"
        )
    );
    if src.description_references.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No external links found in video description.)",
                "（视频简介中未检测到外部链接。）"
            )
        );
    } else {
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            locale.pick("Category", "类型"),
            locale.pick("Label", "名称 / 上下文"),
            locale.pick("Cleaned URL", "清洗后外链")
        );
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        for r in &src.description_references {
            let safe_label = r.label.replace('|', "/");
            let _ = writeln!(
                out,
                "| {} | {} | {} |",
                r.kind.label(locale),
                safe_label,
                r.url
            );
        }
    }

    // 3. Official Chapters Outline
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick("Official Chapters Outline", "官方章节骨架")
    );
    if src.chapters.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No official chapter timestamps present in video description.)",
                "（视频简介中未包含官方章节时间戳。）"
            )
        );
    } else {
        for (idx, ch) in src.chapters.iter().enumerate() {
            if let Some(dur) = ch.duration_sec() {
                let _ = writeln!(
                    out,
                    "{}. [{}] {} ({})",
                    idx + 1,
                    ch.timestamp_label(),
                    ch.title,
                    format_duration(dur)
                );
            } else {
                let _ = writeln!(out, "{}. [{}] {}", idx + 1, ch.timestamp_label(), ch.title);
            }
        }
    }

    // 4. Most Replayed Top 3 Retention Peaks
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Most Replayed Retention Peaks (Top 3)",
            "Most Replayed 留存波峰原话 (Top 3)"
        )
    );
    if src.retention_peaks.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No Most Replayed heatmap curve cached or published for this video.)",
                "（该视频暂无已缓存或公开的 Most Replayed 留存曲线。）"
            )
        );
    } else {
        for peak in &src.retention_peaks {
            let ch_part = peak
                .chapter_title
                .as_deref()
                .map_or_else(String::new, |t| format!(" | {t}"));
            let _ = writeln!(
                out,
                "{}. [{}] ({}: {}, {}%){}",
                peak.rank,
                peak.time_range_label,
                locale.pick("Peak", "峰值"),
                peak.peak_timestamp_label,
                peak.intensity_pct,
                ch_part
            );
            if let Some(ref quote) = peak.verbatim_quote {
                let _ = writeln!(
                    out,
                    "   - {}: \"{}\"",
                    locale.pick("Verbatim line", "波峰原话"),
                    quote
                );
            }
            if let Some(anchor_sec) = peak.comment_anchor_sec {
                let _ = writeln!(
                    out,
                    "   - {}: [{}] ({} {}, {} likes)",
                    locale.pick("Corroborating comment timestamp", "评论时间戳印证"),
                    format_duration(anchor_sec),
                    peak.comment_anchor_mentions,
                    locale.pick("mentions", "条提及"),
                    format_compact_views(peak.comment_anchor_likes)
                );
            }
        }
    }

    // 5. Audience Questions & Debate Pain Points
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Audience Questions, Follow-Ups & Debate Points",
            "评论区观众追问与争议痛点"
        )
    );
    if src.audience_questions_and_debates.is_empty() && src.comment_timestamp_hotspots.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No cached comment questions or timestamp anchors available.)",
                "（暂无已缓存的评论区追问或时间戳热点。）"
            )
        );
    } else {
        for sig in &src.audience_questions_and_debates {
            let _ = writeln!(
                out,
                "- [{} | {} likes, {} replies] @{}: {}",
                sig.kind.label(locale),
                format_compact_views(sig.like_count),
                sig.reply_count,
                sig.author,
                sig.excerpt
            );
        }
        if !src.comment_timestamp_hotspots.is_empty() {
            let _ = writeln!(
                out,
                "\n{}# {}",
                heading_prefix,
                locale.pick("Viewer-Cited Timestamp Hotspots", "评论区自发高亮时间戳")
            );
            for anchor in &src.comment_timestamp_hotspots {
                let quote = anchor.sample_quotes.first().map_or_else(String::new, |q| {
                    format!(" @{}: \"{}\"", q.author, q.excerpt)
                });
                let _ = writeln!(
                    out,
                    "- [{}] ({} {}, {} likes){}",
                    anchor.timestamp_label(),
                    anchor.mention_count,
                    locale.pick("mentions", "条提及"),
                    format_compact_views(anchor.total_likes),
                    quote
                );
            }
        }
    }

    // 6. Complete Chapter-Segmented Transcript (Zero Truncation)
    let _ = writeln!(
        out,
        "\n{heading_prefix} {}",
        locale.pick(
            "Complete Chapter-Segmented Transcript",
            "按章分段的完整逐字稿"
        )
    );
    if src.transcript_sections.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            locale.pick(
                "(No timeline transcript cached for this video.)",
                "（该视频暂无已缓存的时间轴逐字稿。）"
            )
        );
    } else {
        for sec in &src.transcript_sections {
            if let Some(ch_no) = sec.chapter_index {
                let _ = writeln!(
                    out,
                    "\n{}# {}. [{}] {}",
                    heading_prefix, ch_no, sec.timestamp_label, sec.chapter_title
                );
            } else {
                let _ = writeln!(
                    out,
                    "\n{}# [{}] {}",
                    heading_prefix, sec.timestamp_label, sec.chapter_title
                );
            }
            for seg in &sec.segments {
                let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text.trim());
            }
        }
    }
}

/// Renders a strictly tool-agnostic [`SourceDossier`] as clean, zero-emoji Markdown.
pub fn render_source_dossier_markdown(dossier: &SourceDossier, locale: Locale) -> String {
    let mut out = String::with_capacity(8_192);

    match dossier.scope {
        DossierScope::Single => {
            if let Some(src) = dossier.sources.first() {
                let _ = writeln!(
                    out,
                    "# {}: {}",
                    locale.pick("Source Dossier", "原始素材档案"),
                    src.title
                );
                let _ = writeln!(
                    out,
                    "\n> {}: `{}` | {}: `{}` | {}: `{}` | {}: {}\n",
                    locale.pick("Schema", "契约版本"),
                    dossier.schema_version,
                    locale.pick("Platform", "平台"),
                    dossier.platform,
                    locale.pick("Video ID", "视频 ID"),
                    src.video_id,
                    locale.pick("URL", "原片链接"),
                    src.url
                );
                render_single_fact_sheet_sections(&mut out, src, "##", locale);
            }
        }
        DossierScope::MultiSource => {
            let _ = writeln!(
                out,
                "# {} ({} {})",
                locale.pick("Cross-Source Dossier", "跨源合并原始素材档案"),
                dossier.video_count,
                locale.pick("Videos", "条来源视频")
            );
            let _ = writeln!(
                out,
                "\n> {}: `{}` | {}: `{}` | {}: {}\n",
                locale.pick("Schema", "契约版本"),
                dossier.schema_version,
                locale.pick("Platform", "平台"),
                dossier.platform,
                locale.pick("Sources", "合并样本数"),
                dossier.video_count
            );

            if let Some(ref syn) = dossier.cross_source_synthesis {
                let sum = &syn.metrics_summary;
                let _ = writeln!(
                    out,
                    "## {}",
                    locale.pick("Comparative Metrics Matrix", "跨源硬指标对比矩阵")
                );
                let _ = writeln!(
                    out,
                    "- {}: {} ({}: {}) | {}: {}/h ({}: {}/h) | {}: {}/d",
                    locale.pick("Median Views", "中位播放"),
                    format_compact_views(sum.median_views),
                    locale.pick("Max", "最高"),
                    format_compact_views(sum.max_views),
                    locale.pick("Median VPH", "中位 VPH"),
                    format_compact_views(sum.median_views_per_hour),
                    locale.pick("Max", "最高"),
                    format_compact_views(sum.max_views_per_hour),
                    locale.pick("Median Daily", "中位日均"),
                    format_compact_views(sum.median_views_per_day)
                );
                let _ = writeln!(
                    out,
                    "- {}: {:.2}x ({}: {:.2}x) | {}: {} | {}: {} -- {} ({}: {})",
                    locale.pick("Median Multiplier", "中位倍数"),
                    sum.median_multiplier,
                    locale.pick("Max", "最高"),
                    sum.max_multiplier,
                    locale.pick("Median Subs", "中位订阅"),
                    format_compact_views(sum.median_subs),
                    locale.pick("Duration Band", "时长区间"),
                    format_duration(sum.min_duration_sec),
                    format_duration(sum.max_duration_sec),
                    locale.pick("Avg", "均值"),
                    format_duration(sum.avg_duration_sec)
                );
                let _ = writeln!(
                    out,
                    "- {}: {}/{} {} | {}/{} {} | {}/{} {}\n",
                    locale.pick("Signal Coverage", "已采集信号覆盖"),
                    sum.sources_with_transcript,
                    dossier.video_count,
                    locale.pick("transcripts", "份逐字稿"),
                    sum.sources_with_comments,
                    dossier.video_count,
                    locale.pick("comment sets", "份评论"),
                    sum.sources_with_retention_peaks,
                    dossier.video_count,
                    locale.pick("Most Replayed curves", "条留存曲线")
                );

                let _ = writeln!(
                    out,
                    "| # | {} | {} | {} | {} | {} | {} | {} | {} |",
                    locale.pick("Title", "标题"),
                    locale.pick("Channel (Subs)", "频道 (订阅)"),
                    locale.pick("Views", "播放"),
                    locale.pick("VPH", "小时流速"),
                    locale.pick("Daily", "日均"),
                    locale.pick("Mult", "倍数"),
                    locale.pick("Len", "时长"),
                    locale.pick("Published", "发布")
                );
                let _ = writeln!(
                    out,
                    "| ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |"
                );
                for src in &dossier.sources {
                    let m = &src.metrics;
                    let _ = writeln!(
                        out,
                        "| {} | [{}]({}) | {} ({}) | {} | {}/h | {}/d | {:.2}x | {} | {} |",
                        src.index,
                        src.title.replace('|', "/"),
                        src.url,
                        src.channel_title.replace('|', "/"),
                        format_compact_views(m.subs),
                        format_compact_views(m.views),
                        format_compact_views(m.views_per_hour),
                        format_compact_views(m.views_per_day),
                        m.outlier_multiplier,
                        m.duration_fmt,
                        m.published_at
                    );
                }

                // Shared & Merged References
                let _ = writeln!(
                    out,
                    "\n## {}",
                    locale.pick(
                        "Merged Products, Tools & Reference Links",
                        "跨源合并产品、工具与参考外链"
                    )
                );
                if syn.all_unique_references.is_empty() {
                    let _ = writeln!(
                        out,
                        "{}",
                        locale.pick(
                            "(No external links extracted from these descriptions.)",
                            "（所选视频简介中未提取到外部链接。）"
                        )
                    );
                } else {
                    if !syn.shared_references.is_empty() {
                        let _ = writeln!(
                            out,
                            "\n### {}",
                            locale.pick(
                                "Links Cited Across Multiple Sources",
                                "多条视频共同提及的外链"
                            )
                        );
                        for r in &syn.shared_references {
                            let _ = writeln!(
                                out,
                                "- [{} | {} {}] **{}** -- {} (`{}`)",
                                r.kind.label(locale),
                                r.source_video_ids.len(),
                                locale.pick("sources", "条视频提及"),
                                r.label,
                                r.url,
                                r.source_video_ids.join(", ")
                            );
                        }
                    }
                    let _ = writeln!(
                        out,
                        "\n### {}",
                        locale.pick("All Deduplicated External References", "全部去重外链清单")
                    );
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} |",
                        locale.pick("Category", "类型"),
                        locale.pick("Label", "名称"),
                        locale.pick("Cleaned URL", "清洗后外链"),
                        locale.pick("Sources", "来源视频")
                    );
                    let _ = writeln!(out, "| :--- | :--- | :--- | :--- |");
                    for r in &syn.all_unique_references {
                        let _ = writeln!(
                            out,
                            "| {} | {} | {} | {} |",
                            r.kind.label(locale),
                            r.label.replace('|', "/"),
                            r.url,
                            r.source_video_ids.join(", ")
                        );
                    }
                }

                // Shared Pain Points & Questions
                let _ = writeln!(
                    out,
                    "\n## {}",
                    locale.pick(
                        "Shared Audience Questions & Debate Pain Points",
                        "跨源观众共同追问与争议痛点"
                    )
                );
                if !syn.shared_pain_point_keywords.is_empty() {
                    let _ = writeln!(
                        out,
                        "- {}: {}\n",
                        locale.pick("Recurring Terms Across Sources", "跨视频高频痛点词"),
                        syn.shared_pain_point_keywords.join(", ")
                    );
                }
                if syn.shared_pain_points.is_empty() {
                    let _ = writeln!(
                        out,
                        "{}",
                        locale.pick(
                            "(No cached audience questions or debate points across these sources.)",
                            "（所选视频暂无已缓存的评论区追问或争议痛点。）"
                        )
                    );
                } else {
                    for p in &syn.shared_pain_points {
                        let _ = writeln!(
                            out,
                            "- [{} | `{}` | {} likes, {} replies] @{}: {}",
                            p.kind.label(locale),
                            p.source_video_id,
                            format_compact_views(p.like_count),
                            p.reply_count,
                            p.author,
                            p.excerpt
                        );
                    }
                }

                if !syn.cross_source_retention_peaks.is_empty() {
                    let _ = writeln!(
                        out,
                        "\n## {}",
                        locale.pick(
                            "Cross-Source Most Replayed Peaks",
                            "跨源 Most Replayed 留存波峰对照"
                        )
                    );
                    for pk in &syn.cross_source_retention_peaks {
                        let ch_part = pk
                            .chapter_title
                            .as_deref()
                            .map_or_else(String::new, |t| format!(" | {t}"));
                        let quote_part = pk
                            .verbatim_quote
                            .as_deref()
                            .map_or_else(String::new, |q| format!(" -- \"{q}\""));
                        let _ = writeln!(
                            out,
                            "- [`{}` #{rank}] [{}] ({}%){}{}",
                            pk.source_video_id,
                            pk.time_range_label,
                            pk.intensity_pct,
                            ch_part,
                            quote_part,
                            rank = pk.rank
                        );
                    }
                }
            }

            // Per-Source Full Fact Sheets
            for src in &dossier.sources {
                let _ = writeln!(
                    out,
                    "\n---\n\n## {} #{}: {} (`{}`)",
                    locale.pick("Source", "来源视频"),
                    src.index,
                    src.title,
                    src.video_id
                );
                let _ = writeln!(out, "- {}: {}\n", locale.pick("URL", "原片链接"), src.url);
                render_single_fact_sheet_sections(&mut out, src, "###", locale);
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::{ContentStyle, SourceMode, StudyWorkflowStatus},
        niche_presets::contains_forbidden_emoji,
        retention::{HeatmapBucket, HeatmapCurve, HeatmapSource, detect_retention_peaks},
    };

    fn sample_video(id: &str, title: &str, desc: &str, views: u64, vph: u64) -> VideoOutlier {
        VideoOutlier {
            video_id: id.to_owned(),
            url: format!("https://www.youtube.com/watch?v={id}"),
            title: title.to_owned(),
            description: desc.to_owned(),
            channel_id: format!("UC_{id}_0000000000000"),
            channel_title: format!("Channel {id}"),
            channel_handle: format!("@ch_{id}"),
            channel_url: format!("https://www.youtube.com/@ch_{id}"),
            published_at: "2026-12-21T10:00:00Z".to_owned(),
            age_days: 1.5,
            age_hours: 36.0,
            duration_sec: 720,
            duration_fmt: "12:00".to_owned(),
            views,
            likes: views / 20,
            comments: 210,
            views_per_day: vph * 24,
            views_per_hour: vph,
            thumbnail_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
            local_thumb_path: None,
            pack_id: "tech_ai".to_owned(),
            lane_label: "Tech & AI".to_owned(),
            matched_query: "ai coding agent".to_owned(),
            source_mode: SourceMode::Search,
            content_style: ContentStyle::Teardown,
            subs: 8_400,
            channel_video_count: 28,
            median_views: 12_000,
            recent_longform_count: 15,
            outlier_multiplier: round2(views as f64 / 12_000.0),
            velocity_multiplier: round2(views as f64 / 12_000.0),
            views_to_subs: round2(views as f64 / 8_400.0),
            is_consistent_winner: false,
            effective_outlier_score: 18.0,
            teardown_priority_score: 21.0,
            recent_uploads: Vec::new(),
            is_bookmarked: false,
        }
    }

    #[test]
    fn extract_description_references_cleans_tracking_dedupes_unwraps_and_categorizes() {
        let desc = "\
00:00 Intro
02:15 Demo

Tools & Repos mentioned:
- Cursor IDE: https://www.cursor.com/?utm_source=youtube&utm_medium=desc&ref=creator123
- Duplicate Cursor: https://cursor.com/
- Open source CLI -> https://github.com/astral-sh/uv?ref=main&utm_campaign=launch
- iOS companion [Focus Timer](https://apps.apple.com/us/app/focus-timer/id123456?pt=99&si=abc).
- Redirected doc: https://www.youtube.com/redirect?event=video_description&q=https%3A%2F%2Fdocs.rs%2Frustls%3Futm_source%3Dyt
- Wiki note: https://en.wikipedia.org/wiki/Rust_(programming_language).
- Follow me on X: https://x.com/builder_dev?s=20
- Self link ignored: https://youtu.be/vidSELF0001
- Short link: www.bit.ly/demo-kit,
";
        let refs = extract_description_references_for_video(desc, Some("vidSELF0001"));

        // Self link excluded, Cursor deduped to 1
        assert!(!refs.iter().any(|r| r.url.contains("vidSELF0001")));
        assert_eq!(refs.iter().filter(|r| r.domain == "cursor.com").count(), 1);

        // CodeRepo keeps `ref=main` on GitHub while stripping utm_*
        let uv = refs
            .iter()
            .find(|r| r.domain == "github.com")
            .unwrap_or_else(|| panic!("expected github repo reference"));
        assert_eq!(uv.kind, ReferenceLinkKind::CodeRepo);
        assert_eq!(uv.url, "https://github.com/astral-sh/uv?ref=main");
        assert_eq!(uv.label, "Open source CLI");

        // AppStore Markdown link extracts exact anchor label and strips `si`
        let app = refs
            .iter()
            .find(|r| r.domain == "apps.apple.com")
            .unwrap_or_else(|| panic!("expected App Store reference"));
        assert_eq!(app.kind, ReferenceLinkKind::AppStore);
        assert_eq!(app.label, "Focus Timer");
        assert!(!app.url.contains("si="));

        // Cursor strips utm_* and non-repo `ref=`
        let cursor = refs
            .iter()
            .find(|r| r.domain == "cursor.com")
            .unwrap_or_else(|| panic!("expected cursor reference"));
        assert_eq!(cursor.kind, ReferenceLinkKind::ProductOrTool);
        assert_eq!(cursor.label, "Cursor IDE");
        assert_eq!(cursor.url, "https://www.cursor.com");

        // YouTube redirect unwrapped and utm stripped
        let docs = refs
            .iter()
            .find(|r| r.domain == "docs.rs")
            .unwrap_or_else(|| panic!("expected unwrapped docs.rs link"));
        assert_eq!(docs.url, "https://docs.rs/rustls");

        // Balanced parentheses preserved while trailing period trimmed
        let wiki = refs
            .iter()
            .find(|r| r.domain == "en.wikipedia.org")
            .unwrap_or_else(|| panic!("expected wikipedia link"));
        assert_eq!(
            wiki.url,
            "https://en.wikipedia.org/wiki/Rust_(programming_language)"
        );

        // Bare www. shortlink normalized to https:// and categorized as ShortLink
        let short = refs
            .iter()
            .find(|r| r.domain == "bit.ly")
            .unwrap_or_else(|| panic!("expected bit.ly link"));
        assert_eq!(short.kind, ReferenceLinkKind::ShortLink);
        assert_eq!(short.url, "https://www.bit.ly/demo-kit");

        // Category ordering: CodeRepo < AppStore < ProductOrTool < ShortLink < VideoOrSocial
        let ranks: Vec<u8> = refs.iter().map(|r| r.kind.sort_rank()).collect();
        let mut sorted_ranks = ranks.clone();
        sorted_ranks.sort_unstable();
        assert_eq!(ranks, sorted_ranks);
    }

    #[test]
    fn single_video_source_dossier_includes_full_chapter_transcript_peaks_links_and_is_tool_agnostic()
     {
        let desc = "\
00:00 Problem Setup
03:00 Architecture Deep Dive
08:00 Cost Breakdown

Repo: https://github.com/outspike/demo-agent
Docs: https://cursor.com/?utm_source=yt
";
        let video = sample_video(
            "vidDOSS0001",
            "Local AI Agent Benchmark",
            desc,
            240_000,
            6_667,
        );

        let transcript = vec![
            TranscriptSegment::new(
                0.0,
                12.0,
                "Here is the exact latency benchmark after 30 days.",
            ),
            TranscriptSegment::new(
                185.0,
                15.0,
                "We replaced the cloud queue with local SQLite WAL.",
            ),
            TranscriptSegment::new(
                490.0,
                14.0,
                "Total monthly server bill dropped from $1,200 to $19.",
            ),
        ];
        let comments = vec![
            HotComment {
                comment_id: "c1".to_owned(),
                author: "dev_lin".to_owned(),
                text: "How do you handle concurrent writes on SQLite at 03:05? Can you make a follow up?".to_owned(),
                like_count: 180,
                reply_count: 9,
                published_at: "2026-12-22".to_owned(),
            },
            HotComment {
                comment_id: "c2".to_owned(),
                author: "ops_ray".to_owned(),
                text: "You forgot to mention backup snapshots and cold start memory overhead.".to_owned(),
                like_count: 95,
                reply_count: 6,
                published_at: "2026-12-22".to_owned(),
            },
        ];

        let buckets: Vec<HeatmapBucket> = (0..12)
            .map(|i| HeatmapBucket {
                start_sec: f64::from(i) * 60.0,
                duration_sec: 60.0,
                intensity: if i == 3 {
                    0.96
                } else if i == 8 {
                    0.82
                } else {
                    0.20
                },
            })
            .collect();
        let heatmap = HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            peak_windows: detect_retention_peaks(&buckets),
            buckets,
        };
        let forensics = VideoForensicsExt {
            video_id: video.video_id.clone(),
            chapters: Vec::new(),
            comment_insights: CommentInsights::default(),
            heatmap: Some(heatmap),
            storyboard: None,
            sponsor_segments: Vec::new(),
            pacing: None,
            production_hints: Vec::new(),
            fetched_at_unix: 1_766_400_000,
        };

        let dossier = build_source_dossier(
            &[SourceDossierInput {
                outlier: video,
                materials: Some(TeardownMaterials {
                    video_id: "vidDOSS0001".to_owned(),
                    comments,
                    transcript,
                    fetched_at_unix: 1_766_400_000,
                }),
                forensics: Some(forensics),
                study_note: Some(VideoStudyNote {
                    video_id: "vidDOSS0001".to_owned(),
                    workflow_status: StudyWorkflowStatus::Adaptable,
                    takeaway_note: "Verify SQLite WAL benchmark claim".to_owned(),
                    tags: vec!["sqlite".to_owned()],
                    updated_at_unix: 1_766_400_100,
                }),
            }],
            1_766_400_200,
        )
        .unwrap_or_else(|e| panic!("single dossier build failed: {e}"));

        assert_eq!(dossier.schema_version, SOURCE_DOSSIER_SCHEMA_VERSION);
        assert_eq!(dossier.scope, DossierScope::Single);
        assert_eq!(dossier.video_count, 1);
        assert!(dossier.cross_source_synthesis.is_none());

        let src = &dossier.sources[0];
        assert_eq!(src.metrics.views_per_hour, 6_667);
        assert_eq!(src.chapters.len(), 3);
        assert_eq!(src.transcript_sections.len(), 3);
        assert_eq!(
            src.transcript_sections[1].chapter_title,
            "Architecture Deep Dive"
        );
        assert_eq!(src.description_references.len(), 2);
        assert_eq!(src.retention_peaks.len(), 2);
        assert!(
            src.retention_peaks[0]
                .verbatim_quote
                .as_deref()
                .is_some_and(|q| q.contains("local SQLite WAL"))
        );
        assert_eq!(src.audience_questions_and_debates.len(), 2);

        let md_en = render_source_dossier_markdown(&dossier, Locale::En);
        let md_zh = render_source_dossier_markdown(&dossier, Locale::ZhCn);
        assert!(md_en.contains("outspike.source_dossier.v1"));
        assert!(md_en.contains("6.7K/h"));
        assert!(md_en.contains("https://github.com/outspike/demo-agent"));
        assert!(md_en.contains("Architecture Deep Dive"));
        assert!(md_en.contains("Total monthly server bill dropped from $1,200 to $19."));
        assert!(md_en.contains("You forgot to mention backup snapshots"));
        assert!(!contains_forbidden_emoji(&md_en));
        assert!(!contains_forbidden_emoji(&md_zh));
        // Tool-agnostic check: zero downstream prompt directives or narrative template lock-in
        assert!(!md_en.contains("Required Deliverables"));
        assert!(!md_en.contains("Act 1"));

        let json_str = serialize_source_dossier_json(&dossier)
            .unwrap_or_else(|e| panic!("dossier json serialize failed: {e}"));
        let roundtrip: SourceDossier = serde_json::from_str(&json_str)
            .unwrap_or_else(|e| panic!("dossier json roundtrip failed: {e}"));
        assert_eq!(roundtrip.video_count, 1);
        assert_eq!(roundtrip.sources[0].metrics.views_per_hour, 6_667);
    }

    #[test]
    fn multi_source_dossier_merges_shared_links_pain_points_and_rejects_out_of_bounds_counts() {
        // 0 videos -> error
        assert!(build_source_dossier(&[], 1_766_400_000).is_err());

        let v1 = sample_video(
            "vidM0000001",
            "Cursor vs Windsurf Speed Test",
            "00:00 Start\n04:00 Test\nTool: https://cursor.com/?utm_source=a\nRepo: https://github.com/org/bench",
            180_000,
            5_000,
        );
        let v2 = sample_video(
            "vidM0000002",
            "Real Cost of Cursor AI Agents",
            "00:00 Hook\n05:00 Pricing\nCursor: https://www.cursor.com/\nBilling: https://stripe.com/pricing",
            360_000,
            10_000,
        );

        let c1 = vec![HotComment {
            comment_id: "mc1".to_owned(),
            author: "user_a".to_owned(),
            text: "What about context pricing and token limits on large monorepos?".to_owned(),
            like_count: 150,
            reply_count: 7,
            published_at: "2026-12-22".to_owned(),
        }];
        let c2 = vec![HotComment {
            comment_id: "mc2".to_owned(),
            author: "user_b".to_owned(),
            text: "You forgot to measure real monthly pricing and token limits for teams."
                .to_owned(),
            like_count: 240,
            reply_count: 12,
            published_at: "2026-12-22".to_owned(),
        }];

        let multi = build_source_dossier(
            &[
                SourceDossierInput {
                    outlier: v1,
                    materials: Some(TeardownMaterials {
                        video_id: "vidM0000001".to_owned(),
                        comments: c1,
                        transcript: vec![TranscriptSegment::new(
                            0.0,
                            10.0,
                            "Source one transcript.",
                        )],
                        fetched_at_unix: 1_766_400_000,
                    }),
                    forensics: None,
                    study_note: None,
                },
                SourceDossierInput {
                    outlier: v2,
                    materials: Some(TeardownMaterials {
                        video_id: "vidM0000002".to_owned(),
                        comments: c2,
                        transcript: vec![TranscriptSegment::new(
                            0.0,
                            10.0,
                            "Source two transcript.",
                        )],
                        fetched_at_unix: 1_766_400_000,
                    }),
                    forensics: None,
                    study_note: None,
                },
            ],
            1_766_400_500,
        )
        .unwrap_or_else(|e| panic!("multi dossier build failed: {e}"));

        assert_eq!(multi.scope, DossierScope::MultiSource);
        assert_eq!(multi.video_count, 2);
        let syn = multi
            .cross_source_synthesis
            .as_ref()
            .unwrap_or_else(|| panic!("expected cross_source_synthesis"));
        assert_eq!(syn.metrics_summary.max_views_per_hour, 10_000);
        assert_eq!(syn.shared_references.len(), 1);
        assert_eq!(syn.shared_references[0].domain, "cursor.com");
        assert_eq!(syn.shared_references[0].source_video_ids.len(), 2);
        assert_eq!(syn.all_unique_references.len(), 3);
        assert_eq!(syn.shared_pain_points.len(), 2);
        assert!(
            syn.shared_pain_point_keywords
                .iter()
                .any(|k| k == "pricing" || k == "token" || k == "limits")
        );

        let md = render_source_dossier_markdown(&multi, Locale::En);
        assert!(md.contains("Cross-Source Dossier (2 Videos)"));
        assert!(md.contains("Links Cited Across Multiple Sources"));
        assert!(md.contains("Source one transcript."));
        assert!(md.contains("Source two transcript."));
        assert!(!contains_forbidden_emoji(&md));

        // 6 distinct videos -> rejected cleanly
        let six: Vec<SourceDossierInput> = (1..=6)
            .map(|i| SourceDossierInput {
                outlier: sample_video(&format!("vidX000000{i}"), "Title", "", 10_000, 500),
                materials: None,
                forensics: None,
                study_note: None,
            })
            .collect();
        assert!(build_source_dossier(&six, 1_766_400_500).is_err());
    }

    #[test]
    fn heading_above_url_unchaptered_transcript_and_discovery_reports_render_zero_emoji() {
        use crate::{
            briefing::{
                ScanDiscoveryReport, WatchlistHotReport, render_scan_discovery_markdown,
                render_watchlist_hot_markdown,
            },
            models::{RadarMode, SortBy, WatchlistDurationMode},
        };

        let desc = "Try Raycast Launcher:\nhttps://raycast.com/?utm_source=yt\n\n";
        let refs = extract_description_references(desc);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].label, "Try Raycast Launcher");
        assert_eq!(refs[0].url, "https://raycast.com");

        // Unchaptered video keeps complete verbatim transcript in a single section without truncation
        let bare = sample_video("vidUNCH0001", "Unchaptered Deep Dive", desc, 90_000, 2_500);
        let segs = vec![
            TranscriptSegment::new(0.0, 10.0, "Line one opening."),
            TranscriptSegment::new(620.0, 12.0, "Line two late ending takeaway."),
        ];
        let dossier = build_source_dossier(
            &[SourceDossierInput {
                outlier: bare.clone(),
                materials: Some(TeardownMaterials {
                    video_id: bare.video_id.clone(),
                    comments: Vec::new(),
                    transcript: segs,
                    fetched_at_unix: 1_766_400_000,
                }),
                forensics: None,
                study_note: None,
            }],
            1_766_400_000,
        )
        .unwrap_or_else(|e| panic!("unchaptered dossier failed: {e}"));
        assert_eq!(dossier.sources[0].transcript_sections.len(), 1);
        assert_eq!(dossier.sources[0].transcript_sections[0].segments.len(), 2);
        let md = render_source_dossier_markdown(&dossier, Locale::En);
        assert!(md.contains("Line two late ending takeaway."));
        assert!(!contains_forbidden_emoji(&md));

        // WatchlistHotReport & ScanDiscoveryReport Markdown rendering in EN & ZH
        let wl_report = WatchlistHotReport {
            platform: PLATFORM_YOUTUBE.to_owned(),
            data_source: "cache_offline".to_owned(),
            days: 5,
            group: Some("AI & Dev".to_owned()),
            duration_mode: WatchlistDurationMode::LongformOnly,
            sort_by: SortBy::ViewsPerHour,
            tracked_channel_count: 3,
            video_count: 1,
            quota_units_spent: 0,
            rss_probed_channels: 0,
            rss_failed_channels: Vec::new(),
            videos: vec![bare.clone()],
            generated_at_unix: 1_766_400_000,
        };
        let scan_report = ScanDiscoveryReport {
            platform: PLATFORM_YOUTUBE.to_owned(),
            target_input: "tech_ai".to_owned(),
            target_kind: "pack".to_owned(),
            pack_id: "tech_ai".to_owned(),
            pack_name: "Tech, AI & Coding".to_owned(),
            mode: RadarMode::FreshBreakout,
            days: 7,
            search_order: crate::models::SearchOrder::ViewCount,
            include_long: false,
            sort_by: SortBy::ViewsPerHour,
            from_cache: true,
            data_source: "cache_offline".to_owned(),
            quota_units_spent: 0,
            video_count: 1,
            videos: vec![bare],
            generated_at_unix: 1_766_400_000,
        };
        for loc in [Locale::En, Locale::ZhCn] {
            let wl_md = render_watchlist_hot_markdown(&wl_report, loc);
            let sc_md = render_scan_discovery_markdown(&scan_report, loc);
            assert!(wl_md.contains("vidUNCH0001"));
            assert!(sc_md.contains("vidUNCH0001"));
            assert!(!contains_forbidden_emoji(&wl_md));
            assert!(!contains_forbidden_emoji(&sc_md));
        }
    }
}
