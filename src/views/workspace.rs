use crate::actions::ToggleLocale;
use crate::dialogs::open_settings_dialog;
use crate::states::{AppStore, GlobalStore, NavTarget, StoreEvent};
use crate::theme::{
    OutspikePalette, SIDEBAR_DEFAULT_WIDTH, STATUSBAR_HEIGHT, TITLEBAR_HEIGHT,
    TOPBAR_CONTROL_HEIGHT, control_radius, fixed_height_input, format_proxy_chip_label,
    format_reset_countdown, format_with_commas, pill_radius, scaled_f32, scaled_px,
};
use crate::views::{
    creator_lab::CreatorLabView, inspector::InspectorView, radar_grid::RadarGridView,
    recent_lookups::RecentLookupsView, sidebar::SidebarView, swipe_library::SwipeLibraryView,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Selectable as _, Sizable as _, StyledExt as _, Theme, TitleBar, WindowExt as _,
    button::Button,
    h_flex,
    input::{Input, InputEvent, InputState},
    kbd::Kbd,
    menu::{DropdownMenu as _, PopupMenuItem},
    notification::{Notification, NotificationType},
    resizable::{h_resizable, resizable_panel},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    KeystrokeEvent, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD, os_file_manager_name, tr},
    youtube_api::{QuickSearchTarget, parse_quick_search_target},
};

pub struct WorkspaceView {
    quick_search: Entity<InputState>,
    sidebar_view: Entity<SidebarView>,
    radar_grid_view: Entity<RadarGridView>,
    creator_lab_view: Entity<CreatorLabView>,
    recent_lookups_view: Entity<RecentLookupsView>,
    swipe_library_view: Entity<SwipeLibraryView>,
    inspector_view: Entity<InspectorView>,
    show_sidebar: bool,
    detail_open: bool,
    _subscriptions: Vec<Subscription>,
}

impl WorkspaceView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let (initial_locale, show_sidebar, detail_open) = {
            let store = store_entity.read(cx);
            (
                store.locale,
                !store.settings.window.left_sidebar_collapsed,
                store.is_video_detail_open(),
            )
        };

        let quick_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr::workspace::search_placeholder(
                    initial_locale,
                    PRIMARY_MOD,
                ))
                .clean_on_escape()
        });

        let sidebar_view = cx.new(|cx| SidebarView::new(window, cx));
        let radar_grid_view = cx.new(|cx| RadarGridView::new(window, cx));
        let creator_lab_view = cx.new(|cx| CreatorLabView::new(window, cx));
        let recent_lookups_view = cx.new(|cx| RecentLookupsView::new(window, cx));
        let swipe_library_view = cx.new(|cx| SwipeLibraryView::new(window, cx));
        let inspector_view = cx.new(|cx| InspectorView::new(window, cx));

        let mut subscriptions = Vec::with_capacity(4);

        // Focus-safe single-key shortcuts for Focused Video Detail Studio (`1..4`, `J`/`K`, `Esc`)
        subscriptions.push(
            cx.observe_keystrokes(|this, ev: &KeystrokeEvent, window, cx| {
                if ev.action.is_some() || window.has_active_dialog(cx) {
                    return;
                }
                let mods = ev.keystroke.modifiers;
                if mods.platform || mods.control || mods.alt {
                    return;
                }
                if this.has_focused_text_input(window, cx) {
                    return;
                }
                if !cx.global::<GlobalStore>().read(cx).is_video_detail_open() {
                    return;
                }
                let insp = this.inspector_view.clone();
                match ev.keystroke.key.as_str() {
                    "1" => {
                        insp.update(cx, |v, cx| {
                            v.switch_tab(crate::views::InspectorTab::Math, window, cx);
                        });
                    }
                    "2" => {
                        insp.update(cx, |v, cx| {
                            v.switch_tab(crate::views::InspectorTab::HotComments, window, cx);
                        });
                    }
                    "3" => {
                        insp.update(cx, |v, cx| {
                            v.switch_tab(crate::views::InspectorTab::Script, window, cx);
                        });
                    }
                    "4" => {
                        insp.update(cx, |v, cx| {
                            v.switch_tab(crate::views::InspectorTab::Prompt, window, cx);
                        });
                    }
                    "j" | "J" => {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.step_detail_video(1, cx);
                        });
                    }
                    "k" | "K" => {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.step_detail_video(-1, cx);
                        });
                    }
                    "escape" => {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.close_video_detail(cx);
                        });
                    }
                    _ => {}
                }
            }),
        );

        // TI-BC-05: Follow OS Dark/Light appearance changes live when ThemePreference::System is active
        subscriptions.push(window.observe_window_appearance(|window, cx| {
            window.defer(cx, |window, cx| {
                GlobalStore::get(cx)
                    .update(cx, |store, cx| store.on_os_appearance_changed(window, cx));
            });
        }));

        // Persist user window resizing across restarts (skipped automatically in isolated test workspaces)
        subscriptions.push(cx.observe_window_bounds(window, |_this, window, cx| {
            let sz = window.bounds().size;
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.record_window_bounds(f32::from(sz.width), f32::from(sz.height), cx);
            });
        }));

        subscriptions.push(cx.subscribe_in(
            &quick_search,
            window,
            |_this, state, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value();
                    let is_direct_target = matches!(
                        parse_quick_search_target(text.as_ref()),
                        Some(
                            QuickSearchTarget::VideoId(_)
                                | QuickSearchTarget::ChannelHandle(_)
                                | QuickSearchTarget::ChannelId(_)
                        )
                    );
                    if !is_direct_target {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.set_local_keyword_filter(text.as_ref(), cx);
                        });
                    }
                }
                InputEvent::PressEnter { .. } => {
                    let keyword = state.read(cx).value();
                    GlobalStore::get(cx).update(cx, |store, cx| {
                        store.scout_custom_keyword(keyword, cx);
                    });
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| match event {
                StoreEvent::LocaleChanged(locale) => {
                    this.quick_search.update(cx, |state, cx| {
                        state.set_placeholder(
                            tr::workspace::search_placeholder(*locale, PRIMARY_MOD),
                            window,
                            cx,
                        );
                    });
                    cx.notify();
                }
                StoreEvent::FiltersReset => {
                    this.quick_search.update(cx, |state, cx| {
                        if !state.value().is_empty() {
                            state.set_value(SharedString::default(), window, cx);
                        }
                    });
                    cx.notify();
                }
                StoreEvent::ExportCompleted {
                    path,
                    count,
                    format,
                } => {
                    let locale = cx.global::<GlobalStore>().read(cx).locale;
                    let reveal_target = path.clone();
                    let toast_msg: SharedString = tr::workspace::toast_outliers_exported(
                        locale,
                        count,
                        format.label(),
                        path.display(),
                        os_file_manager_name(locale),
                    )
                    .into();
                    let note = Notification::new()
                        .with_type(NotificationType::Success)
                        .message(toast_msg)
                        .on_click(move |_, _, cx| {
                            cx.reveal_path(&reveal_target);
                        });
                    window.push_notification(note, cx);
                }
                StoreEvent::CompareBriefExported {
                    path,
                    video_count,
                    format_label,
                } => {
                    let locale = cx.global::<GlobalStore>().read(cx).locale;
                    let reveal_target = path.clone();
                    let toast_msg: SharedString = tr::workspace::toast_compare_exported(
                        locale,
                        video_count,
                        format_label,
                        path.display(),
                        os_file_manager_name(locale),
                    )
                    .into();
                    let note = Notification::new()
                        .with_type(NotificationType::Success)
                        .message(toast_msg)
                        .on_click(move |_, _, cx| {
                            cx.reveal_path(&reveal_target);
                        });
                    window.push_notification(note, cx);
                }
                StoreEvent::SourceDossierExported {
                    path,
                    video_count,
                    format_label,
                } => {
                    let locale = cx.global::<GlobalStore>().read(cx).locale;
                    let reveal_target = path.clone();
                    let fm = os_file_manager_name(locale);
                    let toast_msg: SharedString = if *video_count == 1 {
                        tr::workspace::toast_dossier_single_exported(
                            locale,
                            format_label,
                            path.display(),
                            fm,
                        )
                        .into()
                    } else {
                        tr::workspace::toast_dossier_multi_exported(
                            locale,
                            video_count,
                            format_label,
                            path.display(),
                            fm,
                        )
                        .into()
                    };
                    let note = Notification::new()
                        .with_type(NotificationType::Success)
                        .message(toast_msg)
                        .on_click(move |_, _, cx| {
                            cx.reveal_path(&reveal_target);
                        });
                    window.push_notification(note, cx);
                }
                StoreEvent::SwipeAtomsExported {
                    path,
                    count,
                    format_label,
                } => {
                    let locale = cx.global::<GlobalStore>().read(cx).locale;
                    let reveal_target = path.clone();
                    let toast_msg: SharedString = tr::workspace::toast_swipes_exported(
                        locale,
                        count,
                        format_label,
                        path.display(),
                        os_file_manager_name(locale),
                    )
                    .into();
                    let note = Notification::new()
                        .with_type(NotificationType::Success)
                        .message(toast_msg)
                        .on_click(move |_, _, cx| {
                            cx.reveal_path(&reveal_target);
                        });
                    window.push_notification(note, cx);
                }
                StoreEvent::OpenInspectorRequested => {
                    this.detail_open = cx.global::<GlobalStore>().read(cx).is_video_detail_open();
                    cx.notify();
                }
                StoreEvent::NavChanged(nav) => {
                    this.detail_open = matches!(nav, NavTarget::VideoDetail(_));
                    cx.notify();
                }
                StoreEvent::Notify { kind, message } => {
                    window.push_notification((*kind, message.clone()), cx);
                }
                StoreEvent::QuotaUpdated(_)
                | StoreEvent::PacksUpdated
                | StoreEvent::OutliersUpdated
                | StoreEvent::CreatorLabUpdated
                | StoreEvent::RecentLookupsUpdated
                | StoreEvent::ScanStateChanged { .. }
                | StoreEvent::ThemeChanged(_)
                | StoreEvent::SettingsUpdated => {
                    cx.notify();
                }
                _ => {}
            },
        ));

        Self {
            quick_search,
            sidebar_view,
            radar_grid_view,
            creator_lab_view,
            recent_lookups_view,
            swipe_library_view,
            inspector_view,
            show_sidebar,
            detail_open,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_quick_search(&self, window: &mut Window, cx: &mut App) {
        self.quick_search.focus_handle(cx).focus(window, cx);
    }

    pub const fn is_inspector_open(&self) -> bool {
        self.detail_open
    }

    pub const fn sidebar_view(&self) -> &Entity<SidebarView> {
        &self.sidebar_view
    }

    pub const fn radar_grid_view(&self) -> &Entity<RadarGridView> {
        &self.radar_grid_view
    }

    pub const fn creator_lab_view(&self) -> &Entity<CreatorLabView> {
        &self.creator_lab_view
    }

    pub const fn recent_lookups_view(&self) -> &Entity<RecentLookupsView> {
        &self.recent_lookups_view
    }

    pub const fn swipe_library_view(&self) -> &Entity<SwipeLibraryView> {
        &self.swipe_library_view
    }

    pub const fn inspector_view(&self) -> &Entity<InspectorView> {
        &self.inspector_view
    }

    pub const fn quick_search_state(&self) -> &Entity<InputState> {
        &self.quick_search
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.show_sidebar = !self.show_sidebar;
        let sb = self.show_sidebar;
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.persist_sidebar_visibility(sb, cx);
        });
        self.radar_grid_view.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        let now_open = GlobalStore::get(cx).update(cx, |store, cx| {
            store.toggle_video_detail(cx);
            store.is_video_detail_open()
        });
        self.detail_open = now_open;
        cx.notify();
    }

    fn has_focused_text_input(&self, window: &Window, cx: &App) -> bool {
        self.quick_search.focus_handle(cx).is_focused(window)
            || self
                .inspector_view
                .read(cx)
                .has_focused_text_input(window, cx)
    }

    fn render_titlebar(
        &self,
        locale: Locale,
        pal: &OutspikePalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let (quota, proxy_uri, is_dark, follow_system_locale, alt_locale) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.quota.clone(),
                store.proxy_uri.clone(),
                store.theme_mode.is_dark(),
                store.settings.follow_system_locale,
                store.alternate_locale(),
            )
        };

        let quota_text = format!(
            "{} {} / {}",
            tr::workspace::quota_prefix(locale),
            format_with_commas(quota.used_units),
            format_with_commas(quota.daily_limit)
        );
        let (proxy_active, proxy_label) = format_proxy_chip_label(proxy_uri.as_ref(), locale);

        let left_pad = if cfg!(target_os = "macos") && !window.is_fullscreen() {
            px(78.0)
        } else {
            px(14.0)
        };
        let right_content_pad = if cfg!(target_os = "macos") {
            px(14.0)
        } else {
            px(8.0)
        };
        let shortcut_hint = format!("{PRIMARY_MOD}+K");
        let tb_h = scaled_px(TITLEBAR_HEIGHT, cx);
        let ctrl_h = scaled_px(TOPBAR_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_badge = pill_radius(4.0, cx);
        let r_logo = pill_radius(5.0, cx);

        TitleBar::new()
            .h(tb_h)
            .pl(left_pad)
            .pr(px(0.0))
            .bg(pal.bg_sidebar)
            .border_color(pal.border)
            .text_color(pal.text)
            .child(
                h_flex()
                    .id("outspike-titlebar")
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .pr(right_content_pad)
                    .child(
                        // Left: Geometric Brand Mark + OUTSPIKE + 120Hz Tag (draggable) + Sidebar Toggle (.occlude())
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .size(scaled_px(px(20.0), cx))
                                    .rounded(r_logo)
                                    .bg(pal.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Target)
                                            .size(px(13.0))
                                            .text_color(pal.accent_fg),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(13.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(tr::common::app_name(locale)),
                            )
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(r_badge)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(10.0, cx))
                                    .text_color(pal.text_muted)
                                    .child("GPUI 120Hz"),
                            )
                            .child(
                                div().occlude().child(
                                    Button::new("btn-toggle-sidebar")
                                        .outline()
                                        .size(ctrl_h)
                                        .selected(self.show_sidebar)
                                        .icon(IconName::PanelLeft)
                                        .tooltip(tr::workspace::tooltip_toggle_sidebar(
                                            locale,
                                            PRIMARY_MOD,
                                        ))
                                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                                            window.prevent_default();
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_sidebar(cx);
                                        })),
                                ),
                            ),
                    )
                    .child(
                        // Center: centered elastic search slot (full 396px at 1440px, gracefully
                        // shrinks down to >=180px at 1120px; surrounding space remains non-occluded
                        // so TitleBar drag & double-click work seamlessly on Windows/macOS/Linux).
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .id("topbar-quick-search-box")
                                    .w_full()
                                    .max_w(px(396.0))
                                    .min_w(px(180.0))
                                    .h(ctrl_h)
                                    .occlude()
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this.quick_search.focus_handle(cx).is_focused(window) {
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.quick_search)
                                            .id("topbar-quick-search")
                                            .cleanable(true)
                                            .prefix(Icon::new(IconName::Search).size(px(14.0)))
                                            .suffix(Kbd::label(shortcut_hint).outline()),
                                        ctrl_h,
                                    )),
                            ),
                    )
                    .child(
                        // Right: Quota Capsule + Proxy Capsule + EN/中文 + Theme + Settings + Inspector
                        // .occlude() blocks TitleBar's underlying Drag hitbox on Windows (WIN-BC-03).
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .occlude()
                            .child(
                                h_flex()
                                    .id("chip-quota-status")
                                    .h(ctrl_h)
                                    .items_center()
                                    .gap_1p5()
                                    .px(px(10.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.bg_panel)
                                    .border_1()
                                    .border_color(pal.border)
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(11.5, cx))
                                    .font_semibold()
                                    .text_color(pal.text_sec)
                                    .child(
                                        Icon::new(IconName::Zap)
                                            .size(px(13.5))
                                            .text_color(pal.accent),
                                    )
                                    .child(quota_text),
                            )
                            .child(
                                h_flex()
                                    .id("chip-proxy-status")
                                    .h(ctrl_h)
                                    .items_center()
                                    .gap_1p5()
                                    .px(px(10.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.bg_panel)
                                    .border_1()
                                    .border_color(pal.border)
                                    .cursor_pointer()
                                    .hover(|el| el.border_color(pal.text_sec))
                                    .font_family(mono_font)
                                    .text_size(scaled_f32(11.5, cx))
                                    .font_semibold()
                                    .text_color(pal.text_sec)
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_settings_dialog(window, cx);
                                        }
                                    })
                                    .child(div().size(px(6.5)).rounded(px(99.0)).bg(
                                        if proxy_active {
                                            pal.status_ok
                                        } else {
                                            pal.text_muted
                                        },
                                    ))
                                    .child(proxy_label),
                            )
                            .child(
                                Button::new("btn-toggle-locale")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .icon(IconName::Languages)
                                    .label(locale.short_badge())
                                    .tooltip(tr::workspace::tooltip_switch_language(
                                        locale,
                                        alt_locale.native_name(),
                                        PRIMARY_MOD,
                                    ))
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .dropdown_menu_with_anchor(
                                        gpui_kit::Anchor::TopRight,
                                        move |mut menu, _window, _cx| {
                                            let sys_loc = crate::detect_system_locale();
                                            menu = menu
                                                .item(
                                                    PopupMenuItem::new(
                                                        tr::common::follow_system_resolved(
                                                            locale,
                                                            sys_loc.native_name(),
                                                        ),
                                                    )
                                                    .checked(follow_system_locale)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            AppStore::set_follow_system_locale,
                                                        );
                                                    }),
                                                )
                                                .separator();
                                            for candidate in Locale::ALL {
                                                let is_active =
                                                    !follow_system_locale && candidate == locale;
                                                menu = menu.item(
                                                    PopupMenuItem::new(candidate.native_name())
                                                        .checked(is_active)
                                                        .on_click(move |_, _, cx| {
                                                            GlobalStore::get(cx).update(
                                                                cx,
                                                                |store, cx| {
                                                                    store.set_locale(candidate, cx);
                                                                },
                                                            );
                                                        }),
                                                );
                                            }
                                            menu.separator().item(
                                                PopupMenuItem::new(
                                                    tr::workspace::menu_quick_toggle_pair(
                                                        locale,
                                                        alt_locale.native_name(),
                                                    ),
                                                )
                                                .action(Box::new(ToggleLocale))
                                                .on_click(|_, _, cx| {
                                                    GlobalStore::get(cx)
                                                        .update(cx, AppStore::toggle_locale);
                                                }),
                                            )
                                        },
                                    ),
                            )
                            .child(
                                Button::new("btn-toggle-theme")
                                    .outline()
                                    .size(ctrl_h)
                                    .icon(if is_dark {
                                        IconName::Moon
                                    } else {
                                        IconName::Sun
                                    })
                                    .tooltip(tr::workspace::tooltip_toggle_theme(
                                        locale,
                                        PRIMARY_MOD,
                                    ))
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx)
                                            .update(cx, crate::states::AppStore::toggle_theme);
                                    }),
                            )
                            .child(
                                Button::new("btn-open-settings")
                                    .outline()
                                    .size(ctrl_h)
                                    .icon(IconName::Settings)
                                    .tooltip(tr::workspace::tooltip_preferences(
                                        locale,
                                        PRIMARY_MOD,
                                    ))
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_settings_dialog(window, cx);
                                        }
                                    }),
                            ),
                    ),
            )
    }

    fn render_statusbar(locale: Locale, pal: &OutspikePalette, cx: &App) -> impl IntoElement {
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let store = cx.global::<GlobalStore>().read(cx);

        let visible_cnt = store.visible_outliers.len();
        let channel_cnt = store.visible_channel_count;
        let from_cache = store.last_source_was_cache;
        let scanning = store.scanning;
        let progress = store.scan_progress_label.clone();
        let reset_label = format_reset_countdown(store.quota.seconds_until_reset);

        let left_status: SharedString = if scanning {
            if progress.is_empty() {
                tr::workspace::status_scanning(locale).into()
            } else {
                progress
            }
        } else if from_cache {
            tr::workspace::status_ready_summary_cached(locale, visible_cnt, channel_cnt).into()
        } else {
            tr::workspace::status_ready_summary(locale, visible_cnt, channel_cnt).into()
        };

        let right_status = tr::workspace::status_guards_and_reset(locale, reset_label);

        h_flex()
            .id("outspike-statusbar")
            .w_full()
            .h(scaled_px(STATUSBAR_HEIGHT, cx))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px(px(14.0))
            .bg(pal.bg_sidebar)
            .border_t_1()
            .border_color(pal.border)
            .font_family(mono_font)
            .text_size(scaled_f32(11.0, cx))
            .text_color(pal.text_muted)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .when(scanning, |el| el.child(Spinner::new().xsmall()))
                    .when(!scanning, |el| {
                        el.child(div().size(px(6.0)).rounded(px(99.0)).bg(pal.status_ok))
                    })
                    .child(div().truncate().child(left_status)),
            )
            .child(div().flex_shrink_0().child(right_status))
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let (locale, active_nav) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (store.locale, store.active_nav.clone())
        };
        let is_detail_open = matches!(active_nav, NavTarget::VideoDetail(_));
        self.detail_open = is_detail_open;

        let main_body = if is_detail_open {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.inspector_view.clone())
                .into_any_element()
        } else {
            let center_pane = match active_nav {
                NavTarget::CreatorLab(_) => self.creator_lab_view.clone().into_any_element(),
                NavTarget::RecentLookups => self.recent_lookups_view.clone().into_any_element(),
                NavTarget::SwipeLibrary => self.swipe_library_view.clone().into_any_element(),
                NavTarget::OutlierScout
                | NavTarget::FreshBreakouts
                | NavTarget::SavedBookmarks
                | NavTarget::ChannelWatchlist
                | NavTarget::VideoDetail(_) => self.radar_grid_view.clone().into_any_element(),
            };

            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    h_resizable("outspike-main-split")
                        .child(
                            resizable_panel()
                                .visible(self.show_sidebar)
                                .size(SIDEBAR_DEFAULT_WIDTH)
                                .size_range(px(196.0)..px(320.0))
                                // BC-08: fixed + flex_none prevents sibling panels from ballooning when one side hides
                                .fixed()
                                .flex_none()
                                .child(self.sidebar_view.clone()),
                        )
                        // Center Workbench absorbs 100% of discovery space (no narrow right drawer)
                        .child(resizable_panel().child(center_pane)),
                )
                .into_any_element()
        };

        v_flex()
            .id("outspike-workspace-root")
            .size_full()
            .bg(pal.bg_app)
            .text_color(pal.text)
            .child(self.render_titlebar(locale, &pal, window, cx))
            .child(main_body)
            .child(Self::render_statusbar(locale, &pal, cx))
    }
}
