use super::RadarGridView;
use crate::assets::parse_pack_icon;
use crate::dialogs::{open_settings_dialog, open_watchlist_import_dialog};
use crate::states::{DirectInspectBanner, GlobalStore, NavTarget, PackScope};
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
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    i18n::{
        Locale, PRIMARY_MOD, os_credential_vault_name,
        tr::{radar, watchlist},
    },
    models::{RadarMode, WatchedChannel, WatchlistDurationMode},
    niche_presets::{raw_queries_for_pack_mode, resolve_queries_for_pack_mode},
    scoring::format_compact_views,
};

impl RadarGridView {
    pub(super) fn render_hidden_toggle_button(
        hidden_in_view: usize,
        show_hidden: bool,
        locale: Locale,
        ctrl_h: Pixels,
    ) -> impl IntoElement {
        Button::new("btn-toggle-hidden-videos")
            .h(ctrl_h)
            .px(px(8.5))
            .when(show_hidden, Button::primary)
            .when(!show_hidden, Button::outline)
            .icon(if show_hidden {
                IconName::Eye
            } else {
                IconName::EyeOff
            })
            .label(radar::btn_hidden_count(locale, hidden_in_view))
            .on_click(|_, _, cx| {
                GlobalStore::get(cx).update(cx, |store, cx| {
                    store.toggle_show_hidden_videos(cx);
                });
            })
    }

    pub(super) fn render_hidden_videos_banner(
        hidden_in_view: usize,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &App,
    ) -> impl IntoElement {
        h_flex()
            .id("hidden-videos-banner")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .py(px(6.5))
            .bg(pal.accent_soft)
            .border_b_1()
            .border_color(pal.accent)
            .text_size(scaled_f32(11.5, cx))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .flex_1()
                    .text_color(pal.text)
                    .child(
                        Icon::new(IconName::EyeOff)
                            .size(px(13.5))
                            .text_color(pal.accent),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(radar::hidden_banner_notice(locale, hidden_in_view)),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
                    .child(
                        Button::new("btn-restore-view-hidden")
                            .primary()
                            .xsmall()
                            .icon(IconName::RotateCw)
                            .label(radar::btn_restore_all_hidden(locale, hidden_in_view))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.restore_visible_hidden_videos(cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("btn-exit-hidden-view")
                            .outline()
                            .xsmall()
                            .label(radar::btn_exit_hidden_view(locale))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.set_show_hidden_videos(false, cx);
                                });
                            }),
                    ),
            )
    }

    pub(super) fn render_direct_inspect_banner(
        banner: &DirectInspectBanner,
        direct_channel_watched: bool,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &App,
    ) -> AnyElement {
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
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(radar::direct_video_banner(locale, title)),
                        ),
                )
                .child(
                    Button::new("clear-direct-inspect")
                        .ghost()
                        .xsmall()
                        .label(radar::btn_back_to_all_cached(locale))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                let target = match store.radar_mode {
                                    RadarMode::Outlier => NavTarget::OutlierScout,
                                    RadarMode::FreshBreakout => NavTarget::FreshBreakouts,
                                };
                                store.select_discover_nav(target, cx);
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
                                radar::direct_channel_prefix(locale),
                                channel_title,
                                channel_handle,
                                format_compact_views(*subs),
                                radar::metric_subs(locale),
                                radar::metric_channel_median(locale),
                                format_compact_views(*median_views),
                                upload_count,
                                radar::unit_uploads(locale)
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
                                    .label(radar::btn_creator_lab(locale))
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
                                        watchlist::action_watching_channel(locale)
                                    } else {
                                        watchlist::action_watch_channel(locale)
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
                                    .label(radar::btn_back_to_all_cached(locale))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            let target = match store.radar_mode {
                                                RadarMode::Outlier => NavTarget::OutlierScout,
                                                RadarMode::FreshBreakout => {
                                                    NavTarget::FreshBreakouts
                                                }
                                            };
                                            store.select_discover_nav(target, cx);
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
                    .child(radar::custom_blitz_banner(locale, kw)),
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
                            .label(radar::btn_save_as_pack(locale))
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
                            .label(radar::btn_back_to_all_cached(locale))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    let target = match store.radar_mode {
                                        RadarMode::Outlier => NavTarget::OutlierScout,
                                        RadarMode::FreshBreakout => NavTarget::FreshBreakouts,
                                    };
                                    store.select_discover_nav(target, cx);
                                });
                            }),
                    ),
            )
    }

    pub(super) fn render_empty_state(
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (
            locale,
            has_api_key,
            radar_mode,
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
            watchlist_has_focused_channel,
            watchlist_duration_mode,
            visible_hidden_count,
            show_hidden_videos,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let (pack_info, pack_cached) = match store.active_scope() {
                PackScope::Pack(pid)
                    if matches!(
                        store.active_nav,
                        NavTarget::OutlierScout | NavTarget::FreshBreakouts
                    ) =>
                {
                    (
                        store.packs.iter().find(|p| p.id == pid.as_ref()).cloned(),
                        store.pack_hit_count_for_mode(store.radar_mode, pid.as_ref()),
                    )
                }
                _ => (None, store.total_cached_count()),
            };
            (
                store.locale,
                store.has_api_key,
                store.radar_mode,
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
                store.watchlist_focused_channel_id.is_some(),
                store.watchlist_duration_mode,
                store.visible_hidden_count(),
                store.show_hidden_videos,
            )
        };

        let scoped_cached_count = if active_pack_info.is_some() {
            active_pack_cached
        } else {
            total_cached
        };
        let all_hidden_in_view = !scanning && !show_hidden_videos && visible_hidden_count > 0;

        let (icon, headline, subtitle) = if scanning {
            (
                IconName::Radar,
                radar::empty_scouting_headline(locale).to_owned(),
                if progress_label.is_empty() {
                    radar::status_scanning(locale).to_owned()
                } else {
                    progress_label.to_string()
                },
            )
        } else if all_hidden_in_view {
            (
                IconName::EyeOff,
                radar::empty_all_hidden_headline(locale).to_owned(),
                radar::empty_all_hidden_sub(locale, visible_hidden_count),
            )
        } else if matches!(active_nav, NavTarget::SavedBookmarks)
            && saved_status_filter.is_some()
            && saved_total > 0
        {
            (
                IconName::BookmarkCheck,
                radar::empty_saved_status_headline(locale).to_owned(),
                radar::empty_saved_status_sub(locale).to_owned(),
            )
        } else if matches!(active_nav, NavTarget::SavedBookmarks) {
            (
                IconName::Bookmark,
                radar::empty_saved_headline(locale).to_owned(),
                radar::empty_saved_sub(locale).to_owned(),
            )
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) && watchlist_total > 0 {
            (
                IconName::RefreshCw,
                radar::empty_wl_window_headline(locale).to_owned(),
                radar::empty_wl_window_sub(locale).to_owned(),
            )
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) {
            (
                IconName::Eye,
                radar::empty_wl_headline(locale).to_owned(),
                radar::empty_wl_sub(locale).to_owned(),
            )
        } else if !has_api_key && scoped_cached_count == 0 {
            let vault_name = os_credential_vault_name(locale);
            (
                IconName::KeyRound,
                radar::empty_api_key_headline(locale).to_owned(),
                radar::empty_api_key_sub(locale, PRIMARY_MOD, vault_name),
            )
        } else if let Some(ref pack) = active_pack_info
            && scoped_cached_count == 0
        {
            let pack_title = pack.display_name(locale);
            let seed_cnt = resolve_queries_for_pack_mode(pack, radar_mode).len();
            let total_seed_cnt = raw_queries_for_pack_mode(pack, radar_mode).len();
            let subs_cap = if radar_mode == RadarMode::FreshBreakout {
                radar::filter_unlimited(locale).to_owned()
            } else {
                format_compact_views(pack.default_max_subs)
            };
            (
                parse_pack_icon(&pack.icon),
                radar::empty_pack_headline(locale, pack_title),
                radar::empty_pack_sub(locale, seed_cnt, total_seed_cnt, &subs_cap),
            )
        } else if scoped_cached_count == 0 && matches!(active_nav, NavTarget::FreshBreakouts) {
            (
                IconName::Flame,
                radar::empty_fresh_ready_headline(locale).to_owned(),
                radar::empty_fresh_ready_sub(locale).to_owned(),
            )
        } else if scoped_cached_count == 0 {
            (
                IconName::Radar,
                radar::empty_ready_headline(locale).to_owned(),
                radar::empty_ready_sub(locale, PRIMARY_MOD),
            )
        } else {
            (
                IconName::SlidersHorizontal,
                radar::empty_filter_headline(locale).to_owned(),
                radar::empty_no_outliers(locale).to_owned(),
            )
        };

        let show_saved_all_cta = !scanning
            && !all_hidden_in_view
            && matches!(active_nav, NavTarget::SavedBookmarks)
            && saved_status_filter.is_some()
            && saved_total > 0;
        let show_wl_all_cta = !scanning
            && !all_hidden_in_view
            && matches!(active_nav, NavTarget::ChannelWatchlist)
            && watchlist_total > 0
            && (watchlist_window_days.is_some()
                || watchlist_has_group_filter
                || watchlist_has_focused_channel
                || watchlist_duration_mode != WatchlistDurationMode::All);
        let show_wl_refresh_cta = !scanning
            && !all_hidden_in_view
            && matches!(active_nav, NavTarget::ChannelWatchlist)
            && watchlist_total > 0;
        let show_wl_import_cta = !scanning
            && !all_hidden_in_view
            && matches!(active_nav, NavTarget::ChannelWatchlist)
            && watchlist_total == 0;
        let show_settings_cta =
            !scanning && !all_hidden_in_view && !has_api_key && scoped_cached_count == 0;
        let show_scout_cta = !scanning
            && !all_hidden_in_view
            && has_api_key
            && !matches!(
                active_nav,
                NavTarget::SavedBookmarks | NavTarget::ChannelWatchlist
            );
        let show_reset_cta = !scanning
            && !all_hidden_in_view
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
                            .when(all_hidden_in_view, |el| {
                                el.child(
                                    Button::new("empty-show-hidden")
                                        .outline()
                                        .h(cta_h)
                                        .icon(IconName::Eye)
                                        .label(radar::btn_hidden_count(
                                            locale,
                                            visible_hidden_count,
                                        ))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.set_show_hidden_videos(true, cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("empty-restore-all-hidden")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::RotateCw)
                                        .label(radar::btn_restore_all_hidden(
                                            locale,
                                            visible_hidden_count,
                                        ))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.restore_visible_hidden_videos(cx);
                                            });
                                        }),
                                )
                            })
                            .when(show_saved_all_cta, |el| {
                                el.child(
                                    Button::new("empty-saved-show-all")
                                        .primary()
                                        .h(cta_h)
                                        .icon(IconName::BookmarkCheck)
                                        .label(radar::btn_show_all_saved(locale))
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
                                        .label(radar::btn_batch_import_channels(locale))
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
                                        .label(radar::btn_rss_fast_scan_short(locale))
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
                                        .label(watchlist::btn_deep_refresh(locale))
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
                                        .label(radar::btn_show_all_tracked(locale))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.set_watchlist_window(None, cx);
                                                store.set_watchlist_group_filter(None, cx);
                                                store.set_watchlist_focused_channel(None, cx);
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
                                            radar::btn_open_settings(locale)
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
                                        .label(radar::btn_scout_active_pack(locale))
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
                                        .label(radar::btn_reset_filters(locale))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.reset_all_filters(window, cx);
                                        })),
                                )
                            }),
                    ),
            )
    }
}
