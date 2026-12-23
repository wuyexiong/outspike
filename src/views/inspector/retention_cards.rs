use super::InspectorView;
use super::render_shell::{InspectorRenderTheme, InspectorVideoSnapshot};
use crate::dialogs::open_swipe_atom_dialog;
use crate::states::{ForensicsLoadState, GlobalStore};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    h_flex,
    notification::NotificationType,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClipboardItem, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px, relative,
};
use outspike_core::{
    forensics::{CommentInsights, VideoChapter},
    models::{SwipeAtomKind, TranscriptSegment, VideoOutlier},
    retention::{
        VideoForensicsExt, bind_retention_peaks, compute_pacing_telemetry,
        extract_production_hints, summarize_sponsor_segments,
    },
    scoring::format_compact_views,
};

impl InspectorView {
    pub(super) fn render_retention_peaks_card(
        &self,
        snap: &InspectorVideoSnapshot<'_>,
        chapters: &[VideoChapter],
        comment_insights: &CommentInsights,
        transcript_loaded: bool,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = snap.video;
        let forensics_state = snap.forensics_state;
        let forensics = snap.forensics;
        let transcript: &[TranscriptSegment] =
            snap.materials.map_or(&[], |m| m.transcript.as_slice());
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let badge_label: Option<&'static str> = match forensics_state {
            ForensicsLoadState::Loaded {
                from_cache: true, ..
            } => Some(locale.pick("SQLite Cached · 0 Quota", "SQLite 离线秒读 · 0 配额")),
            ForensicsLoadState::Loaded {
                from_cache: false, ..
            } => Some(locale.pick("Fetched · 0 Quota", "已提取落盘 · 0 配额")),
            ForensicsLoadState::Degraded { .. } => {
                Some(locale.pick("Offline Fallback", "已离线降级"))
            }
            _ => None,
        };
        let show_refresh = matches!(
            forensics_state,
            ForensicsLoadState::Loaded { .. } | ForensicsLoadState::Degraded { .. }
        );

        let body: gpui_kit::AnyElement = match forensics_state {
            ForensicsLoadState::Loading => h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .p_2()
                .rounded(rt.r_box(6.0))
                .bg(pal.bg_app)
                .child(Spinner::new().xsmall())
                .child(
                    div()
                        .text_size(rt.fs(11.4))
                        .text_color(pal.text_sec)
                        .child(locale.pick(
                            "Loading Most Replayed retention peaks & Storyboard metadata (0 quota)...",
                            "正在懒加载 Most Replayed 留存波峰与 Storyboard 规格（0 API 配额）...",
                        )),
                )
                .into_any_element(),

            ForensicsLoadState::NotLoaded => v_flex()
                .w_full()
                .gap_2()
                .p_2p5()
                .rounded(rt.r_box(6.0))
                .bg(pal.bg_app)
                .border_1()
                .border_color(pal.border)
                .child(
                    div()
                        .text_size(rt.fs(11.4))
                        .line_height(relative(1.4))
                        .text_color(pal.text_sec)
                        .child(locale.pick(
                            "On-demand single-video probe for YouTube's Most Replayed heatmap (Top 3 replay peaks bound to script), Storyboard sprite spec, and optional SponsorBlock.",
                            "单视频按需懒加载 YouTube Most Replayed 真实回看热力曲线（自动绑定 Top 3 波峰原话）、Storyboard 预览规格与可选 SponsorBlock 标注（0 API 配额）。",
                        )),
                )
                .child(
                    Button::new("btn-fetch-forensics")
                        .outline()
                        .xsmall()
                        .icon(IconName::Activity)
                        .label(locale.pick(
                            "Fetch Retention Peaks & Signals (0 Quota)",
                            "按需提取真实留存波峰与信号 (0 配额)",
                        ))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.fetch_forensics_for_selected(false, cx);
                            });
                        }),
                )
                .into_any_element(),

            ForensicsLoadState::Loaded {
                has_heatmap: true, ..
            } => {
                if let Some(raw_curve) = forensics.and_then(|f| f.heatmap.as_ref())
                    && !raw_curve.buckets.is_empty()
                {
                    let mut curve = raw_curve.clone();
                    bind_retention_peaks(&mut curve, transcript, chapters, comment_insights);

                    v_flex()
                        .w_full()
                        .gap_2()
                        .when_some(
                            self.render_progressive_film_study_strip(
                                snap,
                                chapters,
                                comment_insights,
                                transcript_loaded,
                                rt,
                                cx,
                            ),
                            gpui_kit::ParentElement::child,
                        )
                        .children(curve.peak_windows.iter().enumerate().map(|(ix, peak)| {
                            let rank_color = match peak.rank {
                                1 => pal.hot,
                                2 => pal.accent,
                                _ => pal.cyan,
                            };
                            let range_lbl = peak.time_range_label();
                            let jump_ts = peak.peak_timestamp_label();
                            let row_id = SharedString::from(format!(
                                "retention-peak-row-{}-{ix}",
                                video.video_id
                            ));
                            let copy_id = SharedString::from(format!(
                                "copy-retention-peak-{}-{ix}",
                                video.video_id
                            ));
                            let copy_val = match peak.transcript_excerpt.as_deref() {
                                Some(q) if !q.trim().is_empty() => format!(
                                    "#{} [{}] ({}%): {}",
                                    peak.rank,
                                    range_lbl,
                                    peak.intensity_pct(),
                                    q.trim()
                                ),
                                _ => format!(
                                    "#{} [{}] ({}%)",
                                    peak.rank,
                                    range_lbl,
                                    peak.intensity_pct()
                                ),
                            };
                            let copy_fallback = copy_val.clone();

                            v_flex()
                                .id(row_id)
                                .test_support()
                                .w_full()
                                .gap_1()
                                .p_2()
                                .rounded(rt.r_box(6.0))
                                .bg(pal.bg_app)
                                .border_1()
                                .border_color(pal.border)
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_1p5()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .min_w_0()
                                                .flex_1()
                                                .flex_wrap()
                                                .child(
                                                    div()
                                                        .px(px(5.0))
                                                        .py(px(1.0))
                                                        .rounded(rt.r_pill(4.0))
                                                        .bg(pal.bg_elevated)
                                                        .border_1()
                                                        .border_color(rank_color)
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(9.8))
                                                        .font_bold()
                                                        .text_color(rank_color)
                                                        .child(format!("#{}", peak.rank)),
                                                )
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "retention-peak-jump-{}-{ix}",
                                                            video.video_id
                                                        )))
                                                        .px(px(5.5))
                                                        .py(px(1.0))
                                                        .rounded(rt.r_pill(4.0))
                                                        .bg(pal.bg_elevated)
                                                        .cursor_pointer()
                                                        .hover(|s| s.text_color(pal.accent))
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(10.2))
                                                        .font_semibold()
                                                        .text_color(pal.cyan)
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                if transcript_loaded {
                                                                    this.jump_to_script_timestamp(
                                                                        &jump_ts, window, cx,
                                                                    );
                                                                } else {
                                                                    cx.write_to_clipboard(
                                                                        ClipboardItem::new_string(
                                                                            copy_fallback.clone(),
                                                                        ),
                                                                    );
                                                                    window.push_notification(
                                                                        (
                                                                            NotificationType::Success,
                                                                            locale.pick(
                                                                                "Retention peak copied",
                                                                                "已复制留存波峰时间窗",
                                                                            ),
                                                                        ),
                                                                        cx,
                                                                    );
                                                                }
                                                            },
                                                        ))
                                                        .child(format!("[{range_lbl}]")),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(10.0))
                                                        .font_bold()
                                                        .text_color(pal.text_sec)
                                                        .child(format!("{}%", peak.intensity_pct())),
                                                )
                                                .when_some(
                                                    peak.comment_anchor_sec,
                                                    |el, _anchor_sec| {
                                                        el.child(
                                                            div()
                                                                .font_family(mono_font.clone())
                                                                .text_size(rt.fs(9.6))
                                                                .text_color(pal.cyan)
                                                                .child(format!(
                                                                    "x{} · {}",
                                                                    peak.comment_anchor_mentions,
                                                                    format_compact_views(
                                                                        peak.comment_anchor_likes
                                                                    )
                                                                )),
                                                        )
                                                    },
                                                )
                                                .when_some(
                                                    peak.chapter_title.clone(),
                                                    |el, ch_title| {
                                                        el.child(
                                                            div()
                                                                .min_w_0()
                                                                .text_size(rt.fs(10.0))
                                                                .text_color(pal.text_muted)
                                                                .truncate()
                                                                .child(ch_title),
                                                        )
                                                    },
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .flex_shrink_0()
                                                .child({
                                                    let vid_for_peak = video.clone();
                                                    let peak_title = format!(
                                                        "Peak #{} [{}]: {}",
                                                        peak.rank,
                                                        range_lbl,
                                                        peak.chapter_title
                                                            .as_deref()
                                                            .unwrap_or(&video.title)
                                                    );
                                                    let peak_body = peak
                                                        .transcript_excerpt
                                                        .clone()
                                                        .unwrap_or_else(|| copy_val.clone());
                                                    let peak_note = format!(
                                                        "Most Replayed {}% intensity",
                                                        peak.intensity_pct()
                                                    );
                                                    let peak_start = peak.start_sec;
                                                    let peak_end = peak.end_sec;
                                                    Button::new(SharedString::from(format!(
                                                        "btn-clip-peak-{ix}"
                                                    )))
                                                    .ghost()
                                                    .xsmall()
                                                    .icon(IconName::Scissors)
                                                    .tooltip(locale.pick(
                                                        "Clip peak to Swipe Library",
                                                        "剪藏此留存波峰到元件库",
                                                    ))
                                                    .on_click(move |_, window, cx| {
                                                        if !window.has_active_dialog(cx) {
                                                            let draft =
                                                                Self::build_swipe_atom_prefill(
                                                                    &vid_for_peak,
                                                                    SwipeAtomKind::PeakClip,
                                                                    peak_title.clone(),
                                                                    peak_body.clone(),
                                                                    peak_note.clone(),
                                                                    Some(peak_start),
                                                                    Some(peak_end),
                                                                );
                                                            let _ = open_swipe_atom_dialog(
                                                                draft, false, window, cx,
                                                            );
                                                        }
                                                    })
                                                })
                                                .child(Clipboard::new(copy_id).value(copy_val)),
                                        ),
                                )
                                .when_some(peak.transcript_excerpt.clone(), |el, quote| {
                                    el.child(
                                        div()
                                            .w_full()
                                            .text_size(rt.fs(11.4))
                                            .line_height(relative(1.4))
                                            .text_color(pal.text)
                                            .child(format!("\"{quote}\"")),
                                    )
                                })
                        }))
                        .into_any_element()
                } else {
                    div().into_any_element()
                }
            }

            ForensicsLoadState::Loaded {
                has_heatmap: false, ..
            }
            | ForensicsLoadState::Degraded { .. } => {
                let degraded_reason = match forensics_state {
                    ForensicsLoadState::Degraded { reason } if !reason.is_empty() => {
                        Some(reason.clone())
                    }
                    _ => None,
                };
                v_flex()
                    .id("inspector-retention-fallback-notice")
                    .test_support()
                    .w_full()
                    .gap_1p5()
                    .p_2p5()
                    .rounded(rt.r_box(6.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(rt.fs(11.4))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::Info).size(px(12.5)))
                            .child(locale.pick(
                                "Official Most Replayed curve unavailable on this video",
                                "该视频暂未生成官方 Most Replayed 热力曲线",
                            )),
                    )
                    .child(
                        div()
                            .text_size(rt.fs(10.8))
                            .line_height(relative(1.4))
                            .text_color(pal.text_muted)
                            .child(locale.pick(
                                "Gracefully falling back to official chapters & comment timestamp hotspots (common on newer or smaller-volume uploads).",
                                "已平滑降级：请参考官方章节与评论区时间戳共鸣热点（新片或播放量较小的视频常见此情况）。",
                            )),
                    )
                    .when_some(degraded_reason, |el, msg| {
                        el.child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_muted)
                                .truncate()
                                .child(msg),
                        )
                    })
                    .when_some(
                        self.render_progressive_film_study_strip(
                            snap,
                            chapters,
                            comment_insights,
                            transcript_loaded,
                            rt,
                            cx,
                        ),
                        gpui_kit::ParentElement::child,
                    )
                    .into_any_element()
            }
        };

        v_flex()
            .id("inspector-retention-peaks-card")
            .test_support()
            .w_full()
            .gap_2()
            .p_3()
            .rounded(rt.r_box(8.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .min_w_0()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.5))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::Flame)
                                    .size(px(12.5))
                                    .text_color(pal.hot),
                            )
                            .child(locale.pick("MOST REPLAYED PEAKS", "真实留存波峰 (TOP 3)")),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .when_some(badge_label, |el, lbl| {
                                el.child(
                                    div()
                                        .font_family(mono_font)
                                        .text_size(rt.fs(9.8))
                                        .text_color(pal.text_muted)
                                        .child(lbl),
                                )
                            })
                            .when(show_refresh, |el| {
                                el.child(
                                    Button::new("btn-refresh-forensics")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::RefreshCw)
                                        .tooltip(locale.pick(
                                            "Refresh Most Replayed & Storyboard (0 Quota)",
                                            "重新拉取留存曲线与预览规格 (0 配额)",
                                        ))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.fetch_forensics_for_selected(true, cx);
                                            });
                                        }),
                                )
                            }),
                    ),
            )
            .child(body)
    }

    pub(super) fn render_pacing_and_signals_card(
        video: &VideoOutlier,
        forensics: Option<&VideoForensicsExt>,
        transcript: &[TranscriptSegment],
        chapters: &[VideoChapter],
        rt: &InspectorRenderTheme<'_>,
    ) -> Option<impl IntoElement> {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let pacing = forensics
            .and_then(|f| f.pacing.clone())
            .or_else(|| compute_pacing_telemetry(transcript));
        let sponsor_summary = forensics
            .and_then(|f| summarize_sponsor_segments(&f.sponsor_segments, video.duration_sec));
        let prod_hints = forensics
            .filter(|f| !f.production_hints.is_empty())
            .map_or_else(
                || extract_production_hints(video, chapters, transcript),
                |f| f.production_hints.clone(),
            );

        if pacing.is_none() && sponsor_summary.is_none() && prod_hints.is_empty() {
            return None;
        }

        Some(
            v_flex()
                .id("inspector-pacing-reference-card")
                .test_support()
                .w_full()
                .gap_2()
                .p_3()
                .rounded(rt.r_box(8.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.5))
                                .font_bold()
                                .text_color(pal.text)
                                .child(
                                    Icon::new(IconName::Activity)
                                        .size(px(12.5))
                                        .text_color(pal.cyan),
                                )
                                .child(
                                    locale.pick("PACING & FORMAT REFERENCE", "节奏与制作形态参考"),
                                ),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(9.6))
                                .text_color(pal.text_muted)
                                .child(locale.pick("Neutral · Not a Score", "客观参考 · 非打分")),
                        ),
                )
                .when_some(pacing, |el, p| {
                    let unit_lbl = p.unit.short_label(locale);
                    el.child(
                        h_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .p_2()
                                    .rounded(rt.r_box(6.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        div()
                                            .text_size(rt.fs(9.8))
                                            .text_color(pal.text_muted)
                                            .child(locale.pick("0-45s Hook", "前45秒语速")),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.6))
                                            .font_bold()
                                            .text_color(pal.cyan)
                                            .truncate()
                                            .child(format!("{} {unit_lbl}", p.hook_pace as u64)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .p_2()
                                    .rounded(rt.r_box(6.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        div()
                                            .text_size(rt.fs(9.8))
                                            .text_color(pal.text_muted)
                                            .child(locale.pick("0:45+ Body", "正片语速")),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.6))
                                            .font_bold()
                                            .text_color(pal.text)
                                            .truncate()
                                            .child(format!("{} {unit_lbl}", p.body_pace as u64)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .p_2()
                                    .rounded(rt.r_box(6.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        div()
                                            .text_size(rt.fs(9.8))
                                            .text_color(pal.text_muted)
                                            .child(locale.pick("Proof / Gap", "实证 / 停顿")),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.2))
                                            .font_bold()
                                            .text_color(pal.text_sec)
                                            .truncate()
                                            .child(format!(
                                                "{:.1}/m · {:.1}s",
                                                p.numeric_density_per_min, p.avg_gap_sec
                                            )),
                                    ),
                            ),
                    )
                    .when(!p.opening_15s_excerpt.trim().is_empty(), |inner| {
                        inner.child(
                            v_flex()
                                .w_full()
                                .gap_0p5()
                                .px_2()
                                .py_1p5()
                                .rounded(rt.r_box(6.0))
                                .bg(pal.bg_app)
                                .border_1()
                                .border_color(pal.border)
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(rt.fs(9.6))
                                        .font_semibold()
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "00:00 - 00:15 CLICK-TO-HOOK CHECK",
                                            "前 15 秒标题承诺兑现速览",
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(rt.fs(11.0))
                                        .line_height(relative(1.38))
                                        .text_color(pal.text_sec)
                                        .child(format!("\"{}\"", p.opening_15s_excerpt.trim())),
                                ),
                        )
                    })
                })
                .when_some(sponsor_summary, |el, sb| {
                    let cut_in = sb
                        .first_sponsor_timestamp_label()
                        .unwrap_or_else(|| "-".to_owned());
                    let ratio_txt = sb
                        .effective_content_ratio_pct
                        .map_or_else(|| "-".to_owned(), |pct| format!("{pct:.1}%"));
                    el.child(
                        h_flex()
                            .id("inspector-sponsorblock-strip")
                            .test_support()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(rt.r_box(6.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.streak_bg)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .min_w_0()
                                    .text_size(rt.fs(10.6))
                                    .font_semibold()
                                    .text_color(pal.text)
                                    .child(
                                        Icon::new(IconName::ShieldCheck)
                                            .size(px(12.0))
                                            .text_color(pal.streak_bg),
                                    )
                                    .child(format!(
                                        "SponsorBlock · {} {cut_in} ({:.0}s)",
                                        locale.pick("cut-in", "首次切入"),
                                        sb.total_skippable_sec
                                    )),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.4))
                                    .font_bold()
                                    .text_color(pal.cyan)
                                    .child(format!(
                                        "{} {ratio_txt}",
                                        locale.pick("Effective", "干货占比")
                                    )),
                            ),
                    )
                })
                .when(!prod_hints.is_empty(), |el| {
                    el.child(
                        h_flex()
                            .id("inspector-production-hints-row")
                            .test_support()
                            .w_full()
                            .flex_wrap()
                            .gap_1()
                            .children(prod_hints.into_iter().map(|hint| {
                                div()
                                    .px(px(6.5))
                                    .py(px(1.5))
                                    .rounded(rt.r_pill(4.5))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_size(rt.fs(10.0))
                                    .text_color(pal.text_sec)
                                    .child(hint.label(locale))
                            })),
                    )
                }),
        )
    }
}
