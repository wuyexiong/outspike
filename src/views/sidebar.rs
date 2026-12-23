use crate::states::{GlobalStore, NavTarget, StoreEvent};
use crate::theme::{
    OutspikePalette, SIDEBAR_ITEM_GAP, SIDEBAR_ITEM_HEIGHT, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Theme,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    sidebar::{Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem},
    v_flex,
};
use gpui_kit::{
    App, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, Window, div, px,
};
use outspike_core::i18n::tr;

pub struct SidebarView {
    scroll_handle: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl SidebarView {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = cx.global::<GlobalStore>().entity();
        let sub = cx.subscribe(&store, |_this, _store, event: &StoreEvent, cx| {
            if matches!(
                event,
                StoreEvent::NavChanged(_)
                    | StoreEvent::PacksUpdated
                    | StoreEvent::CachesCleared
                    | StoreEvent::OutliersUpdated
                    | StoreEvent::CreatorLabUpdated
                    | StoreEvent::RecentLookupsUpdated
                    | StoreEvent::SwipeAtomsUpdated
                    | StoreEvent::SettingsUpdated
                    | StoreEvent::LocaleChanged(_)
                    | StoreEvent::ThemeChanged(_)
            ) {
                cx.notify();
            }
        });

        Self {
            scroll_handle: ScrollHandle::new(),
            _subscriptions: vec![sub],
        }
    }
}

fn render_count_badge(
    test_id: &'static str,
    count: usize,
    active_tint: Option<(Hsla, Hsla, Hsla)>,
    cx: &App,
) -> gpui_kit::AnyElement {
    let pal = OutspikePalette::current(cx);
    let mono_font = Theme::global(cx).mono_font_family.clone();
    let (bg_col, border_col, fg_col) = active_tint.unwrap_or((
        pal.bg_elevated,
        pal.border,
        if count > 0 {
            pal.text_sec
        } else {
            pal.text_muted
        },
    ));
    div()
        .id(test_id)
        .test_support()
        .px(px(6.5))
        .py(px(1.5))
        .rounded(pill_radius(9.0, cx))
        .bg(bg_col)
        .border_1()
        .border_color(border_col)
        .font_family(mono_font)
        .text_size(scaled_f32(10.5, cx))
        .text_color(fg_col)
        .child(count.to_string())
        .into_any_element()
}

fn style_sidebar_item(item: SidebarMenuItem, cx: &App) -> SidebarMenuItem {
    item.min_h(scaled_px(SIDEBAR_ITEM_HEIGHT, cx))
        .px(px(10.0))
        .py(px(6.0))
        .cursor_pointer()
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let (
            locale,
            effective_nav,
            outlier_count,
            fresh_count,
            watch_count,
            saved_count,
            swipe_count,
            recent_count,
            self_channel_id,
            my_channel_badge,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.locale,
                store.effective_list_nav().clone(),
                store.outlier_pool_count(),
                store.fresh_pool_count(),
                store.watchlist_count(),
                store.saved_bookmarks_count(),
                store.swipe_atoms_count(),
                store.recent_lookups_count(),
                store.self_channel_id.clone(),
                store.my_channel_badge_label(),
            )
        };

        let is_outlier_active = matches!(effective_nav, NavTarget::OutlierScout);
        let is_fresh_active = matches!(effective_nav, NavTarget::FreshBreakouts);
        let is_watch_active = matches!(effective_nav, NavTarget::ChannelWatchlist);
        let is_saved_active = matches!(effective_nav, NavTarget::SavedBookmarks);
        let is_swipe_active = matches!(effective_nav, NavTarget::SwipeLibrary);
        let is_my_channel_active = match &effective_nav {
            NavTarget::CreatorLab(cid) => {
                cid.is_empty() || self_channel_id.as_deref() == Some(cid.as_ref())
            }
            _ => false,
        };
        let is_recent_active = matches!(effective_nav, NavTarget::RecentLookups);

        let outlier_tint = is_outlier_active.then_some((pal.accent_soft, pal.accent, pal.accent));
        let fresh_tint = is_fresh_active.then_some((pal.mega_bg.opacity(0.16), pal.hot, pal.hot));

        v_flex()
            .id("left-sidebar-pane")
            .size_full()
            .bg(pal.bg_sidebar)
            .border_r_1()
            .border_color(pal.border)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("sidebar-scroll-area")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .child(
                                Sidebar::new("outspike-sidebar")
                                    .collapsible(SidebarCollapsible::None)
                                    .w_full()
                                    .border_0()
                                    .child(
                                        SidebarGroup::new(tr::sidebar::nav_group_discover(locale))
                                            .child(
                                                SidebarMenu::new()
                                                    .gap(SIDEBAR_ITEM_GAP)
                                                    .child(
                                                        style_sidebar_item(
                                                            SidebarMenuItem::new(
                                                                tr::sidebar::nav_outlier_scout(
                                                                    locale,
                                                                ),
                                                            )
                                                            .id("sidebar-nav-outlier")
                                                            .icon(IconName::Crosshair)
                                                            .active(is_outlier_active),
                                                            cx,
                                                        )
                                                        .suffix(move |_, cx| {
                                                            render_count_badge(
                                                                "sidebar-nav-outlier",
                                                                outlier_count,
                                                                outlier_tint,
                                                                cx,
                                                            )
                                                        })
                                                        .on_click(|_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.select_discover_nav(
                                                                        NavTarget::OutlierScout,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                        }),
                                                    )
                                                    .child(
                                                        style_sidebar_item(
                                                            SidebarMenuItem::new(
                                                                tr::sidebar::nav_fresh_breakouts(
                                                                    locale,
                                                                ),
                                                            )
                                                            .id("sidebar-nav-fresh")
                                                            .icon(IconName::Flame)
                                                            .active(is_fresh_active),
                                                            cx,
                                                        )
                                                        .suffix(move |_, cx| {
                                                            render_count_badge(
                                                                "sidebar-nav-fresh",
                                                                fresh_count,
                                                                fresh_tint,
                                                                cx,
                                                            )
                                                        })
                                                        .on_click(|_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.select_discover_nav(
                                                                        NavTarget::FreshBreakouts,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                        }),
                                                    )
                                                    .child(
                                                        style_sidebar_item(
                                                            SidebarMenuItem::new(
                                                                tr::sidebar::nav_watchlist_feed(
                                                                    locale,
                                                                ),
                                                            )
                                                            .id("sidebar-nav-watchlist")
                                                            .icon(IconName::Eye)
                                                            .active(is_watch_active),
                                                            cx,
                                                        )
                                                        .suffix(move |_, cx| {
                                                            render_count_badge(
                                                                "sidebar-nav-watchlist",
                                                                watch_count,
                                                                None,
                                                                cx,
                                                            )
                                                        })
                                                        .on_click(|_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.select_discover_nav(
                                                                        NavTarget::ChannelWatchlist,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                        }),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        SidebarGroup::new(tr::sidebar::nav_group_studio(locale))
                                            .child(
                                                SidebarMenu::new()
                                                    .gap(SIDEBAR_ITEM_GAP)
                                                    .child(
                                                        style_sidebar_item(
                                                            SidebarMenuItem::new(
                                                                tr::sidebar::nav_saved_samples(
                                                                    locale,
                                                                ),
                                                            )
                                                            .id("sidebar-nav-saved")
                                                            .icon(IconName::Bookmark)
                                                            .active(is_saved_active),
                                                            cx,
                                                        )
                                                        .suffix(move |_, cx| {
                                                            render_count_badge(
                                                                "sidebar-nav-saved",
                                                                saved_count,
                                                                None,
                                                                cx,
                                                            )
                                                        })
                                                        .on_click(|_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.select_discover_nav(
                                                                        NavTarget::SavedBookmarks,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                        }),
                                                    )
                                                    .child(
                                                        style_sidebar_item(
                                                            SidebarMenuItem::new(
                                                                tr::sidebar::nav_swipe_elements(
                                                                    locale,
                                                                ),
                                                            )
                                                            .id("sidebar-nav-swipe-library")
                                                            .icon(IconName::Scissors)
                                                            .active(is_swipe_active),
                                                            cx,
                                                        )
                                                        .suffix(move |_, cx| {
                                                            render_count_badge(
                                                                "sidebar-nav-swipe-library",
                                                                swipe_count,
                                                                None,
                                                                cx,
                                                            )
                                                        })
                                                        .on_click(|_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.select_discover_nav(
                                                                        NavTarget::SwipeLibrary,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                        }),
                                                    )
                                                    .child(
                                                        style_sidebar_item(
                                                            SidebarMenuItem::new(
                                                                tr::sidebar::nav_my_channel_short(
                                                                    locale,
                                                                ),
                                                            )
                                                            .id("sidebar-nav-my-channel")
                                                            .icon(IconName::UserCheck)
                                                            .active(is_my_channel_active),
                                                            cx,
                                                        )
                                                        .suffix(move |_, cx| {
                                                            let pal = OutspikePalette::current(cx);
                                                            let mono_font = Theme::global(cx)
                                                                .mono_font_family
                                                                .clone();
                                                            let text: SharedString =
                                                                my_channel_badge
                                                                    .clone()
                                                                    .unwrap_or_else(|| {
                                                                        tr::sidebar::badge_bind(
                                                                            locale,
                                                                        )
                                                                        .into()
                                                                    });
                                                            let is_bound =
                                                                my_channel_badge.is_some();
                                                            div()
                                                                .id("sidebar-nav-my-channel")
                                                                .test_support()
                                                                .max_w(px(76.0))
                                                                .truncate()
                                                                .px(px(6.0))
                                                                .py(px(1.5))
                                                                .rounded(pill_radius(9.0, cx))
                                                                .bg(if is_bound {
                                                                    pal.accent_soft
                                                                } else {
                                                                    pal.bg_elevated
                                                                })
                                                                .border_1()
                                                                .border_color(if is_bound {
                                                                    pal.accent
                                                                } else {
                                                                    pal.border
                                                                })
                                                                .font_family(mono_font)
                                                                .text_size(scaled_f32(10.0, cx))
                                                                .text_color(if is_bound {
                                                                    pal.accent
                                                                } else {
                                                                    pal.text_muted
                                                                })
                                                                .child(text)
                                                                .into_any_element()
                                                        })
                                                        .on_click(|_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.open_my_channel_lab(cx);
                                                                },
                                                            );
                                                        }),
                                                    )
                                                    .child(
                                                        style_sidebar_item(
                                                            SidebarMenuItem::new(
                                                                tr::sidebar::nav_recent_direct(
                                                                    locale,
                                                                ),
                                                            )
                                                            .id("sidebar-nav-recent")
                                                            .icon(IconName::Clock)
                                                            .active(is_recent_active),
                                                            cx,
                                                        )
                                                        .suffix(move |_, cx| {
                                                            render_count_badge(
                                                                "sidebar-nav-recent",
                                                                recent_count,
                                                                None,
                                                                cx,
                                                            )
                                                        })
                                                        .on_click(|_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.select_discover_nav(
                                                                        NavTarget::RecentLookups,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                        }),
                                                    ),
                                            ),
                                    ),
                            ),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical),
            )
    }
}
