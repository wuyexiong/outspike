use super::InspectorView;
use super::render_shell::InspectorRenderTheme;
use crate::dialogs::open_settings_dialog;
use crate::states::{CommentsLoadState, GlobalStore};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    h_flex,
    notification::NotificationType,
    spinner::Spinner,
    text::TextView,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px, relative,
};
use outspike_core::{
    forensics::{CommentInsights, DemandSignalKind, extract_comment_insights},
    i18n::{PRIMARY_MOD, tr::inspector},
    models::{HotComment, TeardownMaterials, VideoOutlier},
    scoring::format_compact_views,
};

/// Escapes Markdown control characters so arbitrary YouTube viewer comments render verbatim
/// inside a mouse-selectable `TextView::markdown` without accidental formatting or HTML stripping.
pub(super) fn escape_markdown_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for (line_ix, line) in raw.lines().enumerate() {
        if line_ix > 0 {
            out.push_str("  \n");
        }
        for ch in line.chars() {
            match ch {
                '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '-'
                | '!' | '|' | '~' | '<' | '>' => {
                    out.push('\\');
                    out.push(ch);
                }
                _ => out.push(ch),
            }
        }
    }
    out
}

impl InspectorView {
    // ── Tab 2 · Hot (20) (Audience High-Signal Comments + Dual-Track Signal Mine) ──

    fn render_comment_insights_card(
        video_id: &str,
        insights: &CommentInsights,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        v_flex()
            .id("inspector-comment-insights-card")
            .w_full()
            .gap_3()
            .p(px(18.0))
            .rounded(rt.r_card)
            .bg(pal.bg_card)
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
                                Icon::new(IconName::Sparkles)
                                    .size(px(12.5))
                                    .text_color(pal.cyan),
                            )
                            .child(inspector::comment_signal_mine_title(locale)),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_muted)
                            .child(inspector::zero_extra_quota(locale)),
                    ),
            )
            .when(!insights.timestamp_anchors.is_empty(), |el| {
                el.child(
                    v_flex()
                        .w_full()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .text_size(rt.fs(10.5))
                                .font_semibold()
                                .text_color(pal.text_sec)
                                .child(Icon::new(IconName::Clock).size(px(11.5)))
                                .child(inspector::timestamp_hotspots_hint(locale)),
                        )
                        .child(h_flex().w_full().flex_wrap().gap_1p5().children(
                            insights.timestamp_anchors.iter().take(6).enumerate().map(
                                |(ix, anchor)| {
                                    let ts_label = anchor.timestamp_label();
                                    let jump_ts = ts_label.clone();
                                    let pill_id = SharedString::from(format!(
                                        "comment-anchor-pill-{video_id}-{ix}"
                                    ));
                                    let chip_text = format!(
                                        "[{}] x{} · {}",
                                        ts_label,
                                        anchor.mention_count,
                                        format_compact_views(anchor.total_likes)
                                    );
                                    div()
                                        .id(pill_id)
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(rt.r_pill(5.0))
                                        .bg(pal.bg_app)
                                        .border_1()
                                        .border_color(pal.border)
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(pal.cyan))
                                        .font_family(mono_font.clone())
                                        .text_size(rt.fs(10.5))
                                        .font_semibold()
                                        .text_color(pal.cyan)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.jump_to_script_timestamp(&jump_ts, window, cx);
                                        }))
                                        .child(chip_text)
                                },
                            ),
                        )),
                )
            })
            .when(!insights.demand_signals.is_empty(), |el| {
                let demand_cards: Vec<gpui_kit::AnyElement> = insights
                    .demand_signals
                    .iter()
                    .take(6)
                    .enumerate()
                    .map(|(ix, sig)| {
                        let kind_color = match sig.kind {
                            DemandSignalKind::FollowUpRequest => pal.accent,
                            DemandSignalKind::OmissionOrDebate => pal.hot,
                            DemandSignalKind::UnansweredQuestion => pal.cyan,
                        };
                        let copy_id =
                            SharedString::from(format!("copy-demand-signal-{video_id}-{ix}"));
                        let copy_val = format!(
                            "[{}] @{}: {}",
                            sig.kind.label(locale),
                            sig.author,
                            sig.excerpt
                        );

                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .p_3()
                            .rounded(rt.r_box(8.0))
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
                                            .child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.5))
                                                    .rounded(rt.r_pill(4.0))
                                                    .bg(pal.bg_elevated)
                                                    .border_1()
                                                    .border_color(kind_color)
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(10.0))
                                                    .font_bold()
                                                    .text_color(kind_color)
                                                    .child(sig.kind.label(locale)),
                                            )
                                            .child(
                                                div()
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(10.5))
                                                    .text_color(pal.text_muted)
                                                    .truncate()
                                                    .child(format!(
                                                        "{} {} · {} {}",
                                                        format_compact_views(sig.like_count),
                                                        inspector::unit_likes(locale),
                                                        sig.reply_count,
                                                        inspector::unit_replies(locale)
                                                    )),
                                            ),
                                    )
                                    .child(Clipboard::new(copy_id).value(copy_val)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(rt.fs(12.2))
                                    .line_height(relative(1.42))
                                    .text_color(pal.text)
                                    .child(sig.excerpt.clone()),
                            )
                            .into_any_element()
                    })
                    .collect();

                let mut demand_rows: Vec<gpui_kit::AnyElement> = Vec::with_capacity(3);
                let mut iter = demand_cards.into_iter();
                while let Some(first) = iter.next() {
                    if let Some(second) = iter.next() {
                        demand_rows.push(
                            h_flex()
                                .w_full()
                                .items_stretch()
                                .gap_2p5()
                                .child(first)
                                .child(second)
                                .into_any_element(),
                        );
                    } else {
                        demand_rows.push(h_flex().w_full().child(first).into_any_element());
                    }
                }

                el.child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .text_size(rt.fs(11.4))
                                .font_semibold()
                                .text_color(pal.text_sec)
                                .child(Icon::new(IconName::MessageSquare).size(px(12.0)))
                                .child(inspector::demand_signals_heading(locale)),
                        )
                        .children(demand_rows),
                )
            })
    }

    pub(super) fn render_hot_comments_tab(
        video: &VideoOutlier,
        comments_state: &CommentsLoadState,
        materials: Option<&TeardownMaterials>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_api_key = rt.has_api_key;
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        match comments_state {
            CommentsLoadState::Loading => v_flex()
                .w_full()
                .items_center()
                .justify_center()
                .gap_2p5()
                .p_8()
                .child(Spinner::new())
                .child(
                    div()
                        .text_size(rt.fs(12.2))
                        .text_color(pal.text_sec)
                        .text_center()
                        .child(inspector::comments_loading(locale)),
                )
                .into_any_element(),

            CommentsLoadState::DisabledByCreator => v_flex()
                .w_full()
                .gap_2()
                .p_3p5()
                .child(
                    v_flex()
                        .w_full()
                        .gap_2()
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
                                .child(inspector::comments_disabled_title(locale)),
                        )
                        .child(
                            div()
                                .text_size(rt.fs(11.8))
                                .text_color(pal.text_sec)
                                .child(inspector::comments_disabled_desc(locale)),
                        ),
                )
                .into_any_element(),

            CommentsLoadState::NotLoaded
            | CommentsLoadState::MissingApiKey
            | CommentsLoadState::Failed(_) => {
                let err_detail = match comments_state {
                    CommentsLoadState::Failed(msg) => Some(msg.clone()),
                    _ => None,
                };
                let missing_key =
                    !has_api_key || matches!(comments_state, CommentsLoadState::MissingApiKey);

                v_flex()
                    .w_full()
                    .gap_3()
                    .p_3p5()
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
                                    .child(Icon::new(IconName::MessageSquare).size(px(14.0)))
                                    .child(inspector::comments_card_title(locale)),
                            )
                            .child(div().text_size(rt.fs(11.8)).text_color(pal.text_sec).child(
                                if missing_key {
                                    inspector::comments_missing_key_desc(locale, PRIMARY_MOD)
                                } else {
                                    inspector::comments_ready_to_fetch_desc(locale).to_owned()
                                },
                            ))
                            .when_some(err_detail, |el, msg| {
                                el.child(
                                    div()
                                        .p_2()
                                        .rounded(rt.r_pill(5.0))
                                        .bg(pal.bg_app)
                                        .font_family(mono_font)
                                        .text_size(rt.fs(11.0))
                                        .text_color(pal.hot)
                                        .child(msg),
                                )
                            })
                            .child(if missing_key {
                                Button::new("btn-comments-open-settings")
                                    .primary()
                                    .small()
                                    .icon(IconName::Settings)
                                    .label(format!(
                                        "{} ({PRIMARY_MOD}+,)",
                                        inspector::action_open_settings(locale)
                                    ))
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_settings_dialog(window, cx);
                                        }
                                    })
                            } else {
                                Button::new("btn-fetch-hot-comments")
                                    .primary()
                                    .small()
                                    .icon(IconName::MessageSquare)
                                    .label(inspector::btn_fetch_hot_comments(locale))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.fetch_hot_comments_for_selected(false, cx);
                                        });
                                    })
                            }),
                    )
                    .into_any_element()
            }

            CommentsLoadState::Loaded { from_cache } => {
                let comments: &[HotComment] = materials.map_or(&[], |m| m.comments.as_slice());
                let comment_insights = extract_comment_insights(comments, Some(video.duration_sec));
                let cache_badge = if *from_cache {
                    inspector::badge_sqlite_cached_zero_quota(locale)
                } else {
                    inspector::badge_comments_fetched_one_unit(locale)
                };

                let all_comments_dump: String = comments
                    .iter()
                    .enumerate()
                    .map(|(ix, c)| {
                        format!(
                            "{}. [{} likes] {}: {}",
                            ix + 1,
                            format_compact_views(c.like_count),
                            c.author,
                            c.text
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");

                v_flex()
                    .w_full()
                    .gap_4()
                    .when(!comment_insights.is_empty(), |el| {
                        el.child(Self::render_comment_insights_card(
                            &video.video_id,
                            &comment_insights,
                            rt,
                            cx,
                        ))
                    })
                    .child(
                        v_flex()
                            .w_full()
                            .gap_3()
                            .p(px(18.0))
                            .rounded(rt.r_card)
                            .bg(pal.bg_card)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                // Top summary + Copy All + Refresh bar
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(12.2))
                                                    .font_bold()
                                                    .text_color(pal.text)
                                                    .child(format!(
                                                        "{} ({})",
                                                        inspector::hot_comments_header(locale),
                                                        comments.len()
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .px(px(7.0))
                                                    .py(px(1.5))
                                                    .rounded(rt.r_pill(4.5))
                                                    .bg(pal.bg_elevated)
                                                    .border_1()
                                                    .border_color(pal.border)
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(10.5))
                                                    .text_color(pal.status_ok)
                                                    .truncate()
                                                    .child(cache_badge),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .when(!comments.is_empty(), |el| {
                                                el.child(
                                                    Clipboard::new("copy-all-hot-comments")
                                                        .value(all_comments_dump)
                                                        .on_copied(move |_, window, cx| {
                                                            window.push_notification(
                                                                (
                                                                    NotificationType::Success,
                                                                    inspector::toast_copied_all_comments(
                                                                        locale,
                                                                    ),
                                                                ),
                                                                cx,
                                                            );
                                                        }),
                                                )
                                            })
                                            .child(
                                                Button::new("btn-refresh-hot-comments")
                                                    .outline()
                                                    .xsmall()
                                                    .icon(IconName::RefreshCw)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .fetch_hot_comments_for_selected(
                                                                        true, cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                            ),
                                    ),
                            )
                            .when(comments.is_empty(), |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .p_4()
                                        .rounded(rt.r_box(8.0))
                                        .bg(pal.bg_elevated)
                                        .border_1()
                                        .border_color(pal.border)
                                        .text_size(rt.fs(12.2))
                                        .text_color(pal.text_muted)
                                        .text_center()
                                        .child(inspector::comments_empty(locale)),
                                )
                            })
                            .children(comments.iter().enumerate().map(|(ix, c)| {
                                let author_handle = if c.author.starts_with('@') {
                                    c.author.clone()
                                } else {
                                    format!("@{}", c.author)
                                };
                                let escaped = escape_markdown_literal(&c.text);
                                let tv_id = SharedString::from(format!(
                                    "comment-tv-{}-{ix}",
                                    video.video_id
                                ));
                                let copy_id = SharedString::from(format!(
                                    "copy-comment-{}-{ix}",
                                    video.video_id
                                ));
                                let single_copy_payload = format!("{author_handle}: {}", c.text);

                                v_flex()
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
                                                    .gap_2()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(11.0))
                                                            .text_color(pal.text_muted)
                                                            .child(format!("#{}", ix + 1)),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(rt.fs(12.4))
                                                            .font_bold()
                                                            .text_color(pal.text)
                                                            .truncate()
                                                            .child(author_handle),
                                                    ),
                                            )
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .flex_shrink_0()
                                                    .child(
                                                        h_flex()
                                                            .items_center()
                                                            .gap_1()
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(11.5))
                                                            .font_bold()
                                                            .text_color(pal.cyan)
                                                            .child(
                                                                Icon::new(IconName::ThumbsUp)
                                                                    .size(px(12.0)),
                                                            )
                                                            .child(format_compact_views(
                                                                c.like_count,
                                                            )),
                                                    )
                                                    .child(
                                                        Clipboard::new(copy_id)
                                                            .value(single_copy_payload),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .text_size(rt.fs(12.6))
                                            .text_color(pal.text)
                                            .child(
                                                TextView::markdown(tv_id, escaped).selectable(true),
                                            ),
                                    )
                            })),
                    )
                    .into_any_element()
            }
        }
    }
}
