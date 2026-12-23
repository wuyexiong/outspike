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
    i18n::{Locale, PRIMARY_MOD},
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
                                Icon::new(IconName::Sparkles)
                                    .size(px(12.5))
                                    .text_color(pal.cyan),
                            )
                            .child(locale.pick("COMMENT SIGNAL MINE", "评论区信号矿脉")),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_muted)
                            .child(locale.pick("0 Extra Quota", "0 额外配额")),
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
                                .child(locale.pick(
                                    "Timestamp Hotspots (click to inspect script)",
                                    "时间戳共鸣热点（点击跳转字幕窗口）",
                                )),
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
                                .child(Icon::new(IconName::MessageSquare).size(px(11.5)))
                                .child(locale.pick(
                                    "Audience Questions, Gaps & Follow-Up Ideas",
                                    "观众追问、遗漏争议与下期选题弹药",
                                )),
                        )
                        .children(insights.demand_signals.iter().take(4).enumerate().map(
                            |(ix, sig)| {
                                let kind_color = match sig.kind {
                                    DemandSignalKind::FollowUpRequest => pal.accent,
                                    DemandSignalKind::OmissionOrDebate => pal.hot,
                                    DemandSignalKind::UnansweredQuestion => pal.cyan,
                                };
                                let copy_id = SharedString::from(format!(
                                    "copy-demand-signal-{video_id}-{ix}"
                                ));
                                let copy_val = format!(
                                    "[{}] @{}: {}",
                                    sig.kind.label(locale),
                                    sig.author,
                                    sig.excerpt
                                );

                                v_flex()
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
                                                    .child(
                                                        div()
                                                            .px(px(5.5))
                                                            .py(px(1.0))
                                                            .rounded(rt.r_pill(4.0))
                                                            .bg(pal.bg_elevated)
                                                            .border_1()
                                                            .border_color(kind_color)
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(9.8))
                                                            .font_bold()
                                                            .text_color(kind_color)
                                                            .child(sig.kind.label(locale)),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(10.0))
                                                            .text_color(pal.text_muted)
                                                            .truncate()
                                                            .child(format!(
                                                                "{} {} · {} {}",
                                                                format_compact_views(
                                                                    sig.like_count
                                                                ),
                                                                locale.pick("likes", "赞"),
                                                                sig.reply_count,
                                                                locale.pick("replies", "回复")
                                                            )),
                                                    ),
                                            )
                                            .child(Clipboard::new(copy_id).value(copy_val)),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .text_size(rt.fs(11.4))
                                            .line_height(relative(1.4))
                                            .text_color(pal.text)
                                            .child(sig.excerpt.clone()),
                                    )
                            },
                        )),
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
                        .child(locale.pick(
                            "Fetching Top 20 hot comments via commentThreads.list (1 quota unit)...",
                            "正在通过 commentThreads.list 拉取 Top 20 高赞观众热评（耗 1 点配额）...",
                        )),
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
                                .child(locale.pick(
                                    "Comments Disabled on This Video",
                                    "该视频已被创作者关闭评论区",
                                )),
                        )
                        .child(
                            div()
                                .text_size(rt.fs(11.8))
                                .text_color(pal.text_sec)
                                .child(locale.pick(
                                    "YouTube returned commentsDisabled for this upload. You can still generate full teardown prompts from packaging + 15-upload baseline + transcript.",
                                    "YouTube 接口返回 commentsDisabled。你依然可以基于封面标题、近 15 期异常数据图谱与时间轴字幕生成拆解 Prompt。",
                                )),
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
                                    .child(locale.pick(
                                        "Top 20 High-Signal Viewer Comments",
                                        "按需提取 Top 20 高赞观众热评",
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(rt.fs(11.8))
                                    .text_color(pal.text_sec)
                                    .child(if missing_key {
                                        match locale {
                                            Locale::En => format!(
                                                "Configure your YouTube Data API v3 Key in Settings ({PRIMARY_MOD}+,) to pull Top 20 hot comments (1 quota unit, cached in SQLite)."
                                            ),
                                            Locale::ZhCn => format!(
                                                "请先在系统设置 ({PRIMARY_MOD}+,) 填入 YouTube Data API v3 密钥，即可耗 1 点配额拉取 Top 20 高赞评论并离线缓存至 SQLite。"
                                            ),
                                        }
                                    } else {
                                        locale
                                            .pick(
                                                "Pulls the 20 highest-relevance viewer comments via commentThreads.list (costs 1 quota unit) and caches them permanently in SQLite.",
                                                "调用 commentThreads.list 拉取最受认同的 Top 20 高赞评论（仅耗 1 点配额），写入本地 SQLite 供后续零配额秒读与 AI 情绪透视。",
                                            )
                                            .to_owned()
                                    }),
                            )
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
                                        locale.pick("Open Settings", "打开设置")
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
                                    .label(locale.pick(
                                        "Fetch Top 20 Hot Comments (1 Quota Unit)",
                                        "一键拉取 Top 20 高赞热评 (耗 1 点配额)",
                                    ))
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
                    locale.pick("SQLite Cached · 0 Quota", "SQLite 离线秒读 · 0 配额")
                } else {
                    locale.pick("Fetched · 1 Quota Unit", "已拉取落盘 · 1 点配额")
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
                    .gap_2p5()
                    .p_3p5()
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
                                    .gap_1p5()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.0))
                                            .font_bold()
                                            .text_color(pal.text_sec)
                                            .child(format!(
                                                "{} ({})",
                                                locale.pick("HOT COMMENTS", "高赞热评样本"),
                                                comments.len()
                                            )),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(rt.r_pill(4.0))
                                            .bg(pal.bg_elevated)
                                            .border_1()
                                            .border_color(pal.border)
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(10.0))
                                            .text_color(pal.status_ok)
                                            .truncate()
                                            .child(cache_badge),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .when(!comments.is_empty(), |el| {
                                        el.child(
                                            Clipboard::new("copy-all-hot-comments")
                                                .value(all_comments_dump)
                                                .on_copied(move |_, window, cx| {
                                                    window.push_notification(
                                                        (
                                                            NotificationType::Success,
                                                            locale.pick(
                                                                "Copied all hot comments",
                                                                "已复制全部高赞热评",
                                                            ),
                                                        ),
                                                        cx,
                                                    );
                                                }),
                                        )
                                    })
                                    .child(
                                        Button::new("btn-refresh-hot-comments")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::RefreshCw)
                                            .on_click(|_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.fetch_hot_comments_for_selected(true, cx);
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .when(!comment_insights.is_empty(), |el| {
                        el.child(Self::render_comment_insights_card(
                            &video.video_id,
                            &comment_insights,
                            rt,
                            cx,
                        ))
                    })
                    .when(comments.is_empty(), |el| {
                        el.child(
                            div()
                                .w_full()
                                .p_4()
                                .rounded(rt.r_box(7.0))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .text_size(rt.fs(12.0))
                                .text_color(pal.text_muted)
                                .text_center()
                                .child(locale.pick(
                                    "No public comments found on this video.",
                                    "该视频下暂无公开评论。",
                                )),
                        )
                    })
                    .children(comments.iter().enumerate().map(|(ix, c)| {
                        let author_handle = if c.author.starts_with('@') {
                            c.author.clone()
                        } else {
                            format!("@{}", c.author)
                        };
                        let escaped = escape_markdown_literal(&c.text);
                        let tv_id =
                            SharedString::from(format!("comment-tv-{}-{ix}", video.video_id));
                        let copy_id =
                            SharedString::from(format!("copy-comment-{}-{ix}", video.video_id));
                        let single_copy_payload = format!("{author_handle}: {}", c.text);

                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .p_2p5()
                            .rounded(rt.r_box(7.0))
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
                                            .child(
                                                div()
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(10.5))
                                                    .text_color(pal.text_muted)
                                                    .child(format!("#{}", ix + 1)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(rt.fs(11.5))
                                                    .font_bold()
                                                    .text_color(pal.text)
                                                    .truncate()
                                                    .child(author_handle),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .flex_shrink_0()
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(11.0))
                                                    .font_semibold()
                                                    .text_color(pal.cyan)
                                                    .child(
                                                        Icon::new(IconName::ThumbsUp)
                                                            .size(px(11.5)),
                                                    )
                                                    .child(format_compact_views(c.like_count)),
                                            )
                                            .child(
                                                Clipboard::new(copy_id).value(single_copy_payload),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(rt.fs(12.2))
                                    .text_color(pal.text)
                                    .child(TextView::markdown(tv_id, escaped).selectable(true)),
                            )
                    }))
                    .into_any_element()
            }
        }
    }
}
