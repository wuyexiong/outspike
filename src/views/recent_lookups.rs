use crate::states::{GlobalStore, StoreEvent};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius,
    pill_radius, scaled_f32, scaled_px,
};
use chrono::Utc;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    h_flex,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, Window, div, px,
};
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD},
    models::{RecentLookup, RecentLookupKind},
};

/// Center-pane view for recent `Cmd+K` video, channel, and keyword lookups (Step 2.1).
/// Keeps up to 20 non-bookmarked lookups persistently accessible at 0 API quota within 24h cache.
pub struct RecentLookupsView {
    scroll_handle: ScrollHandle,
    kind_filter: Option<RecentLookupKind>,
    _subscriptions: Vec<Subscription>,
}

impl RecentLookupsView {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let sub = cx.subscribe(&store_entity, |_this, _store, event: &StoreEvent, cx| {
            if matches!(
                event,
                StoreEvent::RecentLookupsUpdated
                    | StoreEvent::LocaleChanged(_)
                    | StoreEvent::ThemeChanged(_)
            ) {
                cx.notify();
            }
        });
        Self {
            scroll_handle: ScrollHandle::new(),
            kind_filter: None,
            _subscriptions: vec![sub],
        }
    }

    fn format_relative_time(last_used_unix: i64, locale: Locale) -> String {
        let elapsed = Utc::now().timestamp().saturating_sub(last_used_unix).max(0);
        if elapsed < 60 {
            locale.pick("Just now", "刚刚").to_owned()
        } else if elapsed < 3_600 {
            let mins = elapsed / 60;
            match locale {
                Locale::En => format!("{mins}m ago"),
                Locale::ZhCn => format!("{mins} 分钟前"),
            }
        } else if elapsed < 86_400 {
            let hrs = elapsed / 3_600;
            match locale {
                Locale::En => format!("{hrs}h ago"),
                Locale::ZhCn => format!("{hrs} 小时前"),
            }
        } else {
            let days = elapsed / 86_400;
            match locale {
                Locale::En => format!("{days}d ago"),
                Locale::ZhCn => format!("{days} 天前"),
            }
        }
    }

    fn request_clear_recent_confirmation(
        total_count: usize,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if total_count == 0 || window.has_active_dialog(cx) {
            return;
        }
        let s = locale.strings();
        let hot_color = OutspikePalette::current(cx).hot;
        let dialog_btn_h = scaled_px(FORM_CONTROL_HEIGHT, cx);

        let title_str = locale.pick(
            "Clear Recent Lookups & Search History?",
            "确认清空最近直拆与搜索历史？",
        );
        let desc_str = match locale {
            Locale::En => format!(
                "This will remove all {total_count} recent Cmd+K video, channel, and keyword lookup records. Your Saved Bookmarks, Channel Watchlist, Custom Niche Packs, Study Notes, and 24h cache will remain intact."
            ),
            Locale::ZhCn => format!(
                "将清空全部 {total_count} 条最近直拆视频、频道与搜索历史记录。已收藏样板视频、追踪频道库、自定义赛道包、复盘笔记与 24h 本地缓存均不受影响。"
            ),
        };

        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .centered()
                .width(px(430.0))
                .icon(
                    Icon::new(IconName::TriangleAlert)
                        .size(px(18.0))
                        .text_color(hot_color),
                )
                .title(title_str)
                .description(desc_str.clone())
                .footer(
                    DialogFooter::new()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-clear-recent-lookups")
                                .outline()
                                .h(dialog_btn_h)
                                .label(s.action_cancel)
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-clear-recent-lookups")
                                .danger()
                                .h(dialog_btn_h)
                                .icon(IconName::Trash)
                                .label(locale.pick("Clear History", "确认清空"))
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.clear_all_recent_lookups(cx);
                                    });
                                }),
                        ),
                )
        });
    }
}

impl Render for RecentLookupsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let (locale, all_entries) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (store.locale, store.recent_lookups.clone())
        };

        let filtered: Vec<RecentLookup> = all_entries
            .iter()
            .filter(|entry| self.kind_filter.is_none_or(|req| entry.lookup_kind == req))
            .cloned()
            .collect();

        let total = all_entries.len();
        let vid_cnt = all_entries
            .iter()
            .filter(|e| e.lookup_kind == RecentLookupKind::Video)
            .count();
        let ch_cnt = all_entries
            .iter()
            .filter(|e| e.lookup_kind == RecentLookupKind::Channel)
            .count();
        let kw_cnt = all_entries
            .iter()
            .filter(|e| e.lookup_kind == RecentLookupKind::Keyword)
            .count();

        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);

        let filter_pills: [(Option<RecentLookupKind>, &'static str, String); 4] = [
            (
                None,
                "recent-filter-all",
                format!("{} ({total})", locale.pick("All", "全部")),
            ),
            (
                Some(RecentLookupKind::Video),
                "recent-filter-video",
                format!("{} ({vid_cnt})", RecentLookupKind::Video.label(locale)),
            ),
            (
                Some(RecentLookupKind::Channel),
                "recent-filter-channel",
                format!("{} ({ch_cnt})", RecentLookupKind::Channel.label(locale)),
            ),
            (
                Some(RecentLookupKind::Keyword),
                "recent-filter-keyword",
                format!("{} ({kw_cnt})", RecentLookupKind::Keyword.label(locale)),
            ),
        ];

        v_flex()
            .id("center-recent-lookups-pane")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .bg(pal.bg_app)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .bg(pal.bg_panel)
                    .border_b_1()
                    .border_color(pal.border)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(scaled_f32(14.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(Icon::new(IconName::Clock).size(px(15.0)).text_color(pal.accent))
                                    .child(locale.pick(
                                        "Recent Direct Lookups & Searches",
                                        "最近直拆与搜索历史",
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(11.2, cx))
                                    .text_color(pal.text_muted)
                                    .child(locale.pick(
                                        "Last 20 Cmd+K videos, @handle channels, and keyword blitzes · Reopen within 24h cache at 0 quota.",
                                        "自动保留最近 20 条未收藏的视频链接、@handle 频道与突击关键词 · 24h 缓存内 0 配额一键回看。",
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .children(filter_pills.into_iter().map(|(kind_opt, btn_id, label)| {
                                let active = self.kind_filter == kind_opt;
                                Button::new(btn_id)
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .when(active, Button::primary)
                                    .when(!active, Button::outline)
                                    .label(label)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.kind_filter = kind_opt;
                                        cx.notify();
                                    }))
                            }))
                            .when(total > 0, |el| {
                                el.child(
                                    Button::new("btn-clear-recent-lookups")
                                        .outline()
                                        .h(ctrl_h)
                                        .px(px(10.0))
                                        .icon(IconName::Trash)
                                        .label(locale.pick("Clear", "清空"))
                                        .on_click(cx.listener(move |_this, _, window, cx| {
                                            Self::request_clear_recent_confirmation(
                                                total, locale, window, cx,
                                            );
                                        })),
                                )
                            }),
                    ),
            )
            .child(if filtered.is_empty() {
                v_flex()
                    .flex_1()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .p_8()
                    .child(
                        v_flex()
                            .max_w(px(460.0))
                            .items_center()
                            .gap_3()
                            .p_6()
                            .rounded(r_card)
                            .bg(pal.bg_panel)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .size(px(42.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.accent_soft)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Clock)
                                            .size(px(20.0))
                                            .text_color(pal.accent),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(14.5, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(locale.pick(
                                        "No Recent Lookups Yet",
                                        "暂无最近直拆或搜索历史",
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(12.2, cx))
                                    .text_color(pal.text_sec)
                                    .text_center()
                                    .child(match locale {
                                        Locale::En => format!(
                                            "Press {PRIMARY_MOD}+K to paste any YouTube video URL, @handle, or keyword. Your latest 20 lookups stay right here for instant 0-quota recall."
                                        ),
                                        Locale::ZhCn => format!(
                                            "按 {PRIMARY_MOD}+K 粘贴任意 YouTube 视频链接、@handle 频道或搜索关键词，最近 20 条记录都会自动保存在这里方便随时回看。"
                                        ),
                                    }),
                            ),
                    )
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("recent-lookups-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .child(v_flex().w_full().p_4().gap_2().children(
                                filtered.into_iter().map(|entry| {
                                    let icon = match entry.lookup_kind {
                                        RecentLookupKind::Video => IconName::Play,
                                        RecentLookupKind::Channel => IconName::UserCheck,
                                        RecentLookupKind::Keyword => IconName::Search,
                                    };
                                    let kind_label = entry.lookup_kind.label(locale);
                                    let rel_time =
                                        Self::format_relative_time(entry.last_used_unix, locale);
                                    let reopen_entry = entry.clone();
                                    let reopen_btn_entry = entry.clone();
                                    let delete_key = entry.lookup_key.clone();
                                    let promote_kw = (entry.lookup_kind
                                        == RecentLookupKind::Keyword)
                                        .then(|| entry.target_value.clone());
                                    let row_id = ElementId::Name(
                                        format!("recent-item-{}", entry.lookup_key).into(),
                                    );
                                    let reopen_id = SharedString::from(format!(
                                        "reopen-recent-{}",
                                        entry.lookup_key
                                    ));
                                    let rm_id =
                                        SharedString::from(format!("rm-recent-{}", entry.lookup_key));
                                    let promote_id = SharedString::from(format!(
                                        "promote-recent-{}",
                                        entry.lookup_key
                                    ));

                                    h_flex()
                                        .id(row_id)
                                        .test_support()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .px_3()
                                        .py_2p5()
                                        .rounded(r_ctrl)
                                        .bg(pal.bg_card)
                                        .border_1()
                                        .border_color(pal.border)
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(pal.accent))
                                        .on_click(move |_, _, cx| {
                                            let target = reopen_entry.clone();
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.reopen_recent_lookup(&target, cx);
                                            });
                                        })
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap_2p5()
                                                .child(
                                                    div()
                                                        .size(px(30.0))
                                                        .flex_shrink_0()
                                                        .rounded(r_ctrl)
                                                        .bg(pal.accent_soft)
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            Icon::new(icon)
                                                                .size(px(14.0))
                                                                .text_color(pal.accent),
                                                        ),
                                                )
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .gap_0p5()
                                                        .child(
                                                            h_flex()
                                                                .items_center()
                                                                .gap_1p5()
                                                                .min_w_0()
                                                                .child(
                                                                    div()
                                                                        .flex_shrink_0()
                                                                        .px(px(5.5))
                                                                        .py(px(1.0))
                                                                        .rounded(r_pill)
                                                                        .bg(pal.bg_elevated)
                                                                        .border_1()
                                                                        .border_color(pal.border)
                                                                        .text_size(scaled_f32(
                                                                            10.0, cx,
                                                                        ))
                                                                        .font_semibold()
                                                                        .text_color(pal.text_sec)
                                                                        .child(kind_label),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .min_w_0()
                                                                        .truncate()
                                                                        .text_size(scaled_f32(
                                                                            12.8, cx,
                                                                        ))
                                                                        .font_bold()
                                                                        .text_color(pal.text)
                                                                        .child(entry.display_label),
                                                                ),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .font_family(mono_font.clone())
                                                                .text_size(scaled_f32(10.8, cx))
                                                                .text_color(pal.text_muted)
                                                                .when(
                                                                    !entry.meta_subtitle.is_empty(),
                                                                    |el| {
                                                                        el.child(
                                                                            div()
                                                                                .truncate()
                                                                                .child(
                                                                                    entry
                                                                                        .meta_subtitle,
                                                                                ),
                                                                        )
                                                                    },
                                                                )
                                                                .child(rel_time),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .flex_shrink_0()
                                                .items_center()
                                                .gap_2()
                                                .when_some(promote_kw, |el, kw| {
                                                    el.child(
                                                        Button::new(promote_id)
                                                            .outline()
                                                            .h(ctrl_h)
                                                            .px(px(10.0))
                                                            .icon(IconName::Plus)
                                                            .label(locale.pick(
                                                                "+ Save as Pack",
                                                                "+ 存为赛道包",
                                                            ))
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                },
                                                            )
                                                            .on_click(move |_, _, cx| {
                                                                cx.stop_propagation();
                                                                let target_kw = kw.clone();
                                                                GlobalStore::get(cx).update(
                                                                    cx,
                                                                    |store, cx| {
                                                                        let _ = store
                                                                            .promote_custom_query_to_niche_pack(
                                                                                Some(target_kw),
                                                                                cx,
                                                                            );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                })
                                                .child(
                                                    Button::new(reopen_id)
                                                        .outline()
                                                        .h(ctrl_h)
                                                        .px(px(10.0))
                                                        .label(locale.pick("Reopen", "一键回看"))
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, _, cx| {
                                                                cx.stop_propagation();
                                                            },
                                                        )
                                                        .on_click(move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            let target = reopen_btn_entry.clone();
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.reopen_recent_lookup(
                                                                        &target, cx,
                                                                    );
                                                                },
                                                            );
                                                        }),
                                                )
                                                .child(
                                                    Button::new(rm_id)
                                                        .ghost()
                                                        .h(ctrl_h)
                                                        .icon(IconName::Trash)
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, _, cx| {
                                                                cx.stop_propagation();
                                                            },
                                                        )
                                                        .on_click(move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            let k = delete_key.clone();
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store
                                                                        .remove_recent_lookup(&k, cx);
                                                                },
                                                            );
                                                        }),
                                                ),
                                        )
                                }),
                            )),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical)
                    .into_any_element()
            })
    }
}
