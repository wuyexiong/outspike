extern crate gpui_kit as gpui;

pub use outspike_core as core;
pub use outspike_storage as storage;

pub mod actions;
pub mod assets;
pub mod components;
pub mod dialogs;
pub mod image_cache;
pub mod platform;
pub mod states;
pub mod theme;
pub mod views;

#[cfg(test)]
mod bootstrap_tests;

pub use theme::{STATUSBAR_HEIGHT, TITLEBAR_HEIGHT};

use dialogs::{open_pack_editor_dialog, open_settings_dialog};
use gpui_kit::component::{WindowExt as _, notification::NotificationType};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, SharedString, TaskExt as _, TitlebarOptions,
    WeakEntity, WindowBounds, WindowDecorations, WindowOptions, point, px, size,
};
use outspike_core::i18n::Locale;
use outspike_storage::{paths::AppPaths, settings::load_settings};
use states::{AppStore, GlobalStore};
use std::{cell::RefCell, rc::Rc};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt as _, util::SubscriberInitExt as _};
use views::WorkspaceView;

type WorkspaceHandleSlot = Rc<RefCell<Option<(AnyWindowHandle, WeakEntity<WorkspaceView>)>>>;

/// Detects system locale onto one of Outspike's 5 shipped UI languages (defaults to `Locale::En`).
pub fn detect_system_locale() -> Locale {
    sys_locale::get_locale().map_or(Locale::En, |code| Locale::from_code(&code))
}

/// Synchronizes Outspike's lock-free `ACTIVE_UI_LOCALE`, `gpui-component`'s widget locale, and
/// native OS application menus in one atomic step.
pub fn sync_runtime_ui_locale(locale: Locale, cx: &mut App) {
    outspike_core::i18n::set_active_ui_locale(locale);
    gpui_kit::component::set_locale(locale.gpui_code());
    cx.set_menus(actions::build_app_menus(locale));
}

/// Returns Outspike's canonical application bundle identifier.
pub fn app_identifier() -> SharedString {
    SharedString::new_static(outspike_storage::paths::APP_IDENTIFIER)
}

fn install_panic_log_hook() {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info.location().map_or_else(
            || "unknown".to_owned(),
            |loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
        );
        let payload = panic_info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| {
                panic_info
                    .payload()
                    .downcast_ref::<String>()
                    .map(String::as_str)
            })
            .unwrap_or("<non-string panic payload>");
        tracing::error!(location = %location, message = %payload, "Outspike fatal panic");
        prev_hook(panic_info);
    }));
}

fn init_logging() -> tracing_appender::non_blocking::WorkerGuard {
    let paths = AppPaths::resolve();
    let logs_dir = paths.logs_dir();
    let _ = std::fs::create_dir_all(&logs_dir);

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("outspike=info,outspike_core=info,warn"));

    let file_appender = tracing_appender::rolling::daily(logs_dir, "outspike.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let file_layer = fmt::layer().with_ansi(false).with_writer(non_blocking);
    let stderr_layer = fmt::layer().with_target(false);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init();

    install_panic_log_hook();
    guard
}

fn bind_workspace_global_actions_with_slot(slot: &WorkspaceHandleSlot, cx: &mut App) {
    let resolve_target = |slot: &WorkspaceHandleSlot, cx: &App| {
        slot.borrow()
            .clone()
            .or_else(|| cx.active_window().map(|w| (w, WeakEntity::new_invalid())))
    };

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::QuickSearch, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, weak_ws)) = resolve_target(&s_inner, cx) {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        if !window.has_active_dialog(cx)
                            && let Some(view) = weak_ws.upgrade()
                        {
                            view.update(cx, |ws, cx| ws.focus_quick_search(window, cx));
                        }
                    });
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::OpenSettings, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, _)) = resolve_target(&s_inner, cx) {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        if !window.has_active_dialog(cx) {
                            open_settings_dialog(window, cx);
                        }
                    });
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::RefreshRadar, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if cx.windows().is_empty() {
                    return;
                }
                let blocked_by_dialog = resolve_target(&s_inner, cx)
                    .and_then(|(win_handle, _)| {
                        win_handle
                            .update(cx, |_, window, cx| window.has_active_dialog(cx))
                            .ok()
                    })
                    .unwrap_or(false);
                if !blocked_by_dialog {
                    GlobalStore::get(cx).update(cx, |store, cx| store.scout_active_pack(true, cx));
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::ToggleSidebar, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, weak_ws)) = resolve_target(&s_inner, cx) {
                    let blocked_by_dialog = win_handle
                        .update(cx, |_, window, cx| window.has_active_dialog(cx))
                        .unwrap_or(false);
                    if !blocked_by_dialog && let Some(view) = weak_ws.upgrade() {
                        view.update(cx, WorkspaceView::toggle_sidebar);
                    }
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::ToggleInspector, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, weak_ws)) = resolve_target(&s_inner, cx) {
                    let blocked_by_dialog = win_handle
                        .update(cx, |_, window, cx| window.has_active_dialog(cx))
                        .unwrap_or(false);
                    if !blocked_by_dialog && let Some(view) = weak_ws.upgrade() {
                        view.update(cx, WorkspaceView::toggle_inspector);
                    }
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::CloseVideoDetail, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, weak_ws)) = resolve_target(&s_inner, cx) {
                    let blocked_by_dialog = win_handle
                        .update(cx, |_, window, cx| window.has_active_dialog(cx))
                        .unwrap_or(false);
                    if !blocked_by_dialog {
                        let closed = GlobalStore::get(cx).update(cx, AppStore::close_video_detail);
                        if closed && let Some(view) = weak_ws.upgrade() {
                            view.update(cx, |_, cx| cx.notify());
                        }
                    }
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::ToggleLocale, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if cx.windows().is_empty() {
                    return;
                }
                let blocked_by_dialog = resolve_target(&s_inner, cx)
                    .and_then(|(win_handle, _)| {
                        win_handle
                            .update(cx, |_, window, cx| window.has_active_dialog(cx))
                            .ok()
                    })
                    .unwrap_or(false);
                if !blocked_by_dialog {
                    GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::ToggleTheme, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if cx.windows().is_empty() {
                    return;
                }
                let blocked_by_dialog = resolve_target(&s_inner, cx)
                    .and_then(|(win_handle, _)| {
                        win_handle
                            .update(cx, |_, window, cx| window.has_active_dialog(cx))
                            .ok()
                    })
                    .unwrap_or(false);
                if !blocked_by_dialog {
                    GlobalStore::get(cx).update(cx, AppStore::toggle_theme);
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::NewNichePack, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, _)) = resolve_target(&s_inner, cx) {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        if !window.has_active_dialog(cx) {
                            open_pack_editor_dialog(None, window, cx);
                        }
                    });
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::ExportJson, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if cx.windows().is_empty() {
                    return;
                }
                let blocked_by_dialog = resolve_target(&s_inner, cx)
                    .and_then(|(win_handle, _)| {
                        win_handle
                            .update(cx, |_, window, cx| window.has_active_dialog(cx))
                            .ok()
                    })
                    .unwrap_or(false);
                if !blocked_by_dialog {
                    GlobalStore::get(cx).update(cx, |store, cx| {
                        store
                            .export_visible_outliers(outspike_core::export::ExportFormat::Json, cx);
                    });
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::ExportCsv, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if cx.windows().is_empty() {
                    return;
                }
                let blocked_by_dialog = resolve_target(&s_inner, cx)
                    .and_then(|(win_handle, _)| {
                        win_handle
                            .update(cx, |_, window, cx| window.has_active_dialog(cx))
                            .ok()
                    })
                    .unwrap_or(false);
                if !blocked_by_dialog {
                    GlobalStore::get(cx).update(cx, |store, cx| {
                        store.export_visible_outliers(outspike_core::export::ExportFormat::Csv, cx);
                    });
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::AboutOutspike, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, _)) = resolve_target(&s_inner, cx) {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        let locale = cx.global::<GlobalStore>().read(cx).locale;
                        let note = outspike_core::i18n::tr::workspace::toast_about(
                            locale,
                            env!("CARGO_PKG_VERSION"),
                        );
                        window.push_notification((NotificationType::Info, note), cx);
                    });
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::OpenLogsFolder, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, _)) = resolve_target(&s_inner, cx) {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        let (paths, locale) = {
                            let s_read = cx.global::<GlobalStore>().read(cx);
                            (s_read.paths.clone(), s_read.locale)
                        };
                        let logs_dir = paths.logs_dir();
                        let _ = std::fs::create_dir_all(&logs_dir);
                        if !paths.is_isolated {
                            cx.open_with_system(&logs_dir);
                        }
                        window.push_notification(
                            (
                                NotificationType::Info,
                                outspike_core::i18n::tr::workspace::toast_logs_folder(
                                    locale,
                                    logs_dir.display(),
                                ),
                            ),
                            cx,
                        );
                    });
                }
            });
        });
    }

    {
        let s = Rc::clone(slot);
        cx.on_action(move |_: &actions::CloseWindow, cx: &mut App| {
            let s_inner = Rc::clone(&s);
            cx.defer(move |cx| {
                if let Some((win_handle, _)) = resolve_target(&s_inner, cx) {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        if !window.has_active_dialog(cx) {
                            window.remove_window();
                        }
                    });
                }
            });
        });
    }
}

/// Binds Outspike's global keyboard shortcuts and menu actions to an explicit `WorkspaceView`.
///
/// Note: GPUI dispatches keybindings, native menu commands, and `window.dispatch_action(...)`
/// while holding the active `Window` lease (`cx.windows[id]` is temporarily `None`).
/// Any handler that calls `win_handle.update(cx, ...)` MUST schedule via `cx.defer(...)`
/// so `App::flush_effects()` runs it immediately after the outer window lease returns.
pub fn bind_workspace_global_actions(
    win_handle: AnyWindowHandle,
    weak_ws: WeakEntity<WorkspaceView>,
    cx: &mut App,
) {
    let slot: WorkspaceHandleSlot = Rc::new(RefCell::new(Some((win_handle, weak_ws))));
    bind_workspace_global_actions_with_slot(&slot, cx);
}

fn open_main_workspace_window(slot: &WorkspaceHandleSlot, cx: &mut App) {
    let (settings_for_win, is_isolated_for_win) = {
        let store = cx.global::<GlobalStore>().read(cx);
        (store.settings.clone(), store.paths.is_isolated)
    };
    let win_geom = settings_for_win.window.clone().sanitized();
    let mut win_size = size(px(win_geom.width), px(win_geom.height));
    if let Some(display) = cx.primary_display() {
        let ds = display.bounds().size;
        win_size.width = win_size.width.min(ds.width * 0.92).max(px(1120.0));
        win_size.height = win_size.height.min(ds.height * 0.88).max(px(640.0));
    }
    let bounds = Bounds::centered(None, win_size, cx);

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(1120.0), px(640.0))),
        app_id: Some("outspike".to_owned()),
        window_decorations: if cfg!(any(target_os = "linux", target_os = "freebsd")) {
            Some(WindowDecorations::Client)
        } else {
            None
        },
        titlebar: Some(TitlebarOptions {
            title: Some("Outspike".into()),
            appears_transparent: true,
            // Centers macOS traffic lights vertically inside Outspike's 46px TitleBar
            traffic_light_position: Some(point(px(14.0), px(14.0))),
        }),
        app_owns_titlebar_drag: true,
        // macOS only: start hidden and reveal on first painted frame to eliminate white flash (`BC-03`)
        show: cfg!(not(target_os = "macos")),
        ..Default::default()
    };

    cx.activate(true);

    // CRITICAL BC-03 CONTRACT: open_window returns Task<Result<...>>; MUST detach_and_log_err(cx).
    let slot_for_win = Rc::clone(slot);
    gpui_kit::open_window(options, cx, move |window, cx| {
        // Phase B (TI-BC-02): Apply full two-track theme, font scale, and radius with real Window
        let resolved_mode =
            theme::apply_from_settings(&settings_for_win, is_isolated_for_win, Some(window), cx);
        GlobalStore::get(cx).update(cx, |store, _| {
            store.theme_mode = resolved_mode;
        });

        #[cfg(target_os = "macos")]
        window.on_next_frame(|window, _cx| window.activate_window());

        // Smoke check gate: cleanly quit run loop once first GPU frame paints
        if platform::os::is_smoke_test() {
            window.on_next_frame(|_window, cx| {
                tracing::info!("OUTSPIKE_SMOKE_OK");
                println!("OUTSPIKE_SMOKE_OK");
                if let Ok(marker) = std::env::var("OUTSPIKE_SMOKE_MARKER_FILE")
                    && !marker.trim().is_empty()
                {
                    let marker_path = std::path::Path::new(&marker);
                    if let Some(parent) = marker_path.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(marker_path, "OUTSPIKE_SMOKE_OK\n");
                }
                cx.quit();
            });
        }

        let workspace = cx.new(|cx| WorkspaceView::new(window, cx));
        *slot_for_win.borrow_mut() = Some((window.window_handle(), workspace.downgrade()));
        workspace
    })
    .detach_and_log_err(cx);
}

/// Launches the Outspike native desktop application (`GPUI Kit 1.0.0` / `gpui 0.3.0`).
pub fn run() {
    let _log_guard = init_logging();
    let paths = AppPaths::resolve();
    let has_persisted_settings = paths.settings_file_path().exists();
    let mut settings = load_settings().unwrap_or_default();
    if !has_persisted_settings {
        settings.follow_system_locale = true;
        settings.locale = detect_system_locale();
    } else if settings.follow_system_locale {
        settings.locale = detect_system_locale();
    }

    let workspace_slot: WorkspaceHandleSlot = Rc::new(RefCell::new(None));
    let reopen_slot = Rc::clone(&workspace_slot);

    let app = gpui_kit::application().with_assets(assets::AppAssets);
    app.on_reopen(move |cx: &mut App| {
        if cx.windows().is_empty() {
            open_main_workspace_window(&reopen_slot, cx);
        }
    });
    app.run(move |cx: &mut App| {
        // 1. MUST initialize gpui-kit layers before touching Theme, Input, or Windows
        gpui_kit::init(cx);

        // 2. Phase A (TI-BC-02): Register built-in + user themes and sync early OS appearance & Dock icon.
        theme::register_builtin_themes(&paths, cx);
        platform::os::set_app_appearance(settings.theme, paths.is_isolated, cx);
        let _ = platform::app_icon::restore_on_startup(settings.app_icon, paths.is_isolated);

        // 3. Initialize single-source-of-truth GlobalStore (spawns non-blocking SQLite/thumb hydration)
        let initial_locale = settings.locale;
        let store_entity =
            cx.new(|cx| AppStore::new_with_paths(settings.clone(), paths.clone(), cx));
        cx.set_global(GlobalStore::new(store_entity));

        // 4. Register global shortcuts, localized native menus, and cross-platform lifecycle actions once
        actions::register_keybindings(cx);
        sync_runtime_ui_locale(initial_locale, cx);
        bind_workspace_global_actions_with_slot(&workspace_slot, cx);
        cx.on_action(|_: &actions::Quit, cx: &mut App| cx.quit());
        #[cfg(target_os = "macos")]
        {
            cx.on_action(|_: &actions::Hide, cx: &mut App| cx.hide());
            cx.on_action(|_: &actions::HideOthers, cx: &mut App| cx.hide_other_apps());
            cx.on_action(|_: &actions::ShowAll, cx: &mut App| cx.unhide_other_apps());
        }
        #[cfg(not(target_os = "macos"))]
        {
            cx.on_window_closed(|cx, _win_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        }

        // 5. Open primary workspace window
        open_main_workspace_window(&workspace_slot, cx);
    });
}
