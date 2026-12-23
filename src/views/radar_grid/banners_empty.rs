use super::RadarGridView;
use crate::assets::parse_pack_icon;
use crate::dialogs::{open_settings_dialog, open_watchlist_import_dialog};
use crate::states::{DirectInspectBanner, GlobalStore, NavTarget};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, div, px,
};
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD, os_credential_vault_name},
    models::{StudyWorkflowStatus, WatchedChannel, WatchlistDurationMode},
    scoring::format_compact_views,
};

impl RadarGridView {
    pub(super) fn render_direct_inspect_banner(
        banner: &DirectInspectBanner,
        direct_channel_watched: bool,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &App,
    ) -> AnyElement {
        let s = locale.strings();
        match banner {
            DirectInspectBanner::Video { title, .. } => h_flex()
                .id("direct-video-banner")
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .px_4()
                .py(px(6.0))
                .bg(pal.accent_soft)
                .border_b_1()
                .border_color(pal.border)
                .text_size(scaled_f32(11.5, cx))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .flex_1()
                        .child(Icon::new(IconName::Play).size(px(13.0)))
                        .child(div().min_w_0().truncate().child(format!(
                            "{}: \"{}\" ({})",
                            locale.pick("Direct Video Inspect", "链接直达拆解"),
                            title,
                            locale.pick(
                                "15-upload baseline ready · Discovery caps bypassed",
                                "已核算近15期基线 · 豁免赛道筛选上限"
                            )
                        ))),
                )
                .child(
                    Button::new("clear-direct-inspect")
                        .ghost()
                        .xsmall()
                        .label(locale.pick("Back to All Cached", "返回全部缓存"))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.select_discover_nav(NavTarget::AllOutliers, cx);
                            });
                        }),
                )
                .into_any_element(),
            DirectInspectBanner::Channel {
                channel_id,
                channel_title,
                channel_handle,
                channel_url,
                subs,
                median_views,
                upload_count,
            } => {
                let watch_entry = WatchedChannel {
                    channel_id: channel_id.to_string(),
                    channel_title: channel_title.to_string(),
                    channel_handle: channel_handle.to_string(),
                    subs: *subs,
                    median_views: *median_views,
                    group_name: String::new(),
                    added_at_unix: chrono::Utc::now().timestamp(),
                };
                let open_url = channel_url.to_string();
                h_flex()
                    .id("direct-channel-banner")
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py(px(6.0))
                    .bg(pal.accent_soft)
                    .border_b_1()
                    .border_color(pal.border)
                    .text_size(scaled_f32(11.5, cx))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .flex_1()
                            .child(Icon::new(IconName::Radar).size(px(13.0)))
                            .child(div().min_w_0().truncate().child(format!(
                                "{}: {} ({}) · {} {} · {} {} · {} {}",
                                locale.pick("Channel Scout", "频道直达扫描"),
                                channel_title,
                                channel_handle,
                                format_compact_views(*subs),
                                s.metric_subs,
                                s.metric_channel_median,
                                format_compact_views(*median_views),
                                upload_count,
                                locale.pick("uploads", "期长片")
                            ))),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .flex_shrink_0()
                            .child({
                                let lab_cid = channel_id.to_string();
                                Button::new("btn-direct-open-creator-lab")
                                    .primary()
                                    .xsmall()
                                    .icon(IconName::ChartColumn)
                                    .label(locale.pick("Creator Lab", "作者实验室"))
                                    .on_click(move |_, _, cx| {
                                        let cid = lab_cid.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.open_creator_lab_for_channel_id(&cid, false, cx);
                                        });
                                    })
                            })
                            .child(
                                Button::new("open-direct-channel-yt")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::ExternalLink)
                                    .on_click(move |_, _, cx| {
                                        cx.open_url(&open_url);
                                    }),
                            )
                            .child(
                                Button::new("toggle-watch-direct-channel")
                                    .outline()
                                    .xsmall()
                                    .icon(if direct_channel_watched {
                                        IconName::UserCheck
                                    } else {
                                        IconName::UserPlus
                                    })
                                    .label(if direct_channel_watched {
                                        s.action_watching_channel
                                    } else {
                                        s.action_watch_channel
                                    })
                                    .on_click(move |_, _, cx| {
                                        let entry = watch_entry.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.toggle_watch_channel_entry(entry, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("clear-direct-inspect")
                                    .ghost()
                                    .xsmall()
                                    .label(locale.pick("Back to All Cached", "返回全部缓存"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.select_discover_nav(NavTarget::AllOutliers, cx);
                                        });
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    pub(super) fn render_custom_blitz_banner(
        kw: &str,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &App,
    ) -> impl IntoElement {
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .px_4()
            .py(px(6.0))
            .bg(pal.accent_soft)
            .border_b_1()
            .border_color(pal.border)
            .text_size(scaled_f32(11.5, cx))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Icon::new(IconName::Globe).size(px(13.0)))
                    .child(format!(
                        "{}: \"{}\" ({})",
                        locale.pick("Universal Keyword Blitz", "全领域突击检索"),
                        kw,
                        locale.pick(
                            "Domain anchor unlocked · Organic & Shorts guards active",
                            "已解锁全品类 · 投流假爆款与短视频守卫开启"
                        )
                    )),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .flex_shrink_0()
                    .child(
                        Button::new("btn-save-blitz-as-pack")
                            .primary()
                            .xsmall()
                            .icon(IconName::Plus)
                            .label(locale.pick("+ Save as Pack", "+ 存为赛道包"))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    let _ = store.promote_custom_query_to_niche_pack(None, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("clear-custom-blitz")
                            .ghost()
                            .xsmall()
                            .label(locale.pick("Back to All Cached", "返回全部缓存"))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.select_discover_nav(NavTarget::AllOutliers, cx);
                                });
                            }),
                    ),
            )
    }

    pub(super) fn render_saved_workflow_banner(
        active_filter: Option<StudyWorkflowStatus>,
        counts: (usize, usize, usize, usize),
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (total, to_study, adaptable, produced) = counts;
        let fs_hdr = scaled_f32(11.2, cx);
        let options: [(Option<StudyWorkflowStatus>, &'static str, String); 4] = [
            (
                None,
                "saved-status-filter-all",
                format!("{} ({total})", locale.pick("All", "全部")),
            ),
            (
                Some(StudyWorkflowStatus::ToStudy),
                "saved-status-filter-to-study",
                format!(
                    "{} ({to_study})",
                    StudyWorkflowStatus::ToStudy.label(locale)
                ),
            ),
            (
                Some(StudyWorkflowStatus::Adaptable),
                "saved-status-filter-adaptable",
                format!(
                    "{} ({adaptable})",
                    StudyWorkflowStatus::Adaptable.label(locale)
                ),
            ),
            (
                Some(StudyWorkflowStatus::Produced),
                "saved-status-filter-produced",
                format!(
                    "{} ({produced})",
                    StudyWorkflowStatus::Produced.label(locale)
                ),
            ),
        ];

        h_flex()
            .id("saved-workflow-filter-banner")
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .py(px(7.0))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(fs_hdr)
                    .font_bold()
                    .text_color(pal.text_sec)
                    .child(Icon::new(IconName::BookmarkCheck).size(px(13.0)))
                    .child(locale.pick("STUDY PIPELINE STATUS", "选题复盘推进状态")),
            )
            .child(
                h_flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1p5()
                    .children(options.into_iter().map(|(status_opt, btn_id, label)| {
                        let is_active = active_filter == status_opt;
                        Button::new(btn_id)
                            .xsmall()
                            .when(is_active, Button::primary)
                            .when(!is_active, Button::outline)
                            .label(label)
                            .on_click(move |_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_saved_status_filter(status_opt, cx);
                                });
                            })
                    })),
            )
    }

    pub(super) fn render_empty_state(
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (
            locale,
            has_api_key,
            total_cached,
            active_nav,
            active_pack_info,
            active_pack_cached,
            scanning,
            progress_label,
            saved_status_filter,
            saved_total,
            watchlist_total,
            watchlist_window_days,
            watchlist_has_group_filter,
            watchlist_duration_mode,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let (pack_info, pack_cached) = match &store.active_nav {
                NavTarget::NichePack(pid) => (
                    store.packs.iter().find(|p| p.id == pid.as_ref()).cloned(),
                    store.pack_hit_count(pid.as_ref()),
                ),
                _ => (None, store.total_cached_count()),
            };
            (
                store.locale,
                store.has_api_key,
                store.total_cached_count(),
                store.active_nav.clone(),
                pack_info,
                pack_cached,
                store.scanning,
                store.scan_progress_label.clone(),
                store.saved_status_filter,
                store.saved_bookmarks_count(),
                store.watchlist_count(),
                store.watchlist_window_days,
                store.watchlist_group_filter.is_some(),
                store.watchlist_duration_mode,
            )
        };

        let scoped_cached_count = if matches!(active_nav, NavTarget::NichePack(_)) {
            active_pack_cached
        } else {
            total_cached
        };

        let (icon, headline, subtitle) = if scanning {
            (
                IconName::Radar,
                locale
                    .pick(
                        "Scouting YouTube Outliers...",
                        "正在穿透检索 YouTube 黑马爆款...",
                    )
                    .to_owned(),
                if progress_label.is_empty() {
                    locale.strings().status_scanning.to_owned()
                } else {
                    progress_label.to_string()
                },
            )
        } else if matches!(active_nav, NavTarget::SavedBookmarks)
            && saved_status_filter.is_some()
            && saved_total > 0
        {
            (
                IconName::BookmarkCheck,
                locale
                    .pick(
                        "No Saved Videos in This Workflow Status",
                        "当前选题推进状态下暂无收藏视频",
                    )
                    .to_owned(),
                locale
                    .pick(
                        "Switch back to All Saved or update any video's study status in the right Teardown Inspector.",
                        "可切回「全部」查看全部收藏，或在右侧拆解工作台切换任意视频的复盘推进状态。",
                    )
                    .to_owned(),
            )
        } else if matches!(active_nav, NavTarget::SavedBookmarks) {
            (
                IconName::Bookmark,
                locale
                    .pick("No Saved Bookmarks Yet", "暂无已收藏的样板视频")
                    .to_owned(),
                locale
                    .pick(
                        "Click the bookmark icon on any outlier card to build your forensic swipe file.",
                        "点击任意爆款卡片左下角书签按钮，即可沉淀你的高点击选题样板库。",
                    )
                    .to_owned(),
            )
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) && watchlist_total > 0 {
            (
                IconName::RefreshCw,
                locale
                    .pick(
                        "No Uploads in This Recency Window Yet",
                        "该时间窗口下暂无关注作者新片缓存",
                    )
                    .to_owned(),
                locale
                    .pick(
                        "Click Refresh Watchlist to pull fresh uploads from tracked creators, or click any creator chip above to open their Creator Lab.",
                        "点击上方「刷新关注作者」主动拉取最新长片周报，或直接点击任一关注作者进入其 Creator Lab 专属频道页。",
                    )
                    .to_owned(),
            )
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) {
            (
                IconName::Eye,
                locale
                    .pick("No Tracked Channels Yet", "暂无追踪中的黑马频道")
                    .to_owned(),
                locale
                    .pick(
                        "Select an outlier card and click +Watch in the right inspector, or paste any @handle in Cmd+K to study and watch creators.",
                        "选中任意异常爆款点击 +关注号，或在顶部 Cmd+K 直接粘贴 @handle 进入作者实验室后一键关注。",
                    )
                    .to_owned(),
            )
        } else if !has_api_key && scoped_cached_count == 0 {
            let vault_name = os_credential_vault_name(locale);
            (
                IconName::KeyRound,
                locale
                    .pick(
                        "Configure YouTube Data API v3 Key to Start Scouting",
                        "配置免费 YouTube Data API v3 密钥即可开始挖掘",
                    )
                    .to_owned(),
                match locale {
                    Locale::En => format!(
                        "Paste your free BYOK API Key in Settings ({PRIMARY_MOD}+,) (encrypted in {vault_name}), verify proxy, and click Scout Active Pack."
                    ),
                    Locale::ZhCn => format!(
                        "按 {PRIMARY_MOD}+, 打开系统设置填入免费申请的 YouTube API 密钥（加密存入{vault_name}），点击下方按钮按需扫描当前赛道。"
                    ),
                },
            )
        } else if let Some(ref pack) = active_pack_info
            && scoped_cached_count == 0
        {
            let pack_title = pack.display_name(locale);
            let seed_cnt = pack.enabled_query_count();
            let total_seed_cnt = pack.queries.len();
            let subs_cap = format_compact_views(pack.default_max_subs);
            (
                parse_pack_icon(&pack.icon),
                match locale {
                    Locale::En => format!("\"{pack_title}\" Has Not Been Scanned Yet"),
                    Locale::ZhCn => format!("「{pack_title}」尚未扫描"),
                },
                match locale {
                    Locale::En => format!(
                        "Selecting an empty Niche Pack never spends API quota automatically. Ready with {seed_cnt}/{total_seed_cnt} active seed hooks (default <= {subs_cap} subs) — click Scout below when you want to scan."
                    ),
                    Locale::ZhCn => format!(
                        "切换至空赛道包不会自动消耗 API 配额。当前赛道启用 {seed_cnt}/{total_seed_cnt} 条高意图种子句式（默认订阅上限 <= {subs_cap}），点击下方按钮即可按需发起扫描。"
                    ),
                },
            )
        } else if scoped_cached_count == 0 {
            (
                IconName::Radar,
                locale
                    .pick(
                        "Ready to Hunt Low-Sub Outliers",
                        "就绪：一键启动低粉异常爆款扫描",
                    )
                    .to_owned(),
                match locale {
                    Locale::En => format!(
                        "Pick any Niche Pack in the left sidebar and click Scout Active Pack, or press {PRIMARY_MOD}+K to scout an ad-hoc topic."
                    ),
                    Locale::ZhCn => format!(
                        "在左侧选择任一精选赛道包并点击「一键扫描当前赛道」，或按 {PRIMARY_MOD}+K 输入任意灵感关键词突击扫描。"
                    ),
                },
            )
        } else {
            (
                IconName::SlidersHorizontal,
                locale
                    .pick(
                        "No Outliers Match Current Filters",
                        "当前筛选阈值下暂无命中结果",
                    )
                    .to_owned(),
                locale.strings().empty_no_outliers.to_owned(),
            )
        };

        let show_saved_all_cta = !scanning
            && matches!(active_nav, NavTarget::SavedBookmarks)
            && saved_status_filter.is_some()
            && saved_total > 0;
        let show_wl_all_cta = !scanning
            && matches!(active_nav, NavTarget::ChannelWatchlist)
            && watchlist_total > 0
            && (watchlist_window_days.is_some()
                || watchlist_has_group_filter
                || watchlist_duration_mode != WatchlistDurationMode::All);
        let show_wl_refresh_cta =
            !scanning && matches!(active_nav, NavTarget::ChannelWatchlist) && watchlist_total > 0;
        let show_wl_import_cta =
            !scanning && matches!(active_nav, NavTarget::ChannelWatchlist) && watchlist_total == 0;
        let show_settings_cta = !scanning && !has_api_key && scoped_cached_count == 0;
        let show_scout_cta = !scanning
            && has_api_key
            && !matches!(
                active_nav,
                NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist
            );
        let show_reset_cta = !scanning
            && scoped_cached_count > 0
            && !matches!(
                active_nav,
                NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist
            );

        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let cta_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let fs_headline = scaled_f32(14.5, cx);
        let fs_sub = scaled_f32(12.2, cx);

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
                            .child(Icon::new(icon).size(px(20.0)).text_color(pal.text)),
                    )
                    .child(
                        div()
                            .text_size(fs_headline)
                            .font_bold()
                            .text_color(pal.text)
                            .child(headline),
                    )
                    .child(
                        div()
                            .text_size(fs_sub)
                            .text_color(pal.text_sec)
                            .text_center()
                            .child(subtitle),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .mt_1()
                            .when(show_saved_all_cta, |el| {
                                el.child(
                                    Button::new("empty-saved-show-all")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::BookmarkCheck)
                                        .label(locale.pick("Show All Saved", "查看全部收藏"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.set_saved_status_filter(None, cx);
                                            });
                                        }),
                                )
                            })
                            .when(show_wl_import_cta, |el| {
                                el.child(
                                    Button::new("empty-wl-import")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::FolderOpen)
                                        .label(locale.pick(
                                            "Batch Import Channels (TXT / JSON)",
                                            "批量导入频道清单（TXT / JSON）",
                                        ))
                                        .on_click(|_, window, cx| {
                                            if !window.has_active_dialog(cx) {
                                                open_watchlist_import_dialog(
                                                    String::new(),
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }),
                                )
                            })
                            .when(show_wl_refresh_cta, |el| {
                                el.child(
                                    Button::new("empty-wl-rss-fast")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::Zap)
                                        .label(locale.pick("RSS Fast Scan", "RSS 今日快扫"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.fast_scan_watchlist_rss_now(cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("empty-wl-refresh")
                                        .outline()
                                        .h(cta_h)
                                        .icon(IconName::RefreshCw)
                                        .label(locale.pick("Deep Refresh", "深度强刷"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.refresh_watchlist_now(true, cx);
                                            });
                                        }),
                                )
                            })
                            .when(show_wl_all_cta, |el| {
                                el.child(
                                    Button::new("empty-wl-show-all")
                                        .outline()
                                        .h(cta_h)
                                        .label(locale.pick("Show All Tracked", "查看全部缓存"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.set_watchlist_window(None, cx);
                                                store.set_watchlist_group_filter(None, cx);
                                                store.set_watchlist_duration_mode(
                                                    WatchlistDurationMode::All,
                                                    cx,
                                                );
                                            });
                                        }),
                                )
                            })
                            .when(show_settings_cta, |el| {
                                el.child(
                                    Button::new("empty-open-settings")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::Settings)
                                        .label(format!(
                                            "{} ({PRIMARY_MOD}+,)",
                                            locale.pick("Open Settings", "打开设置")
                                        ))
                                        .on_click(|_, window, cx| {
                                            if !window.has_active_dialog(cx) {
                                                open_settings_dialog(window, cx);
                                            }
                                        }),
                                )
                            })
                            .when(show_scout_cta, |el| {
                                el.child(
                                    Button::new("empty-scout-active")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::Radar)
                                        .label(locale.pick("Scout Active Pack", "一键扫描当前赛道"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.scout_active_pack(false, cx);
                                            });
                                        }),
                                )
                            })
                            .when(show_reset_cta, |el| {
                                el.child(
                                    Button::new("empty-reset-filters")
                                        .outline()
                                        .h(cta_h)
                                        .icon(IconName::RotateCw)
                                        .label(locale.pick("Reset Filters", "重置筛选条件"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.reset_all_filters(window, cx);
                                        })),
                                )
                            }),
                    ),
            )
    }
}
