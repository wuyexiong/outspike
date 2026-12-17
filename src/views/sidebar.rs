use crate::actions::NewNichePack;
use crate::assets::parse_pack_icon;
use crate::states::{GlobalStore, NavTarget, StoreEvent};
use crate::theme::OutscoutPalette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Sizable as _, StyledExt as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    sidebar::{Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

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
                    | StoreEvent::OutliersUpdated
                    | StoreEvent::ScanStateChanged { .. }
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

fn render_count_badge(count: usize, cx: &App) -> gpui_kit::AnyElement {
    let pal = OutscoutPalette::current(cx);
    let mono_font = Theme::global(cx).mono_font_family.clone();
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(9.0))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(pal.border)
        .font_family(mono_font)
        .text_size(px(10.5))
        .text_color(pal.text_muted)
        .child(count.to_string())
        .into_any_element()
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutscoutPalette::current(cx);
        let (
            locale,
            active_nav,
            packs,
            all_count,
            saved_count,
            watch_count,
            scanning,
            progress_label,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.locale,
                store.active_nav.clone(),
                store.packs.clone(),
                store.total_cached_count(),
                store.saved_bookmarks_count(),
                store.watchlist_count(),
                store.scanning,
                store.scan_progress_label.clone(),
            )
        };

        let s = locale.strings();
        let is_all_active = matches!(active_nav, NavTarget::AllOutliers);
        let is_saved_active = matches!(active_nav, NavTarget::SavedBookmarks);
        let is_watch_active = matches!(active_nav, NavTarget::ChannelWatchlist);

        let pack_rows: Vec<SidebarMenuItem> = packs
            .iter()
            .map(|pack| {
                let pack_id: SharedString = pack.id.clone().into();
                let is_active =
                    matches!(&active_nav, NavTarget::NichePack(active_id) if active_id == &pack_id);
                let hit_cnt = cx.global::<GlobalStore>().read(cx).pack_hit_count(&pack.id);
                let icon = parse_pack_icon(&pack.icon);
                let label: SharedString = pack.display_name(locale).to_owned().into();
                let click_id = pack_id.clone();

                SidebarMenuItem::new(label)
                    .icon(icon)
                    .active(is_active)
                    .suffix(move |_, cx| render_count_badge(hit_cnt, cx))
                    .on_click(move |_, _, cx| {
                        let pid = click_id.clone();
                        GlobalStore::get(cx)
                            .update(cx, |store, cx| store.select_niche_pack(&pid, cx));
                    })
            })
            .collect();

        let cta_label: SharedString = if scanning {
            if progress_label.is_empty() {
                s.status_scanning.into()
            } else {
                progress_label
            }
        } else {
            locale.pick("Scout Active Pack", "一键扫描当前赛道").into()
        };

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
                                Sidebar::new("outscout-sidebar")
                                    .collapsible(SidebarCollapsible::None)
                                    .w_full()
                                    .border_0()
                                    .child(
                                        SidebarGroup::new(s.nav_discover).child(
                                            SidebarMenu::new()
                                                .child(
                                                    SidebarMenuItem::new(
                                                        locale
                                                            .pick("All Outliers", "全部命中的黑马"),
                                                    )
                                                    .icon(IconName::Radar)
                                                    .active(is_all_active)
                                                    .suffix(move |_, cx| {
                                                        render_count_badge(all_count, cx)
                                                    })
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.select_discover_nav(
                                                                    NavTarget::AllOutliers,
                                                                    cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                                )
                                                .child(
                                                    SidebarMenuItem::new(
                                                        locale.pick(
                                                            "Saved Bookmarks",
                                                            "已收藏的样板片",
                                                        ),
                                                    )
                                                    .icon(IconName::Bookmark)
                                                    .active(is_saved_active)
                                                    .suffix(move |_, cx| {
                                                        render_count_badge(saved_count, cx)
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
                                                    SidebarMenuItem::new(locale.pick(
                                                        "Channel Watchlist",
                                                        "追踪黑马频道库",
                                                    ))
                                                    .icon(IconName::Eye)
                                                    .active(is_watch_active)
                                                    .suffix(move |_, cx| {
                                                        render_count_badge(watch_count, cx)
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
                                        SidebarGroup::new(s.nav_niche_packs)
                                            .suffix(move |_, _| {
                                                Button::new("btn-sidebar-new-pack")
                                                    .ghost()
                                                    .xsmall()
                                                    .icon(IconName::Plus)
                                                    .label(locale.pick("New", "新建"))
                                                    .on_click(|_, window, cx| {
                                                        window.dispatch_action(
                                                            Box::new(NewNichePack),
                                                            cx,
                                                        );
                                                    })
                                            })
                                            .child(SidebarMenu::new().children(pack_rows)),
                                    ),
                            ),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical),
            )
            .child(
                // Bottom Primary CTA: Scout Active Pack (shows live Spinner + stage progress while scanning)
                div()
                    .w_full()
                    .flex_shrink_0()
                    .p(px(10.0))
                    .border_t_1()
                    .border_color(pal.border)
                    .child(if scanning {
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .px_3()
                            .py(px(8.5))
                            .rounded(px(7.0))
                            .bg(pal.accent_soft)
                            .border_1()
                            .border_color(pal.accent)
                            .text_size(px(11.5))
                            .font_bold()
                            .text_color(pal.text)
                            .child(Spinner::new().small())
                            .child(div().truncate().child(cta_label))
                            .into_any_element()
                    } else {
                        Button::new("btn-scout-active-pack")
                            .primary()
                            .w_full()
                            .icon(IconName::Radar)
                            .label(cta_label)
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.scout_active_pack(false, cx);
                                });
                            })
                            .into_any_element()
                    }),
            )
    }
}
