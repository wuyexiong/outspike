use super::{RadarGridView, StudyBadgesMap, WatchedLookupPair};
use crate::assets::parse_pack_icon;
use crate::dialogs::{open_watchlist_group_dialog, open_watchlist_import_dialog};
use crate::states::{AppStore, GlobalStore};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, TOPBAR_CONTROL_HEIGHT, control_radius, pill_radius,
    scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, StyledExt, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window, div, px,
};
use outspike_core::{
    i18n::{
        Locale,
        tr::{radar, watchlist},
    },
    models::{RadarViewMode, SortBy, WatchedChannel, WatchlistDurationMode},
    watchlist::find_curated_seed_group,
};
use std::collections::HashSet;
use std::sync::Arc;

pub(super) struct WatchlistBannerProps<'a> {
    pub watched_all: &'a [WatchedChannel],
    pub group_filter: Option<&'a str>,
    pub named_groups: &'a [(String, usize)],
    pub ungrouped_count: usize,
    pub roster_collapsed: bool,
    pub window_days: Option<u32>,
    pub sort_by: SortBy,
    pub duration_mode: WatchlistDurationMode,
    pub radar_view_mode: RadarViewMode,
    pub hidden_in_view: usize,
    pub show_hidden_videos: bool,
    pub refreshing: bool,
    pub rss_refreshing: bool,
}

struct GroupCapsuleSpec<'a> {
    id: ElementId,
    icon: IconName,
    label: SharedString,
    count: usize,
    active: bool,
    top_h: Pixels,
    r_ctrl: Pixels,
    r_badge: Pixels,
    fs_pill: Pixels,
    fs_badge: Pixels,
    mono_font: SharedString,
    pal: &'a OutspikePalette,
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
    pub(super) fn ensure_study_badges(&mut self, store: &AppStore) -> Arc<StudyBadgesMap> {
        let notes_rev = store.study_notes_revision;
        if let Some((rev, arc)) = &self.cached_study_badges
            && *rev == notes_rev
        {
            return Arc::clone(arc);
        }
        let built: StudyBadgesMap = store
            .study_notes
            .iter()
            .map(|(vid, note)| {
                (
                    vid.clone(),
                    (
                        note.workflow_status,
                        !note.takeaway_note.trim().is_empty() || !note.tags.is_empty(),
                    ),
                )
            })
            .collect();
        let arc = Arc::new(built);
        self.cached_study_badges = Some((notes_rev, Arc::clone(&arc)));
        arc
    }

    pub(super) fn ensure_watched_sets(&mut self, store: &AppStore) -> WatchedLookupPair {
        if let Some((ids, handles)) = &self.cached_watched_sets {
            return (Arc::clone(ids), Arc::clone(handles));
        }
        let built = build_watched_lookup_sets(&store.watched_channels);
        self.cached_watched_sets = Some((Arc::clone(&built.0), Arc::clone(&built.1)));
        built
    }
}

fn resolve_watchlist_group_icon(group_name: &str) -> IconName {
    find_curated_seed_group(group_name).map_or(IconName::Tag, |g| parse_pack_icon(g.icon))
}

fn render_group_capsule(
    spec: GroupCapsuleSpec<'_>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let pal = spec.pal;
    let active = spec.active;
    h_flex()
        .id(spec.id)
        .test_support()
        .flex_shrink_0()
        .h(spec.top_h)
        .items_center()
        .gap(px(5.5))
        .px(px(9.5))
        .rounded(spec.r_ctrl)
        .cursor_pointer()
        .text_size(spec.fs_pill)
        .bg(if active {
            pal.accent_soft
        } else {
            pal.bg_elevated
        })
        .border_1()
        .border_color(if active { pal.accent } else { pal.border })
        .text_color(if active { pal.text } else { pal.text_sec })
        .when(active, StyledExt::font_bold)
        .hover(|st| st.border_color(pal.accent).text_color(pal.text))
        .on_click(on_click)
        .child(Icon::new(spec.icon).size(px(13.0)).text_color(if active {
            pal.accent
        } else {
            pal.text_sec
        }))
        .child(div().child(spec.label))
        .child(
            div()
                .px(px(5.5))
                .py(px(1.0))
                .rounded(spec.r_badge)
                .bg(if active { pal.bg_app } else { pal.bg_panel })
                .font_family(spec.mono_font)
                .text_size(spec.fs_badge)
                .font_semibold()
                .text_color(if active { pal.accent } else { pal.text_sec })
                .child(spec.count.to_string()),
        )
}

fn render_segment_tab(
    id: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    r_inner: Pixels,
    fs_tab: Pixels,
    pal: &OutspikePalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    h_flex()
        .id(id)
        .test_support()
        .h_full()
        .px(px(8.5))
        .items_center()
        .justify_center()
        .rounded(r_inner)
        .cursor_pointer()
        .text_size(fs_tab)
        .when(active, |el| {
            el.bg(pal.accent).text_color(pal.accent_fg).font_bold()
        })
        .when(!active, |el| {
            el.text_color(pal.text_sec)
                .font_medium()
                .hover(|st| st.text_color(pal.text))
        })
        .on_click(on_click)
        .child(label.into())
}

impl RadarGridView {
    #[expect(
        clippy::too_many_lines,
        reason = "Dual-rail Watchlist top bar keeps Rail 1 (30px group capsules + sync actions) and Rail 2 (28px roster toggle + window/duration/sort segmented tracks + view/export) cohesive."
    )]
    pub(super) fn render_watchlist_banner(
        props: &WatchlistBannerProps<'_>,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let watched_all = props.watched_all;
        let group_filter = props.group_filter;
        let named_groups = props.named_groups;
        let ungrouped_count = props.ungrouped_count;
        let window_days = props.window_days;
        let sort_by = props.sort_by;
        let duration_mode = props.duration_mode;
        let refreshing = props.refreshing;
        let rss_refreshing = props.rss_refreshing;

        let top_h = scaled_px(TOPBAR_CONTROL_HEIGHT, cx);
        let filter_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_badge = pill_radius(9.0, cx);
        let r_inner = pill_radius(4.0, cx);
        let fs_pill = scaled_f32(12.0, cx);
        let fs_badge = scaled_f32(10.5, cx);
        let fs_label = scaled_f32(11.2, cx);
        let fs_tab = scaled_f32(11.6, cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();

        let group_scoped_count = match group_filter {
            None => watched_all.len(),
            Some(target) => watched_all
                .iter()
                .filter(|ch| ch.normalized_group() == target.trim())
                .count(),
        };

        let default_import_group = group_filter
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .unwrap_or("")
            .to_owned();

        let window_opts: [(Option<u32>, &'static str, &'static str); 5] = [
            (Some(1), "wl-win-1d", watchlist::win_today_24h(locale)),
            (Some(5), "wl-win-5d", watchlist::win_5d(locale)),
            (Some(7), "wl-win-7d", watchlist::win_7d(locale)),
            (Some(30), "wl-win-30d", watchlist::win_30d(locale)),
            (None, "wl-win-all", radar::filter_all(locale)),
        ];

        let duration_opts: [(WatchlistDurationMode, &'static str); 3] = [
            (WatchlistDurationMode::LongformOnly, "wl-dur-longform"),
            (WatchlistDurationMode::IncludeShortClips, "wl-dur-clips"),
            (WatchlistDurationMode::All, "wl-dur-all"),
        ];

        let sort_opts: [(SortBy, &'static str, &'static str); 4] = [
            (
                SortBy::ViewsPerHour,
                "wl-sort-vph",
                watchlist::sort_vph_surge(locale),
            ),
            (
                SortBy::ViewsPerDay,
                "wl-sort-velocity",
                watchlist::sort_daily_velocity(locale),
            ),
            (
                SortBy::OutlierMultiplier,
                "wl-sort-mult",
                watchlist::sort_multiplier(locale),
            ),
            (
                SortBy::TotalViews,
                "wl-sort-views",
                watchlist::sort_total_views(locale),
            ),
        ];

        let any_syncing = refreshing || rss_refreshing;
        let show_ungrouped_pill = ungrouped_count > 0 && !named_groups.is_empty();
        let roster_toggle_label: SharedString = if props.roster_collapsed {
            watchlist::btn_expand_roster_count(locale, group_scoped_count).into()
        } else {
            SharedString::new_static(watchlist::btn_collapse_roster(locale))
        };

        v_flex()
            .id("watchlist-header-banner")
            .test_support()
            .w_full()
            .flex_shrink_0()
            // Rail 1: Standardized 30px Group Capsule Horizontal Rail + Sync & Management Actions
            .child(
                h_flex()
                    .id("watchlist-group-rail-bar")
                    .test_support()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py(px(7.0))
                    .bg(pal.bg_sidebar)
                    .border_b_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .id("watchlist-group-pills")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .h(top_h)
                            .overflow_x_scroll()
                            .items_center()
                            .gap_1p5()
                            .child(render_group_capsule(
                                GroupCapsuleSpec {
                                    id: ElementId::Name("wl-group-all".into()),
                                    icon: IconName::Layers,
                                    label: SharedString::new_static(watchlist::group_all(locale)),
                                    count: watched_all.len(),
                                    active: group_filter.is_none(),
                                    top_h,
                                    r_ctrl,
                                    r_badge,
                                    fs_pill,
                                    fs_badge,
                                    mono_font: mono_font.clone(),
                                    pal,
                                },
                                |_, _, cx| {
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.set_watchlist_group_filter(None, cx);
                                    });
                                },
                            ))
                            .children(named_groups.iter().enumerate().map(|(idx, (name, cnt))| {
                                let active = group_filter == Some(name.as_str());
                                let target_group = name.clone();
                                render_group_capsule(
                                    GroupCapsuleSpec {
                                        id: ElementId::Name(format!("wl-group-item-{idx}").into()),
                                        icon: resolve_watchlist_group_icon(name),
                                        label: SharedString::from(name.clone()),
                                        count: *cnt,
                                        active,
                                        top_h,
                                        r_ctrl,
                                        r_badge,
                                        fs_pill,
                                        fs_badge,
                                        mono_font: mono_font.clone(),
                                        pal,
                                    },
                                    move |_, _, cx| {
                                        let g = target_group.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.set_watchlist_group_filter(Some(g), cx);
                                        });
                                    },
                                )
                            }))
                            .when(show_ungrouped_pill, |el| {
                                let active = group_filter == Some("");
                                el.child(render_group_capsule(
                                    GroupCapsuleSpec {
                                        id: ElementId::Name("wl-group-ungrouped".into()),
                                        icon: IconName::Tag,
                                        label: SharedString::new_static(
                                            watchlist::group_ungrouped(locale),
                                        ),
                                        count: ungrouped_count,
                                        active,
                                        top_h,
                                        r_ctrl,
                                        r_badge,
                                        fs_pill,
                                        fs_badge,
                                        mono_font: mono_font.clone(),
                                        pal,
                                    },
                                    |_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store
                                                .set_watchlist_group_filter(Some(String::new()), cx);
                                        });
                                    },
                                ))
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new("btn-watchlist-manage-groups")
                                    .outline()
                                    .h(top_h)
                                    .px(px(10.0))
                                    .icon(IconName::Tag)
                                    .label(watchlist::btn_edit_groups(locale))
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_watchlist_group_dialog(None, window, cx);
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-watchlist-import-export")
                                    .outline()
                                    .h(top_h)
                                    .px(px(10.0))
                                    .icon(IconName::FolderOpen)
                                    .label(watchlist::btn_import_export(locale))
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
                                    .h(top_h)
                                    .px(px(10.5))
                                    .icon(IconName::Zap)
                                    .loading(rss_refreshing)
                                    .disabled(any_syncing && !rss_refreshing)
                                    .label(radar::btn_rss_fast_scan_short(locale))
                                    .tooltip(watchlist::btn_rss_fast_scan_tooltip(locale))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.fast_scan_watchlist_rss_now(cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-refresh-watchlist")
                                    .outline()
                                    .h(top_h)
                                    .px(px(10.0))
                                    .icon(IconName::RefreshCw)
                                    .loading(refreshing)
                                    .disabled(any_syncing && !refreshing)
                                    .label(watchlist::btn_deep_refresh(locale))
                                    .tooltip(watchlist::btn_deep_refresh_tooltip(locale))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.refresh_watchlist_now(true, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            // Rail 2: Standardized 28px Roster Toggle + Window / Duration / Sort Segmented Tracks + View & Export
            .child(
                h_flex()
                    .id("watchlist-filter-rail-bar")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py(px(6.5))
                    .bg(pal.bg_panel)
                    .border_b_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("btn-toggle-watchlist-roster")
                                    .when(props.roster_collapsed, Button::primary)
                                    .when(!props.roster_collapsed, Button::outline)
                                    .h(filter_h)
                                    .px(px(9.5))
                                    .icon(IconName::PanelLeft)
                                    .label(roster_toggle_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.measured_viewport_width = None;
                                        GlobalStore::get(cx).update(
                                            cx,
                                            crate::states::AppStore::toggle_watchlist_roster_collapsed,
                                        );
                                    })),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_size(fs_label)
                                            .font_semibold()
                                            .text_color(pal.text_muted)
                                            .child(watchlist::label_window_colon(locale)),
                                    )
                                    .child(
                                        h_flex()
                                            .id("watchlist-window-track")
                                            .test_support()
                                            .flex_shrink_0()
                                            .h(filter_h)
                                            .items_center()
                                            .gap(px(2.0))
                                            .p(px(2.0))
                                            .rounded(r_ctrl)
                                            .bg(pal.bg_elevated)
                                            .border_1()
                                            .border_color(pal.border)
                                            .children(window_opts.into_iter().map(
                                                |(win_opt, btn_id, label)| {
                                                    render_segment_tab(
                                                        btn_id,
                                                        label,
                                                        window_days == win_opt,
                                                        r_inner,
                                                        fs_tab,
                                                        pal,
                                                        move |_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.set_watchlist_window(
                                                                        win_opt, cx,
                                                                    );
                                                                },
                                                            );
                                                        },
                                                    )
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_size(fs_label)
                                            .font_semibold()
                                            .text_color(pal.text_muted)
                                            .child(watchlist::label_length_colon(locale)),
                                    )
                                    .child(
                                        h_flex()
                                            .id("watchlist-duration-track")
                                            .test_support()
                                            .flex_shrink_0()
                                            .h(filter_h)
                                            .items_center()
                                            .gap(px(2.0))
                                            .p(px(2.0))
                                            .rounded(r_ctrl)
                                            .bg(pal.bg_elevated)
                                            .border_1()
                                            .border_color(pal.border)
                                            .children(duration_opts.into_iter().map(
                                                |(dur_opt, btn_id)| {
                                                    render_segment_tab(
                                                        btn_id,
                                                        dur_opt.label(locale),
                                                        duration_mode == dur_opt,
                                                        r_inner,
                                                        fs_tab,
                                                        pal,
                                                        move |_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.set_watchlist_duration_mode(
                                                                        dur_opt, cx,
                                                                    );
                                                                },
                                                            );
                                                        },
                                                    )
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_size(fs_label)
                                            .font_semibold()
                                            .text_color(pal.text_muted)
                                            .child(watchlist::label_sort_colon(locale)),
                                    )
                                    .child(
                                        h_flex()
                                            .id("watchlist-sort-track")
                                            .test_support()
                                            .flex_shrink_0()
                                            .h(filter_h)
                                            .items_center()
                                            .gap(px(2.0))
                                            .p(px(2.0))
                                            .rounded(r_ctrl)
                                            .bg(pal.bg_elevated)
                                            .border_1()
                                            .border_color(pal.border)
                                            .children(sort_opts.into_iter().map(
                                                |(sort_opt, btn_id, label)| {
                                                    render_segment_tab(
                                                        btn_id,
                                                        label,
                                                        sort_by == sort_opt,
                                                        r_inner,
                                                        fs_tab,
                                                        pal,
                                                        move |_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.set_watchlist_sort(
                                                                        sort_opt, cx,
                                                                    );
                                                                },
                                                            );
                                                        },
                                                    )
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1p5()
                            .when(props.hidden_in_view > 0 || props.show_hidden_videos, |el| {
                                el.child(Self::render_hidden_toggle_button(
                                    props.hidden_in_view,
                                    props.show_hidden_videos,
                                    locale,
                                    filter_h,
                                ))
                            })
                            .child(Self::render_view_mode_switcher(
                                props.radar_view_mode,
                                locale,
                                filter_h,
                                pal,
                                cx,
                            ))
                            .child(Self::render_export_dropdown_button(locale, filter_h)),
                    ),
            )
    }
}
