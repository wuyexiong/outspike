//! Transcript chapter partitioning, retention-peak conversion, and multi-source (`2..=5` videos) synthesis.

use super::{
    AggregatedReferenceLink, ChapterTranscriptSection, CrossSourceMetricsSummary,
    CrossSourcePainPoint, CrossSourcePeakFact, CrossSourceSynthesis, RetentionPeakFact,
    VideoSourceFactSheet, links::clean_and_parse_url,
};
use crate::{
    forensics::VideoChapter,
    models::TranscriptSegment,
    retention::RetentionPeakWindow,
    scoring::{compute_median_u64, round2},
};
use std::collections::{HashMap, HashSet};

const MAX_SHARED_PAIN_POINTS: usize = 16;
const MAX_SHARED_PAIN_KEYWORDS: usize = 12;

// ── Transcript Partitioning & Helper Functions ──

pub(super) fn partition_transcript_by_chapters(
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
        let split_ix = chapters.partition_point(|ch| f64::from(ch.start_sec) <= threshold);
        if let Some(ch_idx) = split_ix.checked_sub(1) {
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

pub(super) fn convert_retention_peak(peak: &RetentionPeakWindow) -> RetentionPeakFact {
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

pub(super) fn build_cross_source_synthesis(
    sources: &[VideoSourceFactSheet],
) -> CrossSourceSynthesis {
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
