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
    forensics::{
        VideoChapter, extract_comment_insights, parse_description_chapters, parse_timestamp_token,
    },
    i18n::tr::inspector,
    models::{HotComment, SwipeAtomKind, TranscriptSegment},
    scoring::format_duration,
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
    let needle = keyword.trim().to_lowercase();
    let ts_window_target = parse_timestamp_token(needle.trim_matches(['[', ']']));
    let matches_kw = |seg: &&TranscriptSegment| {
        if needle.is_empty() {
            return true;
        }
        if let Some(target_sec) = ts_window_target {
            let target = f64::from(target_sec);
            let seg_end = seg.start_sec + seg.duration_sec.max(2.0);
            if seg_end >= (target - 15.0).max(0.0) && seg.start_sec <= target + 15.0 {
                return true;
            }
        }
        seg.text.to_lowercase().contains(&needle) || seg.timestamp_label().contains(&needle)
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
    // ── Tab 3 · Script (0-Quota Timeline Transcript + 00:00 - 00:45 Golden Hook Zone) ──

    fn render_transcript_row(
        seg: &TranscriptSegment,
        row_id: SharedString,
        rt: &InspectorRenderTheme<'_>,
    ) -> impl IntoElement {
        let pal = rt.pal;
        let ts_label = seg.timestamp_label();
        let line_to_copy = format!("[{ts_label}] {}", seg.text);
        let toast_label = inspector::toast_copied_transcript_line(rt.locale, &ts_label);
        h_flex()
            .id(row_id)
            .w_full()
            .items_start()
            .gap_2()
            .py(px(2.5))
            .px(px(4.0))
            .rounded(rt.r_pill(4.0))
            .cursor_pointer()
            .hover(|el| el.bg(pal.bg_elevated))
            .on_click(move |_, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(line_to_copy.clone()));
                window.push_notification((NotificationType::Success, toast_label.clone()), cx);
            })
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(rt.mono_font.clone())
                    .text_size(rt.fs(11.0))
                    .font_semibold()
                    .text_color(pal.cyan)
                    .child(format!("[{}]", seg.timestamp_label())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rt.fs(12.2))
                    .line_height(relative(1.45))
                    .text_color(pal.text)
                    .child(seg.text.clone()),
            )
    }

    fn render_chapters_card(
        video_id: &str,
        chapters: &[VideoChapter],
        transcript_loaded: bool,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let chapters_dump: String = chapters
            .iter()
            .map(|ch| format!("[{}] {}", ch.timestamp_label(), ch.title))
            .collect::<Vec<_>>()
            .join("\n");

        v_flex()
            .id("inspector-chapters-card")
            .w_full()
            .gap_1p5()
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
                                Icon::new(IconName::BookOpen)
                                    .size(px(12.5))
                                    .text_color(pal.cyan),
                            )
                            .child(format!(
                                "{} ({})",
                                inspector::official_chapters_header(locale),
                                chapters.len()
                            )),
                    )
                    .child(
                        Clipboard::new(SharedString::from(format!("copy-chapters-{video_id}")))
                            .value(chapters_dump)
                            .on_copied(move |_, window, cx| {
                                window.push_notification(
                                    (
                                        NotificationType::Success,
                                        inspector::toast_chapters_copied(locale),
                                    ),
                                    cx,
                                );
                            }),
                    ),
            )
            .children(chapters.iter().enumerate().map(|(ix, ch)| {
                let ts_label = ch.timestamp_label();
                let dur_text = ch.duration_sec().map(format_duration);
                let row_id = SharedString::from(format!("chapter-row-{video_id}-{ix}"));
                let click_ts = ts_label.clone();
                let copy_line = format!("[{ts_label}] {}", ch.title);

                h_flex()
                    .id(row_id)
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px(px(5.0))
                    .py(px(2.5))
                    .rounded(rt.r_pill(4.5))
                    .cursor_pointer()
                    .hover(|s| s.bg(pal.bg_app))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if transcript_loaded {
                            this.jump_to_script_timestamp(&click_ts, window, cx);
                        } else {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_line.clone()));
                            window.push_notification(
                                (
                                    NotificationType::Success,
                                    inspector::toast_chapter_ts_copied(locale),
                                ),
                                cx,
                            );
                        }
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.8))
                                    .font_semibold()
                                    .text_color(pal.cyan)
                                    .child(format!("[{ts_label}]")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(rt.fs(11.6))
                                    .text_color(pal.text)
                                    .truncate()
                                    .child(ch.title.clone()),
                            ),
                    )
                    .when_some(dur_text, |el, dur| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_muted)
                                .child(dur),
                        )
                    })
            }))
    }

    pub(super) fn render_script_tab(
        &self,
        snap: &InspectorVideoSnapshot<'_>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = snap.video;
        let transcript_state = snap.transcript_state;
        let materials = snap.materials;
        let forensics = snap.forensics;
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let chapters = {
            let parsed = parse_description_chapters(&video.description, Some(video.duration_sec));
            if parsed.is_empty() {
                forensics.map_or_else(Vec::new, |f| f.chapters.clone())
            } else {
                parsed
            }
        };
        let comments_slice: &[HotComment] = materials.map_or(&[], |m| m.comments.as_slice());
        let comment_insights = extract_comment_insights(comments_slice, Some(video.duration_sec));
        let transcript_slice: &[TranscriptSegment] =
            materials.map_or(&[], |m| m.transcript.as_slice());

        match transcript_state {
            TranscriptLoadState::Extracting => v_flex()
                .w_full()
                .gap_3()
                .p_3p5()
                .child(self.render_retention_peaks_card(
                    snap,
                    &chapters,
                    &comment_insights,
                    false,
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
                .when(!chapters.is_empty(), |el| {
                    el.child(Self::render_chapters_card(
                        &video.video_id,
                        &chapters,
                        false,
                        rt,
                        cx,
                    ))
                })
                .child(
                    h_flex()
                        .id("inspector-transcript-extracting-card")
                        .test_support()
                        .w_full()
                        .items_center()
                        .gap_2p5()
                        .p_3p5()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .child(Spinner::new().small())
                        .child(
                            div()
                                .flex_1()
                                .text_size(rt.fs(11.8))
                                .text_color(pal.text_sec)
                                .child(inspector::transcript_extracting(locale)),
                        ),
                )
                .into_any_element(),

            TranscriptLoadState::NotLoaded => v_flex()
                .w_full()
                .gap_3()
                .p_3p5()
                .child(self.render_retention_peaks_card(
                    snap,
                    &chapters,
                    &comment_insights,
                    false,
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
                .when(!chapters.is_empty(), |el| {
                    el.child(Self::render_chapters_card(
                        &video.video_id,
                        &chapters,
                        false,
                        rt,
                        cx,
                    ))
                })
                .child(
                    v_flex()
                        .w_full()
                        .gap_2p5()
                        .p_4()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_elevated)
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
                        ),
                )
                .into_any_element(),

            TranscriptLoadState::Unavailable { reason } => v_flex()
                .w_full()
                .gap_3()
                .p_3p5()
                .child(self.render_retention_peaks_card(
                    snap,
                    &chapters,
                    &comment_insights,
                    false,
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
                .when(!chapters.is_empty(), |el| {
                    el.child(Self::render_chapters_card(
                        &video.video_id,
                        &chapters,
                        false,
                        rt,
                        cx,
                    ))
                })
                .child(
                    v_flex()
                        .w_full()
                        .gap_2p5()
                        .p_4()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_elevated)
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
                                    .bg(pal.bg_app)
                                    .font_family(mono_font)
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
                        ),
                )
                .into_any_element(),

            TranscriptLoadState::Loaded { from_cache } => {
                let segments: &[TranscriptSegment] = transcript_slice;
                let filter_kw = self.transcript_filter_input.read(cx).value();
                let (hook_segs, full_segs) =
                    filter_transcript_segments(segments, filter_kw.as_ref());
                let raw_all = format_raw_transcript(segments);
                let hook_only_raw: String = segments
                    .iter()
                    .filter(|seg| seg.is_golden_hook)
                    .map(|seg| format!("[{}] {}", seg.timestamp_label(), seg.text))
                    .collect::<Vec<_>>()
                    .join("\n");

                v_flex()
                    .w_full()
                    .gap_3()
                    .p_3p5()
                    .child(
                        // Filter Input + Copy Raw Transcript Button
                        v_flex()
                            .w_full()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_1p5()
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
                                                        Icon::new(IconName::Search).size(px(13.5)),
                                                    ),
                                                rt.sp(FILTER_CONTROL_HEIGHT),
                                            )),
                                    )
                                    .child(
                                        Button::new("btn-copy-raw-transcript")
                                            .outline()
                                            .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                            .icon(IconName::Copy)
                                            .label(inspector::btn_copy_raw_transcript(locale))
                                            .on_click(move |_, window, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    raw_all.clone(),
                                                ));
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
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.5))
                                    .text_color(pal.text_muted)
                                    .child(format!(
                                        "{} / {} {}",
                                        full_segs.len(),
                                        segments.len(),
                                        inspector::transcript_timeline_lines_unit(locale)
                                    ))
                                    .child(if *from_cache {
                                        inspector::badge_script_cached_zero_quota(locale)
                                    } else {
                                        inspector::badge_script_extracted_zero_quota(locale)
                                    }),
                            ),
                    )
                    .child(self.render_retention_peaks_card(
                        snap,
                        &chapters,
                        &comment_insights,
                        true,
                        rt,
                        cx,
                    ))
                    .when_some(
                        Self::render_pacing_and_signals_card(
                            video, forensics, segments, &chapters, rt,
                        ),
                        gpui_kit::ParentElement::child,
                    )
                    .when(!chapters.is_empty(), |el| {
                        el.child(Self::render_chapters_card(
                            &video.video_id,
                            &chapters,
                            true,
                            rt,
                            cx,
                        ))
                    })
                    .child(
                        // Isolated Highlight Box: 00:00 - 00:45 OPENING HOOK ZONE
                        v_flex()
                            .id("golden-hook-zone-box")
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
                                    .when(!hook_only_raw.is_empty(), |el| {
                                        let vid_for_hook = video.clone();
                                        let hook_body_clip = hook_only_raw.clone();
                                        let hook_title_clip =
                                            format!("Opening Hook: {}", video.title);
                                        el.child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    Button::new("btn-clip-golden-hook")
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::Scissors)
                                                        .label(inspector::action_clip(locale))
                                                        .on_click(move |_, window, cx| {
                                                            if !window.has_active_dialog(cx) {
                                                                let draft =
                                                                    Self::build_swipe_atom_prefill(
                                                                        &vid_for_hook,
                                                                        SwipeAtomKind::Hook,
                                                                        hook_title_clip.clone(),
                                                                        hook_body_clip.clone(),
                                                                        String::new(),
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
                                                ),
                                        )
                                    }),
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
                            .p_2p5()
                            .rounded(rt.r_box(8.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .px(px(4.0))
                                    .pb_1()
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
                            .children(full_segs.iter().enumerate().map(|(ix, seg)| {
                                Self::render_transcript_row(
                                    seg,
                                    SharedString::from(format!(
                                        "full-seg-{}-{ix}",
                                        video.video_id
                                    )),
                                    rt,
                                )
                            })),
                    )
                    .into_any_element()
            }
        }
    }
}
