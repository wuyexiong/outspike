use super::RadarGridView;
use crate::dialogs::{open_watchlist_group_dialog, open_watchlist_import_dialog};
use crate::states::GlobalStore;
use crate::theme::{OutspikePalette, control_radius, pill_radius, scaled_f32};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    i18n::Locale,
    models::{SortBy, WatchedChannel, WatchlistDurationMode},
    scoring::format_compact_views,
    watchlist::{ChannelHealthReport, ChannelHealthSignal},
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(super) struct WatchlistBannerProps<'a> {
    pub watched_all: &'a [WatchedChannel],
    pub health_by_channel: &'a HashMap<String, ChannelHealthReport>,
    pub group_filter: Option<&'a str>,
    pub named_groups: &'a [(String, usize)],
    pub ungrouped_count: usize,
    pub window_days: Option<u32>,
    pub sort_by: SortBy,
    pub duration_mode: WatchlistDurationMode,
    pub refreshing: bool,
    pub rss_refreshing: bool,
}

pub(super) fn build_watched_lookup_sets(
    watched_channels: &[WatchedChannel],
) -> (Arc<HashSet<String>>, Arc<HashSet<String>>) {
    let mut wl_id_set: HashSet<String> = HashSet::new();
    let mut wl_handle_set: HashSet<String> = HashSet::new();
    for ch in watched_channels {
        if !ch.is_handle_stub() && !ch.channel_id.trim().is_empty() {
            wl_id_set.insert(ch.channel_id.clone());
        }
        if ch.channel_handle.trim().starts_with('@') {
            wl_handle_set.insert(ch.channel_handle.trim().to_ascii_lowercase());
        } else if ch.is_handle_stub() {
            wl_handle_set.insert(ch.channel_id.trim().to_ascii_lowercase());
        }
    }
    (Arc::new(wl_id_set), Arc::new(wl_handle_set))
}

impl RadarGridView {
    pub(super) fn render_watchlist_banner(
        props: &WatchlistBannerProps<'_>,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let watched_all = props.watched_all;
        let health_by_channel = props.health_by_channel;
        let group_filter = props.group_filter;
        let named_groups = props.named_groups;
        let ungrouped_count = props.ungrouped_count;
        let window_days = props.window_days;
        let sort_by = props.sort_by;
        let duration_mode = props.duration_mode;
        let refreshing = props.refreshing;
        let rss_refreshing = props.rss_refreshing;
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let fs_hdr = scaled_f32(11.5, cx);
        let fs_label = scaled_f32(10.6, cx);
        let fs_title = scaled_f32(12.0, cx);
        let fs_sub = scaled_f32(10.5, cx);

        let visible_watched: Vec<&WatchedChannel> = watched_all
            .iter()
            .filter(|ch| match group_filter {
                None => true,
                Some(target) => ch.normalized_group() == target.trim(),
            })
            .collect();

        let default_import_group = group_filter
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .unwrap_or("")
            .to_owned();

        let window_opts: [(Option<u32>, &'static str, &'static str); 5] = [
            (
                Some(1),
                "wl-win-1d",
                locale.pick("Today (24h)", "今日(24h)"),
            ),
            (Some(5), "wl-win-5d", locale.pick("5d", "5日")),
            (Some(7), "wl-win-7d", locale.pick("7d", "7日")),
            (Some(30), "wl-win-30d", locale.pick("30d", "30日")),
            (None, "wl-win-all", locale.pick("All", "全部")),
        ];

        let sort_opts: [(SortBy, &'static str, &'static str); 4] = [
            (
                SortBy::ViewsPerHour,
                "wl-sort-vph",
                locale.pick("VPH Surge", "VPH 小时飙升"),
            ),
            (
                SortBy::ViewsPerDay,
                "wl-sort-velocity",
                locale.pick("Daily Velocity", "日均流速"),
            ),
            (
                SortBy::OutlierMultiplier,
                "wl-sort-mult",
                locale.pick("Multiplier", "频道倍数"),
            ),
            (
                SortBy::TotalViews,
                "wl-sort-views",
                locale.pick("Total Views", "总播放量"),
            ),
        ];

        let duration_opts: [(WatchlistDurationMode, &'static str); 3] = [
            (WatchlistDurationMode::LongformOnly, "wl-dur-longform"),
            (WatchlistDurationMode::IncludeShortClips, "wl-dur-clips"),
            (WatchlistDurationMode::All, "wl-dur-all"),
        ];

        let any_syncing = refreshing || rss_refreshing;
        let show_ungrouped_pill = ungrouped_count > 0 && !named_groups.is_empty();

        v_flex()
            .id("watchlist-header-banner")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py_3()
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            // Row 1: Header + Group/Import management + Dual Refresh Triggers (RSS 0-Quota vs Deep 50/ch)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .text_size(fs_hdr)
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::Eye).size(px(13.0)))
                            .child(if visible_watched.len() == watched_all.len() {
                                format!(
                                    "{} ({}) · {}",
                                    locale.pick("TRACKED BENCHMARK CHANNELS", "分组垂直频道热点雷达"),
                                    watched_all.len(),
                                    locale.pick(
                                        "Click any creator for Creator Lab",
                                        "点击任意作者进入 Creator Lab"
                                    )
                                )
                            } else {
                                format!(
                                    "{} ({}/{})",
                                    locale.pick("TRACKED BENCHMARK CHANNELS", "分组垂直频道热点雷达"),
                                    visible_watched.len(),
                                    watched_all.len()
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-watchlist-manage-groups")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Tag)
                                    .label(locale.pick("Edit Groups", "编辑分组"))
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_watchlist_group_dialog(None, window, cx);
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-watchlist-import-export")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::FolderOpen)
                                    .label(locale.pick("Import / Export", "批量导入"))
                                    .on_click(move |_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_watchlist_import_dialog(
                                                default_import_group.clone(),
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-watchlist-rss-fast")
                                    .primary()
                                    .xsmall()
                                    .icon(IconName::Zap)
                                    .loading(rss_refreshing)
                                    .disabled(any_syncing && !rss_refreshing)
                                    .label(locale.pick(
                                        "RSS Fast Scan (Low Quota)",
                                        "RSS 今日快扫（极省配额）",
                                    ))
                                    .tooltip(locale.pick(
                                        "Probes official YouTube channel RSS feeds at 0 quota, then batch-fetches live views & VPH via videos.list (1 unit / 50 videos).",
                                        "0 配额探测 YouTube 官方频道 RSS 最新视频，再批量查询实时播放量与 VPH（50 条仅 1 点配额）。",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.fast_scan_watchlist_rss_now(cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-refresh-watchlist")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::RefreshCw)
                                    .loading(refreshing)
                                    .disabled(any_syncing && !refreshing)
                                    .label(locale.pick("Deep Refresh", "深度强刷"))
                                    .tooltip(locale.pick(
                                        "Pulls up to 50 uploads per channel via playlistItems.list (1 unit/ch) and refreshes live subscriber & median baselines.",
                                        "绕过 24h 缓存，单频道深度拉取最新 50 期视频（仍仅 1 点/频道）并刷新订阅与中位数基线。",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.refresh_watchlist_now(true, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            // Row 2: Channel Group Filter Pills
            .child(
                h_flex()
                    .id("watchlist-group-pills")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(fs_label)
                            .font_semibold()
                            .text_color(pal.text_muted)
                            .child(locale.pick("Group:", "分组：")),
                    )
                    .child(
                        Button::new("wl-group-all")
                            .xsmall()
                            .when(group_filter.is_none(), Button::primary)
                            .when(group_filter.is_some(), Button::outline)
                            .label(format!(
                                "{} ({})",
                                locale.pick("All Groups", "全部频道"),
                                watched_all.len()
                            ))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_watchlist_group_filter(None, cx);
                                });
                            }),
                    )
                    .children(named_groups.iter().enumerate().map(|(idx, (name, cnt))| {
                        let active = group_filter == Some(name.as_str());
                        let target_group = name.clone();
                        Button::new(SharedString::from(format!("wl-group-item-{idx}")))
                            .xsmall()
                            .when(active, Button::primary)
                            .when(!active, Button::outline)
                            .label(format!("{name} ({cnt})"))
                            .on_click(move |_, _, cx| {
                                let g = target_group.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_watchlist_group_filter(Some(g), cx);
                                });
                            })
                    }))
                    .when(show_ungrouped_pill, |el| {
                        let active = group_filter == Some("");
                        el.child(
                            Button::new("wl-group-ungrouped")
                                .xsmall()
                                .when(active, Button::primary)
                                .when(!active, Button::outline)
                                .label(format!(
                                    "{} ({ungrouped_count})",
                                    locale.pick("Ungrouped", "未分组")
                                ))
                                .on_click(|_, _, cx| {
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.set_watchlist_group_filter(Some(String::new()), cx);
                                    });
                                }),
                        )
                    }),
            )
            // Row 3: Recency Window (Today 24h / 5d / 7d / 30d / All) + Sort (VPH / Velocity / Mult / Views) + Duration Mode
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(fs_label)
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .mr_0p5()
                                    .child(locale.pick("Window:", "窗口：")),
                            )
                            .children(window_opts.into_iter().map(|(win_opt, btn_id, label)| {
                                let active = window_days == win_opt;
                                Button::new(btn_id)
                                    .xsmall()
                                    .when(active, Button::primary)
                                    .when(!active, Button::outline)
                                    .label(label)
                                    .on_click(move |_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.set_watchlist_window(win_opt, cx);
                                        });
                                    })
                            })),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(fs_label)
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .mr_0p5()
                                    .child(locale.pick("Sort:", "排序：")),
                            )
                            .children(sort_opts.into_iter().map(|(sort_opt, btn_id, label)| {
                                let active = sort_by == sort_opt;
                                Button::new(btn_id)
                                    .xsmall()
                                    .when(active, Button::primary)
                                    .when(!active, Button::outline)
                                    .label(label)
                                    .on_click(move |_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.set_watchlist_sort(sort_opt, cx);
                                        });
                                    })
                            })),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(fs_label)
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .mr_0p5()
                                    .child(locale.pick("Length:", "时长：")),
                            )
                            .children(duration_opts.into_iter().map(|(dur_opt, btn_id)| {
                                let active = duration_mode == dur_opt;
                                Button::new(btn_id)
                                    .xsmall()
                                    .when(active, Button::primary)
                                    .when(!active, Button::outline)
                                    .label(dur_opt.label(locale))
                                    .on_click(move |_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.set_watchlist_duration_mode(dur_opt, cx);
                                        });
                                    })
                            })),
                    ),
            )
            // Row 4: Tracked Channel Chips (filtered by active group)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .children(visible_watched.into_iter().map(|ch| {
                        let cid_lab = ch.channel_id.clone();
                        let cid_group = ch.channel_id.clone();
                        let cid_remove = ch.channel_id.clone();
                        let group_badge = ch.normalized_group().to_owned();
                        let health_report = health_by_channel
                            .get(&ch.channel_id)
                            .filter(|rep| rep.has_warnings());
                        let channel_url = if ch.channel_handle.starts_with('@') {
                            format!("https://www.youtube.com/{}", ch.channel_handle)
                        } else if ch.is_handle_stub() {
                            format!("https://www.youtube.com/{}", ch.channel_id)
                        } else {
                            format!("https://www.youtube.com/channel/{}", ch.channel_id)
                        };
                        h_flex()
                            .id(ElementId::Name(
                                format!("watch-card-{}", ch.channel_id).into(),
                            ))
                            .test_support()
                            .items_center()
                            .gap_1p5()
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(r_ctrl)
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .cursor_pointer()
                            .hover(|s| s.border_color(pal.accent))
                            .on_click(move |_, _, cx| {
                                let target = cid_lab.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.open_creator_lab_for_channel_id(&target, false, cx);
                                });
                            })
                            .child(
                                v_flex()
                                    .gap(px(2.0))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .flex_wrap()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .text_size(fs_title)
                                                    .font_bold()
                                                    .text_color(pal.text)
                                                    .child(ch.channel_title.clone()),
                                            )
                                            .when(!group_badge.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .px(px(5.0))
                                                        .py(px(1.0))
                                                        .rounded(r_pill)
                                                        .bg(pal.accent_soft)
                                                        .text_size(scaled_f32(9.6, cx))
                                                        .font_semibold()
                                                        .text_color(pal.accent)
                                                        .child(group_badge),
                                                )
                                            })
                                            .when_some(health_report, |el, rep| {
                                                let cid_key = ch.channel_id.clone();
                                                el.child(
                                                    h_flex()
                                                        .id(ElementId::Name(
                                                            format!("watch-health-{cid_key}").into(),
                                                        ))
                                                        .test_support()
                                                        .items_center()
                                                        .gap_1()
                                                        .children(rep.signals.iter().map(|sig| {
                                                            let (bg_col, fg_col, icon_name) =
                                                                match sig {
                                                                    ChannelHealthSignal::Dormant {
                                                                        ..
                                                                    } => (
                                                                        pal.streak_bg,
                                                                        pal.streak_fg,
                                                                        IconName::Clock,
                                                                    ),
                                                                    ChannelHealthSignal::ShortsHeavy {
                                                                        ..
                                                                    } => (
                                                                        pal.accent_soft,
                                                                        pal.cyan,
                                                                        IconName::Smartphone,
                                                                    ),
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
                                                                format!(
                                                                    "watch-health-{cid_key}-{}",
                                                                    sig.code()
                                                                )
                                                                .into(),
                                                            );
                                                            h_flex()
                                                                .id(pill_id)
                                                                .test_support()
                                                                .items_center()
                                                                .gap(px(2.5))
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(r_pill)
                                                                .bg(bg_col)
                                                                .text_size(scaled_f32(9.4, cx))
                                                                .font_bold()
                                                                .text_color(fg_col)
                                                                .tooltip(move |window, cx| {
                                                                    Tooltip::new(tip_text.clone())
                                                                        .build(window, cx)
                                                                })
                                                                .child(
                                                                    Icon::new(icon_name)
                                                                        .size(px(9.5))
                                                                        .text_color(fg_col),
                                                                )
                                                                .child(sig.badge_label(locale))
                                                        })),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .text_size(scaled_f32(9.8, cx))
                                                    .font_semibold()
                                                    .text_color(pal.accent)
                                                    .child(locale.pick("Lab ->", "档案 ->")),
                                            ),
                                    )
                                    .child(
                                        div().text_size(fs_sub).text_color(pal.text_muted).child(
                                            format!(
                                                "{} {} · {} {}",
                                                format_compact_views(ch.subs),
                                                locale.strings().metric_subs,
                                                locale.strings().metric_channel_median,
                                                format_compact_views(ch.median_views)
                                            ),
                                        ),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "edit-group-watch-{}",
                                    ch.channel_id
                                )))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Tag)
                                .tooltip(locale.pick("Edit channel group", "编辑频道分组"))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    if !window.has_active_dialog(cx) {
                                        open_watchlist_group_dialog(
                                            Some(cid_group.as_str()),
                                            window,
                                            cx,
                                        );
                                    }
                                }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "open-watch-{}",
                                    ch.channel_id
                                )))
                                .ghost()
                                .xsmall()
                                .icon(IconName::ExternalLink)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.open_url(&channel_url);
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
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.stop_propagation();
                                        let target = cid_remove.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.remove_watched_channel_by_id(&target, cx);
                                        });
                                    },
                                )),
                            )
                    })),
            )
    }
}
