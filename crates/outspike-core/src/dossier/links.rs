//! Zero-quota YouTube video description URL cleaning, unwrapping, categorization, and deduplication.

use super::{DescriptionReference, ReferenceLinkKind};
use std::collections::HashMap;

const MAX_REFERENCES_PER_VIDEO: usize = 40;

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

fn percent_decode_url_target(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            let byte = (hi << 4) | lo;
            if byte == b' ' {
                out.extend_from_slice(b"%20");
            } else {
                out.push(byte);
            }
            i += 3;
            continue;
        }
        if bytes[i] == b' ' {
            out.extend_from_slice(b"%20");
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

/// UTF-8-safe ASCII prefix check operating strictly on raw bytes so multi-byte characters
/// (`中文`, `日本語`, `한국어`, `•`, `—`, or 4-byte UTF-8) never trigger `&str[..N]` boundary panics.
fn starts_with_ascii_ignore_case(s: &str, ascii_prefix: &[u8]) -> bool {
    s.as_bytes()
        .get(..ascii_prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(ascii_prefix))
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
    let normalized = url.replace("&amp;", "&");
    let lower = normalized.to_ascii_lowercase();
    if !lower.contains("youtube.com/redirect") {
        return None;
    }
    let query_start = normalized.find('?')?;
    let query = &normalized[query_start + 1..];
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("q=") {
            let decoded = percent_decode_url_target(val);
            let trimmed = decoded.trim();
            if starts_with_ascii_ignore_case(trimmed, b"http://")
                || starts_with_ascii_ignore_case(trimmed, b"https://")
            {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

pub(super) struct CleanedUrl {
    clean_url: String,
    pub(super) dedup_key: String,
    domain: String,
    path: String,
}

pub(super) fn clean_and_parse_url(raw_candidate: &str) -> Option<CleanedUrl> {
    let trimmed = trim_trailing_url_punctuation(raw_candidate);
    if trimmed.is_empty() {
        return None;
    }

    let with_scheme = if (trimmed.len() > 7 && starts_with_ascii_ignore_case(trimmed, b"http://"))
        || (trimmed.len() > 8 && starts_with_ascii_ignore_case(trimmed, b"https://"))
    {
        trimmed.to_owned()
    } else if trimmed.len() > 4 && starts_with_ascii_ignore_case(trimmed, b"www.") {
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

fn find_markdown_url_close_paren(slice: &str) -> Option<usize> {
    let mut paren_depth = 0usize;
    for (idx, ch) in slice.char_indices() {
        if ch.is_whitespace() {
            break;
        }
        match ch {
            '(' => paren_depth += 1,
            ')' => {
                if paren_depth == 0 {
                    return Some(idx);
                }
                paren_depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn extract_urls_on_line(line: &str) -> Vec<(Option<String>, String)> {
    let mut found: Vec<(Option<String>, String)> = Vec::new();
    let bytes = line.as_bytes();
    let mut cursor = 0usize;
    let mut label_start = 0usize;

    while cursor < bytes.len() {
        // 1. Markdown link `[label](url)` (require non-nested label so `[02:15] https://a.com ... [Repo](...)` never swallows earlier URLs)
        if bytes[cursor] == b'['
            && let Some(rel_close_bracket) = line[cursor + 1..].find("](")
        {
            let label_slice = &line[cursor + 1..cursor + 1 + rel_close_bracket];
            if !label_slice.contains(['[', ']']) {
                let url_start = cursor + 1 + rel_close_bracket + 2;
                if let Some(rel_close_paren) = find_markdown_url_close_paren(&line[url_start..]) {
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
        }

        // 2. Plain `http://`, `https://`, or `www.` URL token (byte-prefix check avoids mid-codepoint panics)
        let rest = &line[cursor..];
        let is_url_start = (rest.len() > 7 && starts_with_ascii_ignore_case(rest, b"http://"))
            || (rest.len() > 8 && starts_with_ascii_ignore_case(rest, b"https://"))
            || (rest.len() > 4
                && starts_with_ascii_ignore_case(rest, b"www.")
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
