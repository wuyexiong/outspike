use crate::assets::parse_pack_icon;
use crate::dialogs::open_pack_editor_dialog;
use crate::states::{GlobalStore, NavTarget, StoreEvent};
use crate::theme::{
    OutspikePalette, PRIMARY_CTA_HEIGHT, SIDEBAR_ITEM_GAP, SIDEBAR_ITEM_HEIGHT, control_radius,
    pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Sizable as _, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::PopupMenuItem,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    sidebar::{Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    div, px,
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
                    | StoreEvent::PacksUpdated
                    | StoreEvent::FiltersSynced
                    | StoreEvent::FiltersReset
                    | StoreEvent::QuotaUpdated(_)
                    | StoreEvent::CachesCleared
                    | StoreEvent::OutliersUpdated
                    | StoreEvent::CreatorLabUpdated
                    | StoreEvent::RecentLookupsUpdated
                    | StoreEvent::SwipeAtomsUpdated
                    | StoreEvent::SettingsUpdated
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
    let pal = OutspikePalette::current(cx);
    let mono_font = Theme::global(cx).mono_font_family.clone();
    div()
        .px(px(6.5))
        .py(px(1.5))
        .rounded(pill_radius(9.0, cx))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(pal.border)
        .font_family(mono_font)
        .text_size(scaled_f32(10.5, cx))
        .text_color(if count > 0 {
            pal.text_sec
        } else {
            pal.text_muted
        })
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
            active_nav,
            packs,
            all_count,
            saved_count,
            swipe_count,
            watch_count,
            recent_count,
            self_channel_id,
            my_channel_badge,
            scanning,
            progress_label,
            scout_quota_tooltip,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let quota_tip = store.active_discovery_context().map(|ctx_info| {
                SharedString::from(
                    ctx_info
                        .quota_estimate
                        .format_tooltip_breakdown(store.locale),
                )
            });
            (
                store.locale,
                store.active_nav.clone(),
                store.packs.clone(),
                store.total_cached_count(),
                store.saved_bookmarks_count(),
                store.swipe_atoms_count(),
                store.watchlist_count(),
                store.recent_lookups_count(),
                store.self_channel_id.clone(),
                store.my_channel_badge_label(),
                store.scanning,
                store.scan_progress_label.clone(),
                quota_tip,
            )
        };

        let s = locale.strings();
        let is_all_active = matches!(active_nav, NavTarget::AllOutliers);
        let is_saved_active = matches!(active_nav, NavTarget::SavedBookmarks);
        let is_swipe_active = matches!(active_nav, NavTarget::SwipeLibrary);
        let is_watch_active = matches!(active_nav, NavTarget::ChannelWatchlist);
        let is_my_channel_active = match &active_nav {
            NavTarget::CreatorLab(cid) => {
                cid.is_empty() || self_channel_id.as_deref() == Some(cid.as_ref())
            }
            _ => false,
        };
        let is_recent_active = matches!(active_nav, NavTarget::RecentLookups);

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
                let is_builtin = pack.is_builtin;
                let pack_for_suffix = pack.clone();
                let pack_for_ctx = pack.clone();

                style_sidebar_item(
                    SidebarMenuItem::new(label)
                        .id(SharedString::from(format!("sidebar-pack-{}", pack.id)))
                        .icon(icon)
                        .active(is_active),
                    cx,
                )
                .suffix(move |_, cx| {
                    if is_builtin {
                        render_count_badge(hit_cnt, cx)
                    } else {
                        let edit_pack = pack_for_suffix.clone();
                        let edit_btn_id =
                            SharedString::from(format!("btn-edit-pack-{}", edit_pack.id));
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(edit_btn_id)
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Pencil)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_, window, cx| {
                                        cx.stop_propagation();
                                        if !window.has_active_dialog(cx) {
                                            open_pack_editor_dialog(
                                                Some(edit_pack.clone()),
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            )
                            .child(render_count_badge(hit_cnt, cx))
                            .into_any_element()
                    }
                })
                .context_menu(move |menu, _window, _cx| {
                    let ctx_pack = pack_for_ctx.clone();
                    let s = locale.strings();
                    let scout_id: SharedString = ctx_pack.id.clone().into();

                    if ctx_pack.is_builtin {
                        let clone_pack = ctx_pack.clone();
                        menu.item(
                            PopupMenuItem::new(locale.pick("Scout This Pack", "立即扫描此赛道"))
                                .icon(IconName::Radar)
                                .on_click(move |_, _, cx| {
                                    let pid = scout_id.clone();
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.select_niche_pack(&pid, cx);
                                        store.scout_active_pack(false, cx);
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new(
                                locale.pick("Clone as Custom Pack...", "以此为模板新建自定义包..."),
                            )
                            .icon(IconName::Copy)
                            .on_click(move |_, window, cx| {
                                if !window.has_active_dialog(cx) {
                                    open_pack_editor_dialog(Some(clone_pack.clone()), window, cx);
                                }
                            }),
                        )
                        .separator()
                        .item(
                            PopupMenuItem::new(
                                locale.pick("Reset Built-in Packs", "重置全部内置赛道包"),
                            )
                            .icon(IconName::RotateCw)
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.reset_builtin_packs(cx);
                                });
                            }),
                        )
                    } else {
                        let edit_pack = ctx_pack.clone();
                        let del_id = ctx_pack.id.clone();
                        menu.item(
                            PopupMenuItem::new(s.action_edit_pack)
                                .icon(IconName::Pencil)
                                .on_click(move |_, window, cx| {
                                    if !window.has_active_dialog(cx) {
                                        open_pack_editor_dialog(
                                            Some(edit_pack.clone()),
                                            window,
                                            cx,
                                        );
                                    }
                                }),
                        )
                        .item(
                            PopupMenuItem::new(locale.pick("Scout This Pack", "立即扫描此赛道"))
                                .icon(IconName::Radar)
                                .on_click(move |_, _, cx| {
                                    let pid = scout_id.clone();
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.select_niche_pack(&pid, cx);
                                        store.scout_active_pack(false, cx);
                                    });
                                }),
                        )
                        .separator()
                        .item(
                            PopupMenuItem::new(s.action_delete_pack)
                                .icon(IconName::Trash)
                                .on_click(move |_, _, cx| {
                                    let _ = GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.delete_custom_niche_pack(&del_id, cx)
                                    });
                                }),
                        )
                    }
                })
                .on_click(move |_, _, cx| {
                    let pid = click_id.clone();
                    GlobalStore::get(cx).update(cx, |store, cx| store.select_niche_pack(&pid, cx));
                })
            })
            .collect();

        let cta_label: SharedString = if scanning {
            if progress_label.is_empty() {
                s.status_scanning.into()
            } else {
                progress_label
            }
        } else if matches!(active_nav, NavTarget::ChannelWatchlist) {
            locale.pick("Refresh Watchlist", "刷新关注作者").into()
        } else if matches!(&active_nav, NavTarget::CreatorLab(cid) if !cid.is_empty()) {
            locale.pick("Sync 50 Uploads", "同步近 50 期长片").into()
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
                                Sidebar::new("outspike-sidebar")
                                    .collapsible(SidebarCollapsible::None)
                                    .w_full()
                                    .border_0()
                                    .child(
                                        SidebarGroup::new(s.nav_discover).child(
                                            SidebarMenu::new()
                                                .gap(SIDEBAR_ITEM_GAP)
                                                .child(
                                                    style_sidebar_item(
                                                        SidebarMenuItem::new(locale.pick(
                                                            "All Outliers",
                                                            "全部命中的黑马",
                                                        ))
                                                        .icon(IconName::Radar)
                                                        .active(is_all_active),
                                                        cx,
                                                    )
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
                                                    style_sidebar_item(
                                                        SidebarMenuItem::new(locale.pick(
                                                            "Saved Bookmarks",
                                                            "已收藏的样板片",
                                                        ))
                                                        .icon(IconName::Bookmark)
                                                        .active(is_saved_active),
                                                        cx,
                                                    )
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
                                                    style_sidebar_item(
                                                        SidebarMenuItem::new(locale.pick(
                                                            "Swipe Library",
                                                            "原子爆款元件库",
                                                        ))
                                                        .id("sidebar-nav-swipe-library")
                                                        .icon(IconName::Scissors)
                                                        .active(is_swipe_active),
                                                        cx,
                                                    )
                                                    .suffix(move |_, cx| {
                                                        render_count_badge(swipe_count, cx)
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
                                                        SidebarMenuItem::new(locale.pick(
                                                            "Channel Watchlist",
                                                            "追踪黑马频道库",
                                                        ))
                                                        .id("sidebar-nav-watchlist")
                                                        .icon(IconName::Eye)
                                                        .active(is_watch_active),
                                                        cx,
                                                    )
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
                                                )
                                                .child(
                                                    style_sidebar_item(
                                                        SidebarMenuItem::new(
                                                            locale
                                                                .pick("My Channel", "我的频道对标"),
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
                                                        let text: SharedString = my_channel_badge
                                                            .clone()
                                                            .unwrap_or_else(|| {
                                                                locale.pick("Bind", "绑定").into()
                                                            });
                                                        let is_bound = my_channel_badge.is_some();
                                                        div()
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
                                                        SidebarMenuItem::new(locale.pick(
                                                            "Recent Lookups",
                                                            "最近直拆 / 历史",
                                                        ))
                                                        .id("sidebar-nav-recent")
                                                        .icon(IconName::Clock)
                                                        .active(is_recent_active),
                                                        cx,
                                                    )
                                                    .suffix(move |_, cx| {
                                                        render_count_badge(recent_count, cx)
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
                                    )
                                    .child(
                                        SidebarGroup::new(s.nav_niche_packs)
                                            .suffix(move |_, cx| {
                                                Button::new("btn-sidebar-new-pack")
                                                    .outline()
                                                    .xsmall()
                                                    .h(scaled_px(px(22.0), cx))
                                                    .px(px(7.0))
                                                    .icon(IconName::Plus)
                                                    .label(locale.pick("New", "新建"))
                                                    .on_click(|_, window, cx| {
                                                        if !window.has_active_dialog(cx) {
                                                            open_pack_editor_dialog(
                                                                None, window, cx,
                                                            );
                                                        }
                                                    })
                                            })
                                            .child(
                                                SidebarMenu::new()
                                                    .gap(SIDEBAR_ITEM_GAP)
                                                    .children(pack_rows),
                                            ),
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
                            .h(scaled_px(PRIMARY_CTA_HEIGHT, cx))
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .px_3()
                            .rounded(control_radius(cx))
                            .bg(pal.accent_soft)
                            .border_1()
                            .border_color(pal.accent)
                            .text_size(scaled_f32(12.0, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(Spinner::new().small())
                            .child(div().truncate().child(cta_label))
                            .into_any_element()
                    } else {
                        let btn = Button::new("btn-scout-active-pack")
                            .primary()
                            .w_full()
                            .h(scaled_px(PRIMARY_CTA_HEIGHT, cx))
                            .icon(IconName::Radar)
                            .label(cta_label)
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.scout_active_pack(false, cx);
                                });
                            });
                        if let Some(tip) = scout_quota_tooltip {
                            btn.tooltip(tip).into_any_element()
                        } else {
                            btn.into_any_element()
                        }
                    }),
            )
    }
}
