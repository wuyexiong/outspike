use super::blueprint_panel::youtube_url_at_seconds;
use super::render_shell::{InspectorRenderTheme, InspectorVideoSnapshot};
use super::{InspectorTab, InspectorView};
use crate::dialogs::open_swipe_atom_dialog;
use crate::states::{GlobalStore, TranscriptLoadState};
use crate::theme::{FILTER_CONTROL_HEIGHT, fixed_height_input};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    h_flex,
    input::Input,
    notification::NotificationType,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClipboardItem, Context, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div, px, relative,
};
use outspike_core::{
    forensics::{extract_comment_insights, parse_description_chapters, parse_timestamp_token},
    i18n::tr::inspector,
    models::{HotComment, SwipeAtomKind, TranscriptSegment, VideoOutlier},
};
use std::fmt::Write as _;

/// Formats timeline transcript segments into plain `[MM:SS] line` text for 1-click clipboard export.
pub fn format_raw_transcript(segments: &[TranscriptSegment]) -> String {
    let mut out = String::with_capacity(segments.len() * 64);
    for seg in segments {
        let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text);
    }
    out
}

/// Filters transcript segments by case-insensitive keyword (matching spoken text or `[MM:SS]`),
/// or by a `+-15s` timeline window when the filter parses as a timestamp token (e.g. `02:15`),
/// returning `(golden_hook_0_to_45s, full_timeline_segments)`.
pub fn filter_transcript_segments<'a>(
    segments: &'a [TranscriptSegment],
    keyword: &str,
) -> (Vec<&'a TranscriptSegment>, Vec<&'a TranscriptSegment>) {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        let hook = segments.iter().filter(|s| s.is_golden_hook).collect();
        let full = segments.iter().collect();
        return (hook, full);
    }

    let needle = if trimmed.is_ascii() {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_lowercase()
    };
    let ts_window_target = parse_timestamp_token(needle.trim_matches(['[', ']']));
    let needle_looks_like_ts = needle
        .bytes()
        .any(|b| b.is_ascii_digit() || b == b':' || b == b'[' || b == b']');
    let matches_kw = |seg: &&TranscriptSegment| {
        if let Some(target_sec) = ts_window_target {
            let target = f64::from(target_sec);
            let seg_end = seg.start_sec + seg.duration_sec.max(2.0);
            if seg_end >= (target - 15.0).max(0.0) && seg.start_sec <= target + 15.0 {
                return true;
            }
        }
        outspike_core::scoring::contains_case_insensitive_fast(&seg.text, &needle)
            || (needle_looks_like_ts && seg.timestamp_label().contains(&needle))
    };

    let hook = segments
        .iter()
        .filter(|s| s.is_golden_hook)
        .filter(matches_kw)
        .collect();
    let full = segments.iter().filter(matches_kw).collect();
    (hook, full)
}

impl InspectorView {
    // ── Tab 3 · Retention, StoryBlueprint & Timeline Script (0-Quota) ──

    fn ensure_cached_script_forensics(
        &mut self,
        snap: &InspectorVideoSnapshot<'_>,
    ) -> (
        std::sync::Arc<[outspike_core::forensics::VideoChapter]>,
        std::sync::Arc<outspike_core::forensics::CommentInsights>,
        std::sync::Arc<[super::FilmStudyBin]>,
    ) {
        let video = snap.video;
        let forensics_ts = snap.forensics.map(|f| f.fetched_at_unix);
        let key = (
            video.video_id.clone(),
            snap.materials_revision,
            forensics_ts,
        );
        if let Some(ref cached) = self.cached_script_forensics
            && cached.key == key
        {
            return (
                std::sync::Arc::clone(&cached.chapters),
                std::sync::Arc::clone(&cached.comment_insights),
                std::sync::Arc::clone(&cached.film_strip_bins),
            );
        }

        let chapters_vec = {
            let parsed = parse_description_chapters(&video.description, Some(video.duration_sec));
            if parsed.is_empty() {
                snap.forensics.map_or_else(Vec::new, |f| f.chapters.clone())
            } else {
                parsed
            }
        };
        let comments_slice: &[HotComment] = snap.materials.map_or(&[], |m| m.comments.as_slice());
        let insights = extract_comment_insights(comments_slice, Some(video.duration_sec));
        let heatmap = snap.forensics.and_then(|f| f.heatmap.as_ref());
        let bins = super::build_film_study_strip_bins(
            video.duration_sec,
            heatmap,
            &chapters_vec,
            &insights,
        );

        let chapters: std::sync::Arc<[outspike_core::forensics::VideoChapter]> =
            std::sync::Arc::from(chapters_vec);
        let comment_insights = std::sync::Arc::new(insights);
        let film_strip_bins: std::sync::Arc<[super::FilmStudyBin]> = std::sync::Arc::from(bins);

        self.cached_script_forensics = Some(super::CachedScriptForensics {
            key,
            chapters: std::sync::Arc::clone(&chapters),
            comment_insights: std::sync::Arc::clone(&comment_insights),
            film_strip_bins: std::sync::Arc::clone(&film_strip_bins),
        });
        (chapters, comment_insights, film_strip_bins)
    }

    fn render_transcript_row(
        video_arc: &std::sync::Arc<VideoOutlier>,
        seg: &TranscriptSegment,
        row_id: SharedString,
        rt: &InspectorRenderTheme<'_>,
    ) -> impl IntoElement {
        let video = video_arc.as_ref();
        let locale = rt.locale;
        let pal = rt.pal;
        let ts_label = seg.timestamp_label();
        let sec_u32 = seg.start_sec.max(0.0).floor() as u32;
        let yt_url = youtube_url_at_seconds(&video.video_id, sec_u32);
        let yt_btn_id = SharedString::from(format!("{row_id}-yt"));
        let clip_btn_id = SharedString::from(format!("{row_id}-clip"));
        let line_to_copy = format!("[{ts_label}] {}", seg.text);
        let toast_label = inspector::toast_copied_transcript_line(locale, &ts_label);

        let vid_for_clip = std::sync::Arc::clone(video_arc);
        let clip_kind = if seg.is_golden_hook {
            SwipeAtomKind::Hook
        } else {
            SwipeAtomKind::PeakClip
        };
        let clip_title = inspector::prefill_line_clip_title(locale, &ts_label, &video.title);
        let clip_body = format!("[{ts_label}] {}", seg.text.trim());
        let clip_start = seg.start_sec;
        let clip_end = seg.start_sec + seg.duration_sec.max(3.0);

        h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap_2()
            .py(px(3.5))
            .px(px(6.0))
            .rounded(rt.r_pill(5.0))
            .hover(|el| el.bg(pal.bg_elevated))
            .child(
                h_flex()
                    .id(row_id)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(line_to_copy.clone()));
                        window.push_notification(
                            (NotificationType::Success, toast_label.clone()),
                            cx,
                        );
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(rt.mono_font.clone())
                            .text_size(rt.fs(11.0))
                            .font_semibold()
                            .text_color(pal.cyan)
                            .child(format!("[{ts_label}]")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(rt.fs(12.3))
                            .line_height(relative(1.48))
                            .text_color(pal.text)
                            .child(seg.text.clone()),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        Button::new(yt_btn_id)
                            .ghost()
                            .xsmall()
                            .label(format!("?t={ts_label}"))
                            .tooltip(inspector::tooltip_jump_yt_at(locale, sec_u32))
                            .on_click(move |_, _, cx| {
                                cx.open_url(&yt_url);
                            }),
                    )
                    .child(
                        Button::new(clip_btn_id)
                            .ghost()
                            .xsmall()
                            .icon(IconName::Scissors)
                            .label(inspector::btn_clip_line(locale))
                            .on_click(move |_, window, cx| {
                                if !window.has_active_dialog(cx) {
                                    let existing_note = cx
                                        .global::<GlobalStore>()
                                        .read(cx)
                                        .study_note_for(&vid_for_clip.video_id)
                                        .map_or_default(|n| n.takeaway_note.clone());
                                    let draft = Self::build_swipe_atom_prefill(
                                        &vid_for_clip,
                                        clip_kind,
                                        clip_title.clone(),
                                        clip_body.clone(),
                                        existing_note,
                                        Some(clip_start),
                                        Some(clip_end),
                                    );
                                    let _ = open_swipe_atom_dialog(draft, false, window, cx);
                                }
                            }),
                    ),
            )
    }

    pub(super) fn render_script_tab(
        &mut self,
        snap: &InspectorVideoSnapshot<'_>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = snap.video;
        let video_arc = snap.video_arc;
        let transcript_state = snap.transcript_state;
        let materials = snap.materials;
        let forensics = snap.forensics;
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let (chapters, comment_insights, _) = self.ensure_cached_script_forensics(snap);
        let transcript_slice: &[TranscriptSegment] =
            materials.map_or(&[], |m| m.transcript.as_slice());
        let is_loaded = matches!(transcript_state, TranscriptLoadState::Loaded { .. });
        let filtered_pair = is_loaded.then(|| {
            let filter_kw = self.transcript_filter_input.read(cx).value();
            filter_transcript_segments(transcript_slice, filter_kw.as_ref())
        });
        let filtered_full_count = filtered_pair
            .as_ref()
            .map_or(0, |(_, full_segs)| full_segs.len());

        let right_transcript_column: gpui_kit::AnyElement = match transcript_state {
            TranscriptLoadState::Extracting => h_flex()
                .id("inspector-transcript-extracting-card")
                .test_support()
                .w_full()
                .items_center()
                .gap_2p5()
                .p_4()
                .rounded(rt.r_box(8.0))
                .bg(pal.bg_app)
                .border_1()
                .border_color(pal.border)
                .child(Spinner::new().small())
                .child(
                    div()
                        .flex_1()
                        .text_size(rt.fs(11.8))
                        .text_color(pal.text_sec)
                        .child(inspector::transcript_extracting(locale)),
                )
                .into_any_element(),

            TranscriptLoadState::NotLoaded => v_flex()
                .w_full()
                .gap_2p5()
                .p_4()
                .rounded(rt.r_box(8.0))
                .bg(pal.bg_app)
                .border_1()
                .border_color(pal.border)
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .text_size(rt.fs(12.5))
                        .font_bold()
                        .text_color(pal.text)
                        .child(Icon::new(IconName::FileText).size(px(14.0)))
                        .child(inspector::transcript_card_title(locale)),
                )
                .child(
                    div()
                        .text_size(rt.fs(11.8))
                        .text_color(pal.text_sec)
                        .child(inspector::transcript_card_desc(locale)),
                )
                .child(
                    Button::new("btn-extract-transcript")
                        .primary()
                        .small()
                        .icon(IconName::FileText)
                        .label(inspector::btn_extract_transcript(locale))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.fetch_transcript_for_selected(false, cx);
                            });
                        }),
                )
                .into_any_element(),

            TranscriptLoadState::Unavailable { reason } => v_flex()
                .w_full()
                .gap_2p5()
                .p_4()
                .rounded(rt.r_box(8.0))
                .bg(pal.bg_app)
                .border_1()
                .border_color(pal.border)
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .text_size(rt.fs(12.5))
                        .font_bold()
                        .text_color(pal.text)
                        .child(Icon::new(IconName::Info).size(px(14.0)))
                        .child(inspector::transcript_unavailable_title(locale)),
                )
                .child(
                    div()
                        .text_size(rt.fs(11.8))
                        .line_height(relative(1.45))
                        .text_color(pal.text_sec)
                        .child(inspector::transcript_unavailable_desc(locale)),
                )
                .when(!reason.is_empty(), |el| {
                    el.child(
                        div()
                            .p_2()
                            .rounded(rt.r_pill(5.0))
                            .bg(pal.bg_elevated)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.5))
                            .text_color(pal.text_muted)
                            .child(reason.clone()),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            Button::new("btn-retry-transcript")
                                .outline()
                                .small()
                                .icon(IconName::RefreshCw)
                                .label(inspector::btn_retry_extract(locale))
                                .on_click(|_, _, cx| {
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.fetch_transcript_for_selected(true, cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("btn-fallback-go-prompt")
                                .primary()
                                .small()
                                .icon(IconName::Terminal)
                                .label(inspector::btn_open_prompt_studio(locale))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.switch_tab(InspectorTab::Prompt, window, cx);
                                })),
                        ),
                )
                .into_any_element(),

            TranscriptLoadState::Loaded { .. } => {
                let segments: &[TranscriptSegment] = transcript_slice;
                let (hook_segs, full_segs) = filtered_pair.unwrap_or_default();
                let hook_only_raw: String = segments
                    .iter()
                    .filter(|seg| seg.is_golden_hook)
                    .map(|seg| format!("[{}] {}", seg.timestamp_label(), seg.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                let hook_yt_url = youtube_url_at_seconds(&video.video_id, 0);

                v_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        // Isolated Highlight Box: 00:00 - 00:45 OPENING HOOK ZONE
                        v_flex()
                            .id("golden-hook-zone-box")
                            .test_support()
                            .w_full()
                            .gap_1p5()
                            .p_3()
                            .rounded(rt.r_box(8.0))
                            .bg(pal.accent_soft)
                            .border_1()
                            .border_color(pal.accent)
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
                                                Icon::new(IconName::Zap)
                                                    .size(px(12.5))
                                                    .text_color(pal.hot),
                                            )
                                            .child(inspector::transcript_golden_hook(locale)),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                Button::new("btn-hook-open-yt")
                                                    .outline()
                                                    .xsmall()
                                                    .icon(IconName::ExternalLink)
                                                    .label(inspector::btn_jump_yt_at(
                                                        locale, "00:00",
                                                    ))
                                                    .tooltip(inspector::tooltip_jump_yt_at(
                                                        locale, 0,
                                                    ))
                                                    .on_click(move |_, _, cx| {
                                                        cx.open_url(&hook_yt_url);
                                                    }),
                                            )
                                            .when(!hook_only_raw.is_empty(), |el| {
                                                let vid_for_hook = std::sync::Arc::clone(video_arc);
                                                let hook_body_clip = hook_only_raw.clone();
                                                let hook_title_clip = inspector::prefill_hook_title(
                                                    locale,
                                                    &video.title,
                                                );
                                                el.child(
                                                    Button::new("btn-clip-golden-hook")
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::Scissors)
                                                        .label(inspector::action_clip(locale))
                                                        .on_click(move |_, window, cx| {
                                                            if !window.has_active_dialog(cx) {
                                                                let existing_note = cx
                                                                    .global::<GlobalStore>()
                                                                    .read(cx)
                                                                    .study_note_for(
                                                                        &vid_for_hook.video_id,
                                                                    )
                                                                    .map_or_default(|n| {
                                                                        n.takeaway_note.clone()
                                                                    });
                                                                let draft =
                                                                    Self::build_swipe_atom_prefill(
                                                                        &vid_for_hook,
                                                                        SwipeAtomKind::Hook,
                                                                        hook_title_clip.clone(),
                                                                        hook_body_clip.clone(),
                                                                        existing_note,
                                                                        Some(0.0),
                                                                        Some(45.0),
                                                                    );
                                                                let _ = open_swipe_atom_dialog(
                                                                    draft, false, window, cx,
                                                                );
                                                            }
                                                        }),
                                                )
                                                .child(
                                                    Clipboard::new("copy-golden-hook-zone")
                                                        .value(hook_only_raw)
                                                        .on_copied(move |_, window, cx| {
                                                            window.push_notification(
                                                                (
                                                                    NotificationType::Success,
                                                                    inspector::toast_golden_hook_copied(
                                                                        locale,
                                                                    ),
                                                                ),
                                                                cx,
                                                            );
                                                        }),
                                                )
                                            }),
                                    ),
                            )
                            .when(hook_segs.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(rt.fs(11.5))
                                        .text_color(pal.text_muted)
                                        .child(inspector::golden_hook_no_matches(locale)),
                                )
                            })
                            .children(hook_segs.iter().enumerate().map(|(ix, seg)| {
                                Self::render_transcript_row(
                                    video_arc,
                                    seg,
                                    SharedString::from(format!(
                                        "hook-seg-{}-{ix}",
                                        video.video_id
                                    )),
                                    rt,
                                )
                            })),
                    )
                    .child(
                        // Full [MM:SS] Timeline Transcript Body
                        v_flex()
                            .w_full()
                            .gap_1()
                            .p_3()
                            .rounded(rt.r_box(8.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .px(px(6.0))
                                    .pb_1p5()
                                    .border_b_1()
                                    .border_color(pal.border)
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.5))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(inspector::transcript_full_body(locale)),
                            )
                            .when(full_segs.is_empty(), |el| {
                                el.child(
                                    div()
                                        .p_3()
                                        .text_size(rt.fs(11.8))
                                        .text_color(pal.text_muted)
                                        .text_center()
                                        .child(inspector::transcript_filter_no_matches(locale)),
                                )
                            })
                            .children(
                                full_segs
                                    .iter()
                                    .take(self.transcript_visible_limit)
                                    .enumerate()
                                    .map(|(ix, seg)| {
                                        Self::render_transcript_row(
                                            video_arc,
                                            seg,
                                            SharedString::from(format!(
                                                "full-seg-{}-{ix}",
                                                video.video_id
                                            )),
                                            rt,
                                        )
                                    }),
                            )
                            .when(full_segs.len() > self.transcript_visible_limit, |el| {
                                let remaining =
                                    full_segs.len().saturating_sub(self.transcript_visible_limit);
                                let step_cnt = remaining.min(super::TRANSCRIPT_WINDOW_STEP);
                                el.child(
                                    h_flex()
                                        .w_full()
                                        .pt_2()
                                        .items_center()
                                        .justify_center()
                                        .gap_2()
                                        .child(
                                            Button::new("btn-transcript-show-more")
                                                .outline()
                                                .xsmall()
                                                .label(format!(
                                                    "+{step_cnt} ({}/{})",
                                                    self.transcript_visible_limit,
                                                    full_segs.len()
                                                ))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.transcript_visible_limit = this
                                                        .transcript_visible_limit
                                                        .saturating_add(
                                                            super::TRANSCRIPT_WINDOW_STEP,
                                                        );
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("btn-transcript-show-all")
                                                .ghost()
                                                .xsmall()
                                                .label(format!("{}", full_segs.len()))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.transcript_visible_limit = usize::MAX;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                            }),
                    )
                    .into_any_element()
            }
        };

        v_flex()
            .w_full()
            .gap_3p5()
            .child(self.render_retention_peaks_card(
                snap,
                &chapters,
                &comment_insights,
                is_loaded,
                rt,
                cx,
            ))
            .when_some(
                Self::render_pacing_and_signals_card(
                    video,
                    forensics,
                    transcript_slice,
                    &chapters,
                    rt,
                ),
                gpui_kit::ParentElement::child,
            )
            .child(
                v_flex()
                    .id("inspector-script-section-card")
                    .test_support()
                    .w_full()
                    .gap_3p5()
                    .p(px(18.0))
                    .rounded(rt.r_card)
                    .bg(pal.bg_card)
                    .border_1()
                    .border_color(pal.border)
                    .when_some(
                        match transcript_state {
                            TranscriptLoadState::Loaded { from_cache } => Some(*from_cache),
                            _ => None,
                        },
                        |card, from_cache| {
                            let mats_for_copy = snap.materials_arc.cloned();

                            card.child(
                                v_flex()
                                    .w_full()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .id("inspector-transcript-filter-box")
                                                    .flex_1()
                                                    .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                                    .on_mouse_down_out(cx.listener(
                                                        |this, _, window, cx| {
                                                            if this
                                                                .transcript_filter_input
                                                                .focus_handle(cx)
                                                                .is_focused(window)
                                                            {
                                                                window.blur(cx);
                                                            }
                                                        },
                                                    ))
                                                    .child(fixed_height_input(
                                                        Input::new(&self.transcript_filter_input)
                                                            .id("inspector-transcript-filter")
                                                            .cleanable(true)
                                                            .prefix(
                                                                Icon::new(IconName::Search)
                                                                    .size(px(13.5)),
                                                            ),
                                                        rt.sp(FILTER_CONTROL_HEIGHT),
                                                    )),
                                            )
                                            .child(
                                                Button::new("btn-clear-transcript-filter")
                                                    .outline()
                                                    .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                                    .label(inspector::btn_clear_filter(locale))
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.transcript_filter_input.update(
                                                                cx,
                                                                |s, cx| {
                                                                    s.set_value(
                                                                        SharedString::default(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("btn-copy-raw-transcript")
                                                    .outline()
                                                    .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                                    .icon(IconName::Copy)
                                                    .label(inspector::btn_copy_raw_transcript(
                                                        locale,
                                                    ))
                                                    .on_click(move |_, window, cx| {
                                                        let raw_all = mats_for_copy
                                                            .as_deref()
                                                            .map_or_else(String::new, |m| {
                                                                format_raw_transcript(&m.transcript)
                                                            });
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(raw_all),
                                                        );
                                                        window.push_notification(
                                                            (
                                                                NotificationType::Success,
                                                                inspector::toast_raw_transcript_copied(
                                                                    locale,
                                                                ),
                                                            ),
                                                            cx,
                                                        );
                                                    }),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(10.5))
                                            .text_color(pal.text_muted)
                                            .child(format!(
                                                "{} / {} {} · {}",
                                                filtered_full_count,
                                                transcript_slice.len(),
                                                inspector::transcript_timeline_lines_unit(locale),
                                                inspector::transcript_row_actions_hint(locale),
                                            ))
                                            .child(if from_cache {
                                                inspector::badge_script_cached_zero_quota(locale)
                                            } else {
                                                inspector::badge_script_extracted_zero_quota(locale)
                                            }),
                                    ),
                            )
                        },
                    )
                    .child(
                        h_flex()
                            .id("inspector-script-split")
                            .test_support()
                            .w_full()
                            .items_start()
                            .gap_4()
                            .child(Self::render_story_blueprint_sidebar(
                                snap, is_loaded, rt, cx,
                            ))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(right_transcript_column),
                            ),
                    ),
            )
    }
}
