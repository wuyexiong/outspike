//! `StoryBlueprint` narrative intent derivation and Markdown formatter.

use super::{
    ActIntentKind, BlueprintEvidenceRef, PackagingHypothesis, STORY_BLUEPRINT_SCHEMA_VERSION,
    StoryAct, StoryBlueprint, VideoInspectReport, VisualCarrierKind,
    comparison::{analyze_title_signals, collapse_and_truncate},
};
use crate::{
    forensics::{VideoChapter, find_transcript_excerpt_at},
    i18n::Locale,
    models::PLATFORM_YOUTUBE,
    retention::{ProductionHintKind, RetentionPeakWindow},
    scoring::{format_compact_views, format_duration, round2},
};
use std::fmt::Write as _;

fn infer_act_intent(
    idx: usize,
    total_acts: usize,
    label: &str,
    has_top_peak: bool,
) -> ActIntentKind {
    if idx == 0 {
        return ActIntentKind::ClickConfirmationHook;
    }
    if idx + 1 == total_acts {
        return ActIntentKind::ResolutionAndNextLoop;
    }
    let lower = label.to_ascii_lowercase();
    let is_twist = [
        "mistake", "problem", "catch", "twist", "flaw", "trap", "warning", "fail", "wrong", "but ",
        "误区", "反转", "坑", "问题", "陷阱", "转折", "代价",
    ]
    .iter()
    .any(|kw| lower.contains(kw) || label.contains(kw));
    if is_twist {
        return ActIntentKind::TurningPointOrTwist;
    }
    if has_top_peak {
        return ActIntentKind::PeakPayoff;
    }
    if idx == 1 && total_acts >= 4 {
        return ActIntentKind::SetupAndStakes;
    }
    ActIntentKind::EscalationAndProof
}

fn choose_visual_carriers(
    intent: ActIntentKind,
    hints: &[ProductionHintKind],
) -> Vec<VisualCarrierKind> {
    let has_screen = hints.contains(&ProductionHintKind::ScreenCaptureOrDemo);
    let has_data = hints.contains(&ProductionHintKind::CaseStudyOrDataDeck);
    let has_field = hints.contains(&ProductionHintKind::FieldOrHandsOnTest);

    let mut carriers = match intent {
        ActIntentKind::ClickConfirmationHook => {
            vec![
                VisualCarrierKind::FaceToCameraAnchor,
                VisualCarrierKind::BeforeAfterComparison,
            ]
        }
        ActIntentKind::SetupAndStakes => {
            vec![
                VisualCarrierKind::CaseTimelineOrBroll,
                VisualCarrierKind::DataChartOrProofCard,
            ]
        }
        ActIntentKind::EscalationAndProof => {
            if has_screen {
                vec![
                    VisualCarrierKind::ScreenDemoOrWalkthrough,
                    VisualCarrierKind::DataChartOrProofCard,
                ]
            } else if has_field {
                vec![
                    VisualCarrierKind::BeforeAfterComparison,
                    VisualCarrierKind::CaseTimelineOrBroll,
                ]
            } else {
                vec![
                    VisualCarrierKind::DataChartOrProofCard,
                    VisualCarrierKind::CaseTimelineOrBroll,
                ]
            }
        }
        ActIntentKind::TurningPointOrTwist => {
            vec![
                VisualCarrierKind::BeforeAfterComparison,
                VisualCarrierKind::FaceToCameraAnchor,
            ]
        }
        ActIntentKind::PeakPayoff => {
            if has_data {
                vec![
                    VisualCarrierKind::DataChartOrProofCard,
                    VisualCarrierKind::BeforeAfterComparison,
                ]
            } else if has_screen {
                vec![
                    VisualCarrierKind::ScreenDemoOrWalkthrough,
                    VisualCarrierKind::BeforeAfterComparison,
                ]
            } else {
                vec![
                    VisualCarrierKind::BeforeAfterComparison,
                    VisualCarrierKind::DataChartOrProofCard,
                ]
            }
        }
        ActIntentKind::ResolutionAndNextLoop => {
            vec![
                VisualCarrierKind::SummaryChecklistCard,
                VisualCarrierKind::FaceToCameraAnchor,
            ]
        }
    };

    if has_screen
        && !carriers.contains(&VisualCarrierKind::ScreenDemoOrWalkthrough)
        && carriers.len() < 3
    {
        carriers.push(VisualCarrierKind::ScreenDemoOrWalkthrough);
    }
    carriers
}

fn build_act_tension_focus(
    intent: ActIntentKind,
    label: &str,
    has_peak: bool,
    locale: Locale,
) -> String {
    if has_peak {
        return match locale {
            Locale::En => format!(
                "Verified replay magnet around '{label}': preserve a crisp visual payoff and concrete evidence here."
            ),
            Locale::ZhCn => format!(
                "「{label}」包含已验证的高频回看波峰：务必在此幕配置最清晰的视觉证据或对比结论。"
            ),
        };
    }
    match (intent, locale) {
        (ActIntentKind::ClickConfirmationHook, Locale::En) => {
            "Confirm the viewer clicked the right video in <=15s and frame the central stakes."
                .to_owned()
        }
        (ActIntentKind::ClickConfirmationHook, Locale::ZhCn) => {
            "15 秒内确认观众没有点错片，直给反差结果并立住本片主悬念。".to_owned()
        }
        (ActIntentKind::SetupAndStakes, Locale::En) => {
            format!("Frame why '{label}' matters before walking into solutions.")
        }
        (ActIntentKind::SetupAndStakes, Locale::ZhCn) => {
            format!("在给出解法前，先把「{label}」背后的现实代价和卡点讲透。")
        }
        (ActIntentKind::EscalationAndProof, Locale::En) => {
            format!("Prove '{label}' with tangible artifacts rather than abstract claims.")
        }
        (ActIntentKind::EscalationAndProof, Locale::ZhCn) => {
            format!("围绕「{label}」用实测画面、数字或案例实证推进，避免空泛说教。")
        }
        (ActIntentKind::TurningPointOrTwist, Locale::En) => {
            format!("Re-energize attention at '{label}' by contrasting expectation vs reality.")
        }
        (ActIntentKind::TurningPointOrTwist, Locale::ZhCn) => {
            format!("在「{label}」制造预期与现实的反差转折，重新拉起中段注意力。")
        }
        (ActIntentKind::PeakPayoff, Locale::En) => {
            format!("Close the primary curiosity loop inside '{label}' with unambiguous proof.")
        }
        (ActIntentKind::PeakPayoff, Locale::ZhCn) => {
            format!("在「{label}」集中回收开场主悬念，交付最硬核的结果与方法。")
        }
        (ActIntentKind::ResolutionAndNextLoop, Locale::En) => {
            "End swiftly after delivering the takeaway; point naturally to the next audience question."
                .to_owned()
        }
        (ActIntentKind::ResolutionAndNextLoop, Locale::ZhCn) => {
            "干脆收尾并提炼行动清单，顺势引出观众评论区最关心的下一步话题。".to_owned()
        }
    }
}

/// Condenses an oversized chapter list (> 8 micro-chapters) into <= 8 balanced acts while
/// preserving chronological coverage from `0` to `total_duration_sec`.
fn normalize_chapter_windows(
    chapters: &[VideoChapter],
    total_duration_sec: u32,
) -> Vec<(u32, u32, String)> {
    let raw: Vec<(u32, u32, String)> = chapters
        .iter()
        .enumerate()
        .map(|(idx, ch)| {
            let start = ch.start_sec;
            let end = ch
                .end_sec
                .or_else(|| chapters.get(idx + 1).map(|next| next.start_sec))
                .unwrap_or(total_duration_sec)
                .max(start.saturating_add(1));
            (start, end, ch.title.clone())
        })
        .collect();

    if raw.len() <= 8 {
        return raw;
    }

    // Keep first chapter + last chapter distinct, and merge middle chapters pairwise into 6 buckets.
    let mut merged = Vec::with_capacity(8);
    merged.push(raw[0].clone());
    let middle = &raw[1..raw.len() - 1];
    let group_size = middle.len().div_ceil(6);
    for chunk in middle.chunks(group_size) {
        let start = chunk[0].0;
        let end = chunk[chunk.len() - 1].1;
        let label = if chunk.len() == 1 {
            chunk[0].2.clone()
        } else {
            format!("{} + {}", chunk[0].2, chunk[chunk.len() - 1].2)
        };
        merged.push((start, end, label));
    }
    merged.push(raw[raw.len() - 1].clone());
    merged
}

/// Synthesizes a [`StoryBlueprint`] narrative intent contract from a [`VideoInspectReport`].
/// Always sets `platform = "youtube"` and never locks verbatim sentence templates.
pub fn build_story_blueprint(report: &VideoInspectReport, locale: Locale) -> StoryBlueprint {
    let v = &report.video;
    let total_dur = v.duration_sec.max(60);
    let title_sig = analyze_title_signals(&v.title);

    let opening_15s_present = report
        .pacing
        .as_ref()
        .is_some_and(|p| !p.opening_15s_excerpt.trim().is_empty())
        || !report.golden_hook_transcript.is_empty();

    let click_promise_summary = match locale {
        Locale::En => format!(
            "Title ({} chars) + cover promise a clear payoff on \"{}\" (validated at {:.2}x channel median); confirm this premise inside 00:00--00:15 without preamble.",
            title_sig.char_count, v.title, v.outlier_multiplier
        ),
        Locale::ZhCn => format!(
            "标题（{} 字）与封面共同锚定「{}」的核心回报（已验证跑出频道中位数 {:.2}x）；必须在 00:00--00:15 直接兑现预期、零铺垫切入。",
            title_sig.char_count, v.title, v.outlier_multiplier
        ),
    };

    let packaging_hypothesis = PackagingHypothesis {
        reference_title: v.title.clone(),
        reference_thumbnail_url: v.thumbnail_url.clone(),
        title_char_count: title_sig.char_count,
        has_number_anchor: title_sig.has_number,
        has_question_framing: title_sig.has_question,
        has_warning_contrast: title_sig.has_negative_warning,
        click_promise_summary,
        opening_15s_confirmation_present: opening_15s_present,
    };

    let peaks: &[RetentionPeakWindow] = report
        .heatmap
        .as_ref()
        .map_or(&[], |h| h.peak_windows.as_slice());

    let (act_derivation_mode, raw_windows): (&str, Vec<(u32, u32, String)>) =
        if report.chapters.len() >= 2 {
            (
                "official_chapters",
                normalize_chapter_windows(&report.chapters, total_dur),
            )
        } else if !peaks.is_empty() || !report.transcript.is_empty() {
            let hook_end = 45_u32.min((total_dur / 5).max(15));
            let p2 = ((f64::from(total_dur) * 0.30).round() as u32).max(hook_end + 15);
            let p3 = ((f64::from(total_dur) * 0.65).round() as u32).max(p2 + 15);
            let p4 = ((f64::from(total_dur) * 0.88).round() as u32)
                .max(p3 + 15)
                .min(total_dur.saturating_sub(10).max(p3 + 1));
            (
                "retention_peaks_and_arc",
                vec![
                    (
                        0,
                        hook_end,
                        locale
                            .pick("Opening Hook & Click Payoff", "黄金开场与点击承诺兑现")
                            .to_owned(),
                    ),
                    (
                        hook_end,
                        p2,
                        locale
                            .pick("Context, Baseline & Stakes", "背景基线与痛点铺垫")
                            .to_owned(),
                    ),
                    (
                        p2,
                        p3,
                        locale
                            .pick("Core Proof & Escalation", "核心实证与层层拆解")
                            .to_owned(),
                    ),
                    (
                        p3,
                        p4,
                        locale
                            .pick("Peak Reveal & Turning Point", "关键转折与高光爆发")
                            .to_owned(),
                    ),
                    (
                        p4,
                        total_dur,
                        locale
                            .pick("Synthesis & Next Loop", "结论收束与延展伏笔")
                            .to_owned(),
                    ),
                ],
            )
        } else {
            let hook_end = 45_u32.min((total_dur / 6).max(15));
            let setup_end = ((f64::from(total_dur) * 0.30).round() as u32).max(hook_end + 15);
            let body_end = ((f64::from(total_dur) * 0.84).round() as u32)
                .max(setup_end + 15)
                .min(total_dur.saturating_sub(10).max(setup_end + 1));
            (
                "duration_arc_fallback",
                vec![
                    (
                        0,
                        hook_end,
                        locale
                            .pick("Opening Hook & Click Payoff", "黄金开场与点击承诺兑现")
                            .to_owned(),
                    ),
                    (
                        hook_end,
                        setup_end,
                        locale
                            .pick("Context & Core Stakes", "背景建立与冲突赌注")
                            .to_owned(),
                    ),
                    (
                        setup_end,
                        body_end,
                        locale
                            .pick("Proof Escalation & Core Payoff", "核心拆解、实证与高潮回报")
                            .to_owned(),
                    ),
                    (
                        body_end,
                        total_dur,
                        locale
                            .pick("Resolution & Actionable Takeaway", "收束闭环与行动清单")
                            .to_owned(),
                    ),
                ],
            )
        };

    let top_peak_sec: Option<u32> = peaks.first().map(|p| p.peak_sec.max(0.0).floor() as u32);
    let total_acts = raw_windows.len();
    let mut acts = Vec::with_capacity(total_acts);

    for (idx, (start_sec, end_sec, label)) in raw_windows.into_iter().enumerate() {
        let clamped_end = end_sec.max(start_sec.saturating_add(1)).min(total_dur);
        let dur = clamped_end.saturating_sub(start_sec).max(1);
        let budget_pct = round2((f64::from(dur) / f64::from(total_dur)) * 100.0);

        let mut evidence_refs = Vec::new();
        let mut max_peak_pct: Option<u32> = None;

        if idx == 0
            && let Some(ref p) = report.pacing
            && !p.opening_15s_excerpt.trim().is_empty()
        {
            evidence_refs.push(BlueprintEvidenceRef {
                source: "opening_15s".to_owned(),
                timestamp_sec: 0,
                timestamp_label: "00:00".to_owned(),
                metric_note: format!(
                    "{} {}",
                    p.opening_15s_units,
                    locale.pick("spoken units in first 15s", "前15秒字词")
                ),
                excerpt: Some(collapse_and_truncate(&p.opening_15s_excerpt, 200)),
            });
        }

        for peak in peaks {
            let pk_sec = peak.peak_sec.max(0.0).floor() as u32;
            let in_act = (idx + 1 == total_acts || pk_sec < clamped_end) && pk_sec >= start_sec;
            if in_act {
                let pct = peak.intensity_pct();
                max_peak_pct = Some(max_peak_pct.map_or(pct, |cur| cur.max(pct)));
                evidence_refs.push(BlueprintEvidenceRef {
                    source: "most_replayed_peak".to_owned(),
                    timestamp_sec: pk_sec,
                    timestamp_label: peak.peak_timestamp_label(),
                    metric_note: format!("Peak #{} ({pct}% replay intensity)", peak.rank),
                    excerpt: peak
                        .transcript_excerpt
                        .as_deref()
                        .map(|s| collapse_and_truncate(s, 200)),
                });
            }
        }

        for anchor in &report.comment_insights.timestamp_anchors {
            let in_act = (idx + 1 == total_acts || anchor.anchor_sec < clamped_end)
                && anchor.anchor_sec >= start_sec;
            if in_act {
                let spoken = find_transcript_excerpt_at(&report.transcript, anchor.anchor_sec);
                let quote = anchor
                    .sample_quotes
                    .first()
                    .map(|q| format!("@{}: {}", q.author, q.excerpt));
                evidence_refs.push(BlueprintEvidenceRef {
                    source: "comment_timestamp".to_owned(),
                    timestamp_sec: anchor.anchor_sec,
                    timestamp_label: anchor.timestamp_label(),
                    metric_note: format!(
                        "{} mentions / {} likes",
                        anchor.mention_count,
                        format_compact_views(anchor.total_likes)
                    ),
                    excerpt: spoken.or(quote).map(|s| collapse_and_truncate(&s, 200)),
                });
            }
        }

        let contains_top_peak = top_peak_sec
            .is_some_and(|pk| (idx + 1 == total_acts || pk < clamped_end) && pk >= start_sec);
        let intent_kind = infer_act_intent(idx, total_acts, &label, contains_top_peak);
        let psychological_intent = intent_kind.default_intent_guidance(locale).to_owned();
        let visual_carriers = choose_visual_carriers(intent_kind, &report.production_hints);
        let viewer_tension_focus =
            build_act_tension_focus(intent_kind, &label, max_peak_pct.is_some(), locale);

        acts.push(StoryAct {
            act_index: idx + 1,
            label,
            intent_kind,
            psychological_intent,
            start_sec,
            end_sec: clamped_end,
            duration_budget_pct: budget_pct,
            visual_carriers,
            viewer_tension_focus,
            evidence_refs,
            retention_peak_intensity_pct: max_peak_pct,
        });
    }

    let guardrails = match locale {
        Locale::En => vec![
            "Use each act's psychological intent and proof carrier as structural scaffolding -- write spoken lines in your own natural voice rather than filling stiff sentence templates.".to_owned(),
            "Verify your opening 00:00--00:15 directly confirms the thumbnail and title promise before introducing backstory.".to_owned(),
            "Weave at least 1--2 unmet audience demands from the source comments into your escalation or payoff acts to surpass the reference video.".to_owned(),
        ],
        Locale::ZhCn => vec![
            "本蓝图只锁定分幕心理意图、时长预算与视觉实证载体，绝不锁死逐字台词 -- 请用你自己的自然口语表达，避免套壳翻译腔。".to_owned(),
            "务必核验前 00:00--00:15 口播是否立刻承接封面与标题悬念，不要用冗长自我介绍消耗留存。".to_owned(),
            "至少将评论区 1--2 条观众未满足痛点吸收进中段证据升级或高潮幕，形成对原片的实质超越。".to_owned(),
        ],
    };

    StoryBlueprint {
        schema_version: STORY_BLUEPRINT_SCHEMA_VERSION.to_owned(),
        platform: PLATFORM_YOUTUBE.to_owned(),
        source_video_id: v.video_id.clone(),
        source_url: v.url.clone(),
        source_channel_title: v.channel_title.clone(),
        source_channel_handle: v.channel_handle.clone(),
        outlier_multiplier: round2(v.outlier_multiplier),
        views_to_subs: round2(v.views_to_subs),
        total_duration_sec: total_dur,
        total_duration_fmt: v.duration_fmt.clone(),
        act_derivation_mode: act_derivation_mode.to_owned(),
        packaging_hypothesis,
        production_hints: report.production_hints.clone(),
        pacing_reference: report.pacing.clone(),
        sponsor_summary: report.sponsor_summary.clone(),
        acts,
        audience_unmet_demands: report.comment_insights.demand_signals.clone(),
        creator_study_note: report.study_note.clone(),
        guardrails,
        generated_at_unix: report.generated_at_unix,
    }
}

/// Renders a [`StoryBlueprint`] into clean, creator-friendly Markdown (zero Emoji, zero locked verbatim templates).
pub fn render_story_blueprint_markdown(bp: &StoryBlueprint, locale: Locale) -> String {
    let mut out = String::with_capacity(4_096);

    let _ = writeln!(
        out,
        "# {}: {}",
        locale.pick("StoryBlueprint", "分幕叙事意图蓝图 (StoryBlueprint)"),
        bp.packaging_hypothesis.reference_title
    );
    let _ = writeln!(
        out,
        "\n> `schema`: `{}` | `platform`: `{}` | {}: `{}` | {}: {}x | {}: {} | {}: `{}`\n",
        bp.schema_version,
        bp.platform,
        locale.pick("Source", "参考原片"),
        bp.source_video_id,
        locale.pick("Outlier", "异常倍数"),
        bp.outlier_multiplier,
        locale.pick("Runtime", "总时长"),
        bp.total_duration_fmt,
        locale.pick("Act Mode", "分幕依据"),
        bp.act_derivation_mode
    );

    let _ = writeln!(
        out,
        "## {}",
        locale.pick(
            "1. Packaging Hypothesis & Click Promise",
            "1. 包装假设与点击承诺"
        )
    );
    let _ = writeln!(
        out,
        "- {}: {}",
        locale.pick("Source URL", "原片链接"),
        bp.source_url
    );
    let _ = writeln!(
        out,
        "- {}: {}",
        locale.pick("Reference Thumbnail", "参考封面"),
        bp.packaging_hypothesis.reference_thumbnail_url
    );
    let _ = writeln!(
        out,
        "- {}: {}",
        locale.pick("Click Promise", "点击预期"),
        bp.packaging_hypothesis.click_promise_summary
    );
    if !bp.production_hints.is_empty() {
        let hints: Vec<&str> = bp
            .production_hints
            .iter()
            .map(|h| h.label(locale))
            .collect();
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Production Format Hints", "制作形态参考"),
            hints.join(" | ")
        );
    }

    let _ = writeln!(
        out,
        "\n## {}",
        locale.pick(
            "2. Act-by-Act Psychological Intent & Visual Carriers",
            "2. 分幕心理意图、时长预算与视觉载体"
        )
    );
    for act in &bp.acts {
        let peak_badge = act
            .retention_peak_intensity_pct
            .map_or_else(String::new, |pct| format!(" | Peak {pct}%"));
        let _ = writeln!(
            out,
            "\n### Act {} -- {} ([{} - {}] | {:.1}% | {}{})",
            act.act_index,
            act.label,
            format_duration(act.start_sec),
            format_duration(act.end_sec),
            act.duration_budget_pct,
            act.intent_kind.label(locale),
            peak_badge
        );
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Psychological Intent", "心理意图"),
            act.psychological_intent
        );
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Viewer Tension Focus", "留存抓手"),
            act.viewer_tension_focus
        );
        let carriers: Vec<&str> = act
            .visual_carriers
            .iter()
            .map(|c| c.label(locale))
            .collect();
        let _ = writeln!(
            out,
            "- {}: {}",
            locale.pick("Visual Carriers", "推荐视觉载体"),
            carriers.join(" + ")
        );
        if !act.evidence_refs.is_empty() {
            let _ = writeln!(
                out,
                "- {}:",
                locale.pick("Verified Evidence Anchors", "已验证留存/评论证据")
            );
            for ev in &act.evidence_refs {
                let ex = ev
                    .excerpt
                    .as_deref()
                    .map_or_else(String::new, |s| format!(" -- \"{s}\""));
                let _ = writeln!(
                    out,
                    "  - `[{}]` `{}` ({}){}",
                    ev.timestamp_label, ev.source, ev.metric_note, ex
                );
            }
        }
    }

    if !bp.audience_unmet_demands.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "3. Audience Unmet Demands to Absorb into Your Version",
                "3. 建议吸收进新版视频的观众未满足需求"
            )
        );
        for sig in &bp.audience_unmet_demands {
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
    }

    if !bp.guardrails.is_empty() {
        let _ = writeln!(
            out,
            "\n## {}",
            locale.pick(
                "4. Anti-Template Adaptation Guardrails",
                "4. 改编防套壳护栏"
            )
        );
        for g in &bp.guardrails {
            let _ = writeln!(out, "- {g}");
        }
    }

    out
}
