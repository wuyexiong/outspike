use crate::dialogs::open_settings_dialog;
use crate::states::{GlobalStore, NavTarget, StoreEvent};
use crate::theme::{
    INSPECTOR_DEFAULT_WIDTH, OutspikePalette, SIDEBAR_DEFAULT_WIDTH, STATUSBAR_HEIGHT,
    TITLEBAR_HEIGHT, TOPBAR_CONTROL_HEIGHT, control_radius, fixed_height_input,
    format_proxy_chip_label, format_reset_countdown, format_with_commas, pill_radius, scaled_f32,
    scaled_px,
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
    notification::{Notification, NotificationType},
    resizable::{h_resizable, resizable_panel},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};
use outspike_core::{
    i18n::{Locale, PRIMARY_MOD},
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
    show_inspector: bool,
    _subscriptions: Vec<Subscription>,
}

impl WorkspaceView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let (initial_locale, show_sidebar, show_inspector) = {
            let store = store_entity.read(cx);
            (
                store.locale,
                !store.settings.window.left_sidebar_collapsed,
                store.settings.window.right_inspector_open,
            )
        };

        let quick_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(initial_locale.strings().search_placeholder)
                .clean_on_escape()
        });

        let sidebar_view = cx.new(|cx| SidebarView::new(window, cx));
        let radar_grid_view = cx.new(|cx| RadarGridView::new(window, cx));
        let creator_lab_view = cx.new(|cx| CreatorLabView::new(window, cx));
        let recent_lookups_view = cx.new(|cx| RecentLookupsView::new(window, cx));
        let swipe_library_view = cx.new(|cx| SwipeLibraryView::new(window, cx));
        let inspector_view = cx.new(|cx| InspectorView::new(window, cx));

        let mut subscriptions = Vec::with_capacity(3);

        // TI-BC-05: Follow OS Dark/Light appearance changes live when ThemePreference::System is active
        subscriptions.push(window.observe_window_appearance(|window, cx| {
            window.defer(cx, |window, cx| {
                GlobalStore::get(cx)
                    .update(cx, |store, cx| store.on_os_appearance_changed(window, cx));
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
                        state.set_placeholder(locale.strings().search_placeholder, window, cx);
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
                    let toast_msg: SharedString = match locale {
                        Locale::En => format!(
                            "Exported {} outliers ({}) to {} (Click to reveal)",
                            count,
                            format.label(),
                            path.display()
                        )
                        .into(),
                        Locale::ZhCn => {
                            let file_manager = if cfg!(target_os = "macos") {
                                "访达"
                            } else if cfg!(target_os = "windows") {
                                "资源管理器"
                            } else {
                                "文件管理器"
                            };
                            format!(
                                "已导出 {} 条黑马结果 ({}) 至 {}（点击在{}中定位）",
                                count,
                                format.label(),
                                path.display(),
                                file_manager,
                            )
                            .into()
                        }
                    };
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
                    let toast_msg: SharedString = match locale {
                        Locale::En => format!(
                            "Exported {video_count}-video Topic Compare Brief ({format_label}) to {} (Click to reveal)",
                            path.display()
                        )
                        .into(),
                        Locale::ZhCn => {
                            let file_manager = if cfg!(target_os = "macos") {
                                "访达"
                            } else if cfg!(target_os = "windows") {
                                "资源管理器"
                            } else {
                                "文件管理器"
                            };
                            format!(
                                "已导出 {video_count} 条视频横向对比简报 ({format_label}) 至 {}（点击在{file_manager}中定位）",
                                path.display()
                            )
                            .into()
                        }
                    };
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
                    let toast_msg: SharedString = match (video_count == &1, locale) {
                        (true, Locale::En) => format!(
                            "Exported Source Dossier ({format_label}) to {} (Click to reveal)",
                            path.display()
                        )
                        .into(),
                        (false, Locale::En) => format!(
                            "Exported {video_count}-video Cross-Source Dossier ({format_label}) to {} (Click to reveal)",
                            path.display()
                        )
                        .into(),
                        (is_single, Locale::ZhCn) => {
                            let file_manager = if cfg!(target_os = "macos") {
                                "访达"
                            } else if cfg!(target_os = "windows") {
                                "资源管理器"
                            } else {
                                "文件管理器"
                            };
                            if is_single {
                                format!(
                                    "已导出原始素材档案 ({format_label}) 至 {}（点击在{file_manager}中定位）",
                                    path.display()
                                )
                                .into()
                            } else {
                                format!(
                                    "已导出 {video_count} 条视频跨源原始素材档案 ({format_label}) 至 {}（点击在{file_manager}中定位）",
                                    path.display()
                                )
                                .into()
                            }
                        }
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
                    let toast_msg: SharedString = match locale {
                        Locale::En => format!(
                            "Exported {count} Swipe Library atoms ({format_label}) to {} (Click to reveal)",
                            path.display()
                        )
                        .into(),
                        Locale::ZhCn => {
                            let file_manager = if cfg!(target_os = "macos") {
                                "访达"
                            } else if cfg!(target_os = "windows") {
                                "资源管理器"
                            } else {
                                "文件管理器"
                            };
                            format!(
                                "已导出 {count} 条原子爆款元件 ({format_label}) 至 {}（点击在{file_manager}中定位）",
                                path.display()
                            )
                            .into()
                        }
                    };
                    let note = Notification::new()
                        .with_type(NotificationType::Success)
                        .message(toast_msg)
                        .on_click(move |_, _, cx| {
                            cx.reveal_path(&reveal_target);
                        });
                    window.push_notification(note, cx);
                }
                StoreEvent::OpenInspectorRequested => {
                    if !this.show_inspector {
                        this.show_inspector = true;
                        this.radar_grid_view.update(cx, |_, cx| cx.notify());
                        cx.notify();
                    }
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
                | StoreEvent::SettingsUpdated
                | StoreEvent::NavChanged(_) => {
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
            show_inspector,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_quick_search(&self, window: &mut Window, cx: &mut App) {
        self.quick_search.focus_handle(cx).focus(window, cx);
    }

    pub const fn is_inspector_open(&self) -> bool {
        self.show_inspector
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
        let insp = self.show_inspector;
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.persist_sidebar_and_inspector_visibility(sb, insp, cx);
        });
        self.radar_grid_view.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.show_inspector = !self.show_inspector;
        let sb = self.show_sidebar;
        let insp = self.show_inspector;
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.persist_sidebar_and_inspector_visibility(sb, insp, cx);
        });
        self.radar_grid_view.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn render_titlebar(
        &self,
        locale: Locale,
        pal: &OutspikePalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let (quota, proxy_uri, is_dark) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.quota.clone(),
                store.proxy_uri.clone(),
                store.theme_mode.is_dark(),
            )
        };

        let s = locale.strings();
        let quota_text = format!(
            "{} {} / {}",
            s.quota_prefix,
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
                                    .child(s.app_name),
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
                                        .tooltip(format!(
                                            "{} ({PRIMARY_MOD}+B)",
                                            locale.pick("Toggle Sidebar", "显示/隐藏左侧栏")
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
                                    .px(px(10.0))
                                    .label(locale.badge_label())
                                    .tooltip(format!(
                                        "{} ({PRIMARY_MOD}+L)",
                                        locale.pick("Switch Language", "切换中英文")
                                    ))
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx)
                                            .update(cx, crate::states::AppStore::toggle_locale);
                                    }),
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
                                    .tooltip(format!(
                                        "{} ({PRIMARY_MOD}+Shift+L)",
                                        locale.pick(
                                            "Toggle Dark / Light Theme",
                                            "切换深色 / 浅色主题",
                                        )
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
                                    .tooltip(format!(
                                        "{} ({PRIMARY_MOD}+,)",
                                        locale.pick("Preferences", "系统偏好设置")
                                    ))
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_settings_dialog(window, cx);
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-toggle-inspector")
                                    .outline()
                                    .size(ctrl_h)
                                    .selected(self.show_inspector)
                                    .icon(IconName::PanelRight)
                                    .tooltip(format!(
                                        "{} ({PRIMARY_MOD}+I)",
                                        locale.pick(
                                            "Toggle Teardown Inspector",
                                            "显示/隐藏右侧拆解工作台"
                                        )
                                    ))
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_inspector(cx);
                                    })),
                            ),
                    ),
            )
    }

    fn render_statusbar(locale: Locale, pal: &OutspikePalette, cx: &App) -> impl IntoElement {
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let store = cx.global::<GlobalStore>().read(cx);
        let s = locale.strings();

        let visible_cnt = store.visible_outliers.len();
        let channel_cnt = store.visible_channel_count;
        let from_cache = store.last_source_was_cache;
        let scanning = store.scanning;
        let progress = store.scan_progress_label.clone();
        let reset_label = format_reset_countdown(store.quota.seconds_until_reset);

        let left_status: SharedString = if scanning {
            if progress.is_empty() {
                s.status_scanning.into()
            } else {
                progress
            }
        } else {
            let cache_suffix = if from_cache {
                format!(" ({})", s.status_cache_hit_24h)
            } else {
                String::new()
            };
            match locale {
                Locale::En => format!(
                    "{} · Showing {visible_cnt} outliers across {channel_cnt} channels{cache_suffix}",
                    s.status_ready
                )
                .into(),
                Locale::ZhCn => format!(
                    "{} · 当前展示 {visible_cnt} 条黑马爆款，覆盖 {channel_cnt} 个低粉频道{cache_suffix}",
                    s.status_ready
                )
                .into(),
            }
        };

        let right_status = match locale {
            Locale::En => format!(
                "Paid-Ad Guard (<0.15% like/view) ON · Shorts Filter (<180s) ON · {} {reset_label}",
                s.quota_resets_in
            ),
            Locale::ZhCn => format!(
                "买量假爆款守卫 (<0.15% 赞播比) 开启 · Shorts 剔除 (<180s) 开启 · {} {reset_label}",
                s.quota_resets_in
            ),
        };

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
        let center_pane = match active_nav {
            NavTarget::CreatorLab(_) => self.creator_lab_view.clone().into_any_element(),
            NavTarget::RecentLookups => self.recent_lookups_view.clone().into_any_element(),
            NavTarget::SwipeLibrary => self.swipe_library_view.clone().into_any_element(),
            NavTarget::AllOutliers
            | NavTarget::SavedBookmarks
            | NavTarget::ChannelWatchlist
            | NavTarget::NichePack(_) => self.radar_grid_view.clone().into_any_element(),
        };

        v_flex()
            .id("outspike-workspace-root")
            .size_full()
            .bg(pal.bg_app)
            .text_color(pal.text)
            .child(self.render_titlebar(locale, &pal, window, cx))
            .child(
                div().flex_1().min_h_0().w_full().child(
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
                        // Center Workbench absorbs 100% of resized/toggled space (Radar Grid / Creator Lab / Recent Lookups)
                        .child(resizable_panel().child(center_pane))
                        .child(
                            resizable_panel()
                                .visible(self.show_inspector)
                                .size(INSPECTOR_DEFAULT_WIDTH)
                                .size_range(px(360.0)..px(580.0))
                                .fixed()
                                .flex_none()
                                .child(self.inspector_view.clone()),
                        ),
                ),
            )
            .child(Self::render_statusbar(locale, &pal, cx))
    }
}
