use super::{SEVERE_DORMANT_THRESHOLD_DAYS, report_dormant_days};
use crate::dialogs::open_watchlist_group_dialog;
use crate::states::GlobalStore;
use crate::theme::{OutspikePalette, control_radius, pill_radius, scaled_f32, scaled_px};
use crate::views::radar_grid::RadarGridView;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, PopupMenuItem},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div, px, rgb,
};
use outspike_core::{
    i18n::{
        Locale,
        tr::{radar, watchlist},
    },
    models::WatchedChannel,
    scoring::format_compact_views,
    watchlist::{ChannelHealthReport, ChannelHealthSignal},
};

#[derive(Clone, Copy)]
pub(super) struct RowVisualState {
    pub row_h: Pixels,
    pub narrow_roster: bool,
    pub is_focused: bool,
    pub prune_mode: bool,
    pub is_marked: bool,
    pub show_group_on_row: bool,
    pub locale: Locale,
}

fn channel_monogram(title: &str) -> String {
    let ascii_words: Vec<&str> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(2)
        .collect();
    if !ascii_words.is_empty() {
        let mut mono = String::with_capacity(2);
        for w in ascii_words {
            if let Some(ch) = w.chars().next() {
                mono.push(ch.to_ascii_uppercase());
            }
        }
        if !mono.is_empty() {
            return mono;
        }
    }
    title
        .trim()
        .chars()
        .next()
        .map_or_else(|| "YT".to_owned(), |c| c.to_string())
}

fn avatar_tint_for_group(group: &str, pal: &OutspikePalette) -> (Hsla, Hsla, Hsla) {
    let g = group.trim();
    if g.eq_ignore_ascii_case("AI & Agents") {
        (pal.accent_soft, pal.accent, pal.accent.opacity(0.38))
    } else if g.eq_ignore_ascii_case("CS & Systems") {
        (pal.cyan.opacity(0.15), pal.cyan, pal.cyan.opacity(0.36))
    } else if g.eq_ignore_ascii_case("Startups & Founders") {
        (
            pal.streak_bg.opacity(0.18),
            pal.text,
            pal.streak_bg.opacity(0.42),
        )
    } else if g.eq_ignore_ascii_case("Business & Tech Forensics") {
        (pal.hot.opacity(0.14), pal.hot, pal.hot.opacity(0.34))
    } else if !g.is_empty() {
        (pal.accent_soft, pal.text, pal.accent.opacity(0.32))
    } else {
        (pal.bg_elevated, pal.text_sec, pal.border)
    }
}

fn channel_youtube_url(ch: &WatchedChannel) -> String {
    if ch.channel_handle.starts_with('@') {
        format!("https://www.youtube.com/{}", ch.channel_handle)
    } else if ch.is_handle_stub() {
        format!("https://www.youtube.com/{}", ch.channel_id)
    } else {
        format!("https://www.youtube.com/channel/{}", ch.channel_id)
    }
}

impl RadarGridView {
    pub(in crate::views::radar_grid) fn render_watchlist_focus_strip(
        focused_channel: &WatchedChannel,
        visible_video_count: usize,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &App,
    ) -> impl IntoElement {
        let cid_lab = focused_channel.channel_id.clone();
        let yt_url = channel_youtube_url(focused_channel);
        let btn_h = scaled_px(px(24.0), cx);
        let r_pill = pill_radius(4.0, cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();

        h_flex()
            .id("watchlist-focus-strip")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .py(px(6.5))
            .bg(pal.accent_soft)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .min_w_0()
                    .flex_1()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .px(px(6.5))
                            .py(px(1.5))
                            .rounded(r_pill)
                            .bg(pal.accent)
                            .text_size(scaled_f32(11.0, cx))
                            .font_bold()
                            .text_color(pal.accent_fg)
                            .child(watchlist::focus_strip_author(
                                locale,
                                &focused_channel.channel_title,
                            )),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono_font)
                            .text_size(scaled_f32(11.0, cx))
                            .text_color(pal.text_sec)
                            .child(format!(
                                "{} {} · {} {} · {}",
                                format_compact_views(focused_channel.subs),
                                radar::metric_subs(locale),
                                radar::metric_channel_median(locale),
                                format_compact_views(focused_channel.median_views),
                                watchlist::focus_strip_videos_count(locale, visible_video_count)
                            )),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
                    .child(
                        Button::new("btn-wl-focus-lab")
                            .primary()
                            .h(btn_h)
                            .px(px(8.5))
                            .icon(IconName::ChartColumn)
                            .label(watchlist::btn_focus_open_lab(locale))
                            .on_click(move |_, _, cx| {
                                let target = cid_lab.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.open_creator_lab_for_channel_id(&target, false, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("btn-wl-focus-open-yt")
                            .ghost()
                            .h(btn_h)
                            .icon(IconName::ExternalLink)
                            .on_click(move |_, _, cx| {
                                cx.open_url(&yt_url);
                            }),
                    )
                    .child(
                        Button::new("btn-wl-focus-clear")
                            .outline()
                            .h(btn_h)
                            .px(px(8.5))
                            .icon(IconName::X)
                            .label(watchlist::btn_focus_show_all(locale))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_watchlist_focused_channel(None, cx);
                                });
                            }),
                    ),
            )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Single 56px virtualized roster row encapsulates prune checkbox, monogram avatar, warning/recency pills, Lab/Group/Remove buttons, and context menu cleanly."
    )]
    pub(super) fn render_watchlist_roster_row(
        view_entity: &Entity<Self>,
        ch: &WatchedChannel,
        rep: Option<&ChannelHealthReport>,
        st: RowVisualState,
        mono_font: SharedString,
        pal: &OutspikePalette,
        cx: &App,
    ) -> AnyElement {
        let locale = st.locale;
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let dormant_days = report_dormant_days(rep);
        let has_warnings = rep.is_some_and(ChannelHealthReport::has_warnings);

        let (row_bg, row_border) = if st.prune_mode && st.is_marked {
            (pal.hot.opacity(0.15), pal.hot.opacity(0.45))
        } else if st.is_focused {
            (pal.accent_soft, pal.accent)
        } else if dormant_days.is_some() {
            (pal.streak_bg.opacity(0.06), pal.streak_bg.opacity(0.20))
        } else {
            (gpui_kit::transparent_black(), gpui_kit::transparent_black())
        };

        let (avatar_fill, avatar_ink, avatar_border) = avatar_tint_for_group(&ch.group_name, pal);
        let av_sz = scaled_px(if st.narrow_roster { px(26.0) } else { px(30.0) }, cx);
        let monogram = channel_monogram(&ch.channel_title);

        let cid_click = ch.channel_id.clone();
        let cid_lab = ch.channel_id.clone();
        let cid_grp = ch.channel_id.clone();
        let cid_rm = ch.channel_id.clone();
        let cid_ctx_lab = ch.channel_id.clone();
        let cid_ctx_grp = ch.channel_id.clone();
        let cid_ctx_rm = ch.channel_id.clone();
        let yt_url = channel_youtube_url(ch);
        let entity_for_click = view_entity.clone();

        let meta_text =
            if st.show_group_on_row && !ch.normalized_group().is_empty() && !st.narrow_roster {
                format!(
                    "{} · {} {} · {}",
                    format_compact_views(ch.subs),
                    radar::metric_channel_median(locale),
                    format_compact_views(ch.median_views),
                    ch.normalized_group()
                )
            } else {
                format!(
                    "{} {} · {} {}",
                    format_compact_views(ch.subs),
                    radar::metric_subs(locale),
                    radar::metric_channel_median(locale),
                    format_compact_views(ch.median_views)
                )
            };

        let hot_col = pal.hot;
        let accent_col = pal.accent;
        let elevated_col = pal.bg_elevated;
        let border_col = pal.border;

        h_flex()
            .id(ElementId::Name(
                format!("watch-card-{}", ch.channel_id).into(),
            ))
            .test_support()
            .w_full()
            .h(st.row_h)
            .px(px(8.0))
            .items_center()
            .gap(px(7.5))
            .rounded(r_ctrl)
            .bg(row_bg)
            .border_1()
            .border_color(row_border)
            .cursor_pointer()
            .hover(move |s| {
                if st.prune_mode && st.is_marked {
                    s.border_color(hot_col)
                } else if st.is_focused {
                    s.border_color(accent_col)
                } else {
                    s.bg(elevated_col).border_color(border_col)
                }
            })
            .on_click(move |_, _, cx| {
                let target = cid_click.clone();
                if st.prune_mode {
                    entity_for_click.update(cx, |this, cx| {
                        if !this.wl_roster.prune_selected_ids.remove(&target) {
                            this.wl_roster.prune_selected_ids.insert(target);
                        }
                        cx.notify();
                    });
                } else {
                    GlobalStore::get(cx).update(cx, |store, cx| {
                        store.toggle_watchlist_focused_channel(&target, cx);
                    });
                }
            })
            .context_menu(move |menu, _window, _cx| {
                let lab_id = cid_ctx_lab.clone();
                let grp_id = cid_ctx_grp.clone();
                let rm_id = cid_ctx_rm.clone();
                let open_yt = yt_url.clone();
                menu.item(
                    PopupMenuItem::new(watchlist::tooltip_open_creator_lab(locale))
                        .icon(IconName::ChartColumn)
                        .on_click(move |_, _, cx| {
                            let id = lab_id.clone();
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.open_creator_lab_for_channel_id(&id, false, cx);
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new(watchlist::tooltip_edit_channel_group(locale))
                        .icon(IconName::Tag)
                        .on_click(move |_, window, cx| {
                            if !window.has_active_dialog(cx) {
                                open_watchlist_group_dialog(Some(grp_id.as_str()), window, cx);
                            }
                        }),
                )
                .item(
                    PopupMenuItem::new("YouTube")
                        .icon(IconName::ExternalLink)
                        .on_click(move |_, _, cx| {
                            cx.open_url(&open_yt);
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new(watchlist::tooltip_remove_channel(locale))
                        .icon(IconName::Trash)
                        .on_click(move |_, _, cx| {
                            let id = rm_id.clone();
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.remove_watched_channel_by_id(&id, cx);
                            });
                        }),
                )
            })
            .when(st.prune_mode, |el| {
                let white_fg: Hsla = rgb(0x00ff_ffff).into();
                el.child(
                    h_flex()
                        .id(ElementId::Name(
                            format!("wl-prune-chk-{}", ch.channel_id).into(),
                        ))
                        .test_support()
                        .size(px(16.0))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(pill_radius(4.0, cx))
                        .bg(if st.is_marked {
                            pal.mega_bg
                        } else {
                            pal.bg_app
                        })
                        .border_1()
                        .border_color(if st.is_marked {
                            pal.mega_bg
                        } else {
                            pal.text_muted
                        })
                        .when(st.is_marked, |chk| {
                            chk.child(
                                Icon::new(IconName::Check)
                                    .size(px(10.5))
                                    .text_color(white_fg),
                            )
                        }),
                )
            })
            .when(!(st.prune_mode && st.narrow_roster), |el| {
                el.child(
                    h_flex()
                        .size(av_sz)
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(pill_radius(7.0, cx))
                        .bg(avatar_fill)
                        .border_1()
                        .border_color(avatar_border)
                        .text_size(scaled_f32(11.0, cx))
                        .font_bold()
                        .text_color(avatar_ink)
                        .child(monogram),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.0))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(scaled_f32(12.2, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(ch.channel_title.clone()),
                            )
                            .child(if has_warnings && let Some(report) = rep {
                                let cid_key = ch.channel_id.clone();
                                h_flex()
                                    .id(ElementId::Name(format!("watch-health-{cid_key}").into()))
                                    .test_support()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap(px(3.0))
                                    .children(report.signals.iter().map(|sig| {
                                        let (bg_col, fg_col, icon_name) = match sig {
                                            ChannelHealthSignal::Dormant {
                                                days_since_last_upload,
                                            } if *days_since_last_upload
                                                > SEVERE_DORMANT_THRESHOLD_DAYS =>
                                            {
                                                (pal.hot.opacity(0.16), pal.hot, IconName::Clock)
                                            }
                                            ChannelHealthSignal::Dormant { .. } => {
                                                (pal.streak_bg, pal.streak_fg, IconName::Clock)
                                            }
                                            ChannelHealthSignal::ShortsHeavy { .. } => {
                                                (pal.accent_soft, pal.cyan, IconName::Smartphone)
                                            }
                                            ChannelHealthSignal::LowOrganicEngagement {
                                                ..
                                            } => (
                                                pal.hot.opacity(0.15),
                                                pal.hot,
                                                IconName::TriangleAlert,
                                            ),
                                        };
                                        let tip_text: SharedString =
                                            sig.tooltip_detail(locale).into();
                                        let pill_id = ElementId::Name(
                                            format!("watch-health-{cid_key}-{}", sig.code()).into(),
                                        );
                                        h_flex()
                                            .id(pill_id)
                                            .test_support()
                                            .items_center()
                                            .gap(px(2.5))
                                            .px(px(4.5))
                                            .py(px(1.0))
                                            .rounded(r_pill)
                                            .bg(bg_col)
                                            .text_size(scaled_f32(9.4, cx))
                                            .font_bold()
                                            .text_color(fg_col)
                                            .tooltip(move |window, cx| {
                                                Tooltip::new(tip_text.clone()).build(window, cx)
                                            })
                                            .child(
                                                Icon::new(icon_name)
                                                    .size(px(9.5))
                                                    .text_color(fg_col),
                                            )
                                            .child(sig.badge_label(locale))
                                    }))
                                    .into_any_element()
                            } else if let Some(days) = rep
                                .filter(|r| r.sampled_upload_count > 0)
                                .and_then(|r| r.days_since_last_upload)
                            {
                                let recency_label: SharedString = match days {
                                    0 => SharedString::new_static(watchlist::recency_today(locale)),
                                    1 => SharedString::new_static(watchlist::recency_yesterday(
                                        locale,
                                    )),
                                    d => watchlist::recency_days_ago(locale, d).into(),
                                };
                                div()
                                    .flex_shrink_0()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(r_pill)
                                    .bg(pal.cyan.opacity(0.14))
                                    .border_1()
                                    .border_color(pal.cyan.opacity(0.34))
                                    .text_size(scaled_f32(9.6, cx))
                                    .font_bold()
                                    .text_color(pal.cyan)
                                    .child(recency_label)
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_shrink_0()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(r_pill)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_size(scaled_f32(9.5, cx))
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .child(watchlist::recency_pending_sync(locale))
                                    .into_any_element()
                            }),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(mono_font)
                                    .text_size(scaled_f32(10.3, cx))
                                    .text_color(pal.text_muted)
                                    .child(meta_text),
                            )
                            .when(!st.prune_mode, |line2| {
                                line2.child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap(px(2.0))
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "lab-watch-{}",
                                                ch.channel_id
                                            )))
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::ChartColumn)
                                            .label(watchlist::btn_row_lab(locale))
                                            .tooltip(watchlist::tooltip_open_creator_lab(locale))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                let target = cid_lab.clone();
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.open_creator_lab_for_channel_id(
                                                        &target, false, cx,
                                                    );
                                                });
                                            }),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "edit-group-watch-{}",
                                                ch.channel_id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Tag)
                                            .tooltip(watchlist::tooltip_edit_channel_group(locale))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(move |_, window, cx| {
                                                cx.stop_propagation();
                                                if !window.has_active_dialog(cx) {
                                                    open_watchlist_group_dialog(
                                                        Some(cid_grp.as_str()),
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            }),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "rm-watch-{}",
                                                ch.channel_id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Trash)
                                            .tooltip(watchlist::tooltip_remove_channel(locale))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                let target = cid_rm.clone();
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.remove_watched_channel_by_id(&target, cx);
                                                });
                                            }),
                                        ),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}
