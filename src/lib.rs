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

pub use theme::{STATUSBAR_HEIGHT, TITLEBAR_HEIGHT};

use dialogs::{open_pack_editor_dialog, open_settings_dialog};
use gpui_kit::component::{WindowExt as _, notification::NotificationType};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, SharedString, TaskExt as _, WeakEntity,
    WindowBounds, WindowOptions, px, size,
};
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use gpui_kit::{TitlebarOptions, point};
use outspike_core::i18n::Locale;
use outspike_storage::{paths::AppPaths, settings::load_settings};
use states::{AppStore, GlobalStore};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt as _, util::SubscriberInitExt as _};
use views::WorkspaceView;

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

    guard
}

/// Binds Outspike's global keyboard shortcuts and menu actions to `WorkspaceView`.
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
    {
        let ws = weak_ws.clone();
        cx.on_action(move |_: &actions::QuickSearch, cx: &mut App| {
            let ws_inner = ws.clone();
            cx.defer(move |cx| {
                let _ = win_handle.update(cx, |_, window, cx| {
                    if let Some(view) = ws_inner.upgrade() {
                        view.update(cx, |ws, cx| ws.focus_quick_search(window, cx));
                    }
                });
            });
        });
    }

    cx.on_action(move |_: &actions::OpenSettings, cx: &mut App| {
        cx.defer(move |cx| {
            let _ = win_handle.update(cx, |_, window, cx| {
                if !window.has_active_dialog(cx) {
                    open_settings_dialog(window, cx);
                }
            });
        });
    });

    cx.on_action(|_: &actions::RefreshRadar, cx: &mut App| {
        GlobalStore::get(cx).update(cx, |store, cx| store.scout_active_pack(true, cx));
    });

    {
        let ws = weak_ws.clone();
        cx.on_action(move |_: &actions::ToggleSidebar, cx: &mut App| {
            if let Some(view) = ws.upgrade() {
                view.update(cx, WorkspaceView::toggle_sidebar);
            }
        });
    }

    {
        let ws = weak_ws.clone();
        cx.on_action(move |_: &actions::ToggleInspector, cx: &mut App| {
            let ws_inner = ws.clone();
            cx.defer(move |cx| {
                let blocked_by_dialog = win_handle
                    .update(cx, |_, window, cx| window.has_active_dialog(cx))
                    .unwrap_or(false);
                if !blocked_by_dialog && let Some(view) = ws_inner.upgrade() {
                    view.update(cx, WorkspaceView::toggle_inspector);
                }
            });
        });
    }

    {
        let ws = weak_ws;
        cx.on_action(move |_: &actions::CloseVideoDetail, cx: &mut App| {
            let ws_inner = ws.clone();
            cx.defer(move |cx| {
                let blocked_by_dialog = win_handle
                    .update(cx, |_, window, cx| window.has_active_dialog(cx))
                    .unwrap_or(false);
                if !blocked_by_dialog {
                    let closed = GlobalStore::get(cx).update(cx, AppStore::close_video_detail);
                    if closed && let Some(view) = ws_inner.upgrade() {
                        view.update(cx, |_, cx| cx.notify());
                    }
                }
            });
        });
    }

    cx.on_action(move |_: &actions::ToggleLocale, cx: &mut App| {
        cx.defer(move |cx| {
            let blocked_by_dialog = win_handle
                .update(cx, |_, window, cx| window.has_active_dialog(cx))
                .unwrap_or(false);
            if !blocked_by_dialog {
                GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
            }
        });
    });

    cx.on_action(move |_: &actions::ToggleTheme, cx: &mut App| {
        cx.defer(move |cx| {
            let blocked_by_dialog = win_handle
                .update(cx, |_, window, cx| window.has_active_dialog(cx))
                .unwrap_or(false);
            if !blocked_by_dialog {
                GlobalStore::get(cx).update(cx, AppStore::toggle_theme);
            }
        });
    });

    cx.on_action(move |_: &actions::NewNichePack, cx: &mut App| {
        cx.defer(move |cx| {
            let _ = win_handle.update(cx, |_, window, cx| {
                if !window.has_active_dialog(cx) {
                    open_pack_editor_dialog(None, window, cx);
                }
            });
        });
    });

    cx.on_action(move |_: &actions::ExportJson, cx: &mut App| {
        cx.defer(move |cx| {
            let blocked_by_dialog = win_handle
                .update(cx, |_, window, cx| window.has_active_dialog(cx))
                .unwrap_or(false);
            if !blocked_by_dialog {
                GlobalStore::get(cx).update(cx, |store, cx| {
                    store.export_visible_outliers(outspike_core::export::ExportFormat::Json, cx);
                });
            }
        });
    });

    cx.on_action(move |_: &actions::ExportCsv, cx: &mut App| {
        cx.defer(move |cx| {
            let blocked_by_dialog = win_handle
                .update(cx, |_, window, cx| window.has_active_dialog(cx))
                .unwrap_or(false);
            if !blocked_by_dialog {
                GlobalStore::get(cx).update(cx, |store, cx| {
                    store.export_visible_outliers(outspike_core::export::ExportFormat::Csv, cx);
                });
            }
        });
    });

    cx.on_action(move |_: &actions::AboutOutspike, cx: &mut App| {
        cx.defer(move |cx| {
            let _ = win_handle.update(cx, |_, window, cx| {
                let locale = cx.global::<GlobalStore>().read(cx).locale;
                let note = outspike_core::i18n::tr::workspace::toast_about(
                    locale,
                    env!("CARGO_PKG_VERSION"),
                );
                window.push_notification((NotificationType::Info, note), cx);
            });
        });
    });

    cx.on_action(move |_: &actions::OpenLogsFolder, cx: &mut App| {
        cx.defer(move |cx| {
            let _ = win_handle.update(cx, |_, window, cx| {
                let (paths, locale) = {
                    let s = cx.global::<GlobalStore>().read(cx);
                    (s.paths.clone(), s.locale)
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
        });
    });

    cx.on_action(move |_: &actions::CloseWindow, cx: &mut App| {
        cx.defer(move |cx| {
            let _ = win_handle.update(cx, |_, window, _cx| {
                window.remove_window();
            });
        });
    });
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

    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx: &mut App| {
            // 1. MUST initialize gpui-kit layers before touching Theme, Input, or Windows
            gpui_kit::init(cx);

            // 2. Phase A (TI-BC-02): Register built-in + user themes and sync early OS appearance & Dock icon.
            //    Final `theme::apply_from_settings` runs inside `open_window` after `flush_effects()` drains
            //    gpui-component's internal `observe_global::<ThemeRegistry>`.
            theme::register_builtin_themes(&paths, cx);
            platform::os::set_app_appearance(settings.theme, paths.is_isolated, cx);
            let _ = platform::app_icon::restore_on_startup(settings.app_icon, paths.is_isolated);

            // 3. Initialize single-source-of-truth GlobalStore (spawns non-blocking SQLite/thumb hydration)
            let initial_win_geom = settings.window.clone().sanitized();
            let initial_locale = settings.locale;
            let store_entity =
                cx.new(|cx| AppStore::new_with_paths(settings.clone(), paths.clone(), cx));
            cx.set_global(GlobalStore::new(store_entity));

            // 4. Register global shortcuts, localized native menus (including Edit -> Paste), and app lifecycle actions
            actions::register_keybindings(cx);
            sync_runtime_ui_locale(initial_locale, cx);
            cx.on_action(|_: &actions::Quit, cx: &mut App| cx.quit());
            #[cfg(target_os = "macos")]
            {
                cx.on_action(|_: &actions::Hide, cx: &mut App| cx.hide());
                cx.on_action(|_: &actions::HideOthers, cx: &mut App| cx.hide_other_apps());
                cx.on_action(|_: &actions::ShowAll, cx: &mut App| cx.unhide_other_apps());
            }

            // 5. Build 1440x900 centered window options (min 1120x640) with native immersive titlebar
            let mut win_size = size(px(initial_win_geom.width), px(initial_win_geom.height));
            if let Some(display) = cx.primary_display() {
                let ds = display.bounds().size;
                win_size.width = win_size.width.min(ds.width * 0.92).max(px(1120.0));
                win_size.height = win_size.height.min(ds.height * 0.88).max(px(640.0));
            }
            let bounds = Bounds::centered(None, win_size, cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1120.0), px(640.0))),
                #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
                titlebar: Some(TitlebarOptions {
                    title: Some("Outspike".into()),
                    appears_transparent: true,
                    // Centers macOS traffic lights vertically inside Outspike's 46px TitleBar
                    traffic_light_position: Some(point(px(14.0), px(14.0))),
                }),
                app_owns_titlebar_drag: true,
                // macOS only: start hidden and reveal on first painted frame to eliminate white flash
                show: cfg!(not(target_os = "macos")),
                ..Default::default()
            };

            cx.activate(true);

            // 6. CRITICAL BC-03 CONTRACT: open_window returns Task<Result<...>>; MUST detach_and_log_err(cx).
            let settings_for_win = settings.clone();
            let is_isolated_for_win = paths.is_isolated;
            gpui_kit::open_window(options, cx, move |window, cx| {
                // Phase B (TI-BC-02): Apply full two-track theme, font scale, and radius with real Window
                let resolved_mode = theme::apply_from_settings(
                    &settings_for_win,
                    is_isolated_for_win,
                    Some(window),
                    cx,
                );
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
                bind_workspace_global_actions(window.window_handle(), workspace.downgrade(), cx);
                workspace
            })
            .detach_and_log_err(cx);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{
        DESKTOP_BASE_FONT_SIZE, format_bytes_human, format_proxy_chip_label,
        format_reset_countdown, format_with_commas,
    };
    use gpui_kit::TestAppContext;
    use gpui_kit::base::Root;
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::TestWindowExt as _;
    use outspike_storage::settings::AppSettings;
    use std::sync::Mutex;

    static UNIT_LOCALE_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn bootstrap_helpers_format_tabular_metrics_cleanly() -> anyhow::Result<()> {
        let dir = tempfile::TempDir::new()?;
        let paths = AppPaths::from_isolated_root(dir.path());
        assert!(paths.is_isolated);
        assert_eq!(app_identifier().as_ref(), "com.outspike.app");

        assert_eq!(format_with_commas(0), "0");
        assert_eq!(format_with_commas(1_995), "1,995");
        assert_eq!(format_with_commas(10_000), "10,000");
        assert_eq!(format_bytes_human(0), "0 B");
        assert_eq!(format_bytes_human(1_572_864), "1.5 MB");
        assert_eq!(format_reset_countdown(22_440), "6h 14m");

        let (active, label) = format_proxy_chip_label("http://127.0.0.1:7897", Locale::En);
        assert!(active);
        assert_eq!(label, "Proxy :7897");

        let (direct_active, direct_label) = format_proxy_chip_label("none", Locale::ZhCn);
        assert!(!direct_active);
        assert_eq!(direct_label, "直连");
        Ok(())
    }

    #[gpui_kit::test]
    fn headless_workspace_mounts_and_preserves_14px_theme_and_bilingual_switch(
        cx: &mut TestAppContext,
    ) {
        let _guard = UNIT_LOCALE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let temp_dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let isolated_paths = AppPaths::from_isolated_root(temp_dir.path());
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::register_builtin_themes(&isolated_paths, cx);
            actions::register_keybindings(cx);
            sync_runtime_ui_locale(Locale::En, cx);
            let store =
                cx.new(|cx| AppStore::new_with_paths(AppSettings::default(), isolated_paths, cx));
            cx.set_global(GlobalStore::new(store));
        });

        let window = cx.open_window(size(px(1440.0), px(900.0)), |window, cx| {
            let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
            let ws = cx.new(|cx| WorkspaceView::new(window, cx));
            Root::new(ws, window, cx)
        });

        let update_res = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);

            // Verify BC-10: toggling Dark -> Light -> Dark preserves 14px base font size
            GlobalStore::get(cx).update(cx, AppStore::toggle_theme);
            assert_eq!(Theme::global(cx).mode, ThemeMode::Light);
            assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);

            // Verify Contract 6: hot-switching EN -> ZhCn updates GlobalStore and gpui-kit locale
            GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
            assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
            assert_eq!(&*gpui_kit::component::locale(), "zh-CN");
            window.render_frame(cx);
        });
        assert!(update_res.is_ok());
    }

    fn sample_outlier(
        video_id: &str,
        title: &str,
        channel_id: &str,
        pack_id: &str,
        subs: u64,
        mult: f64,
        streak: bool,
    ) -> std::sync::Arc<outspike_core::models::VideoOutlier> {
        use outspike_core::models::{ContentStyle, SourceMode, VideoOutlier};
        std::sync::Arc::new(VideoOutlier {
            video_id: video_id.to_owned(),
            url: format!("https://www.youtube.com/watch?v={video_id}"),
            title: title.to_owned(),
            description: "Forensic case study".to_owned(),
            channel_id: channel_id.to_owned(),
            channel_title: format!("Channel {channel_id}"),
            channel_handle: format!("@{channel_id}"),
            channel_url: format!("https://www.youtube.com/@{channel_id}"),
            published_at: "2026-12-01".to_owned(),
            age_days: 16.0,
            age_hours: 384.0,
            duration_sec: 969,
            duration_fmt: "16:09".to_owned(),
            views: 420_000,
            likes: 19_000,
            comments: 840,
            views_per_day: 26_250,
            views_per_hour: 1_094,
            thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
            local_thumb_path: None,
            pack_id: pack_id.to_owned(),
            lane_label: "Indie SaaS".to_owned(),
            matched_query: "boring app makes month".to_owned(),
            source_mode: if streak {
                SourceMode::Mined
            } else {
                SourceMode::Search
            },
            content_style: ContentStyle::Teardown,
            subs,
            channel_video_count: 24,
            median_views: 4_200,
            recent_longform_count: 12,
            outlier_multiplier: mult,
            velocity_multiplier: mult,
            views_to_subs: 42.0,
            is_consistent_winner: streak,
            effective_outlier_score: mult,
            teardown_priority_score: mult * 1.15,
            recent_uploads: Vec::new(),
            is_bookmarked: false,
        })
    }

    #[gpui_kit::test]
    fn headless_radar_grid_filters_bookmarks_watchlist_and_settings_dialog_idempotency(
        cx: &mut TestAppContext,
    ) {
        use crate::states::NavTarget;
        use outspike_core::models::FilterSpec;
        use outspike_core::niche_presets::{PACK_BIZ_FINANCE, PACK_INDIE_SAAS};

        let _guard = UNIT_LOCALE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let temp_dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let isolated_paths = AppPaths::from_isolated_root(temp_dir.path());
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::register_builtin_themes(&isolated_paths, cx);
            actions::register_keybindings(cx);
            sync_runtime_ui_locale(Locale::En, cx);
            let store =
                cx.new(|cx| AppStore::new_with_paths(AppSettings::default(), isolated_paths, cx));
            cx.set_global(GlobalStore::new(store));
        });

        let window = cx.open_window(size(px(1440.0), px(900.0)), |window, cx| {
            let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
            let ws = cx.new(|cx| WorkspaceView::new(window, cx));
            Root::new(ws, window, cx)
        });

        let v1 = sample_outlier(
            "vid_adobe_1",
            "Adobe Charged Him to Cancel. So He Rebuilt Adobe.",
            "ch_pete",
            PACK_BIZ_FINANCE,
            10_500,
            246.7,
            false,
        );
        let v2 = sample_outlier(
            "vid_tolan_2",
            "How This Simple AI App Makes $900K/Mo",
            "ch_builder",
            PACK_INDIE_SAAS,
            4_200,
            6.8,
            true,
        );

        let check = cx.update_window(window.into(), |_, window, cx| {
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.seed_test_outliers(&[v1.clone(), v2.clone()], cx);
            });
            window.render_frame(cx);

            assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 9);
            assert_eq!(
                cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
                2
            );

            // 1. Test local filter (max_subs <= 5K narrows from 2 cards to 1 card)
            let tight_spec = FilterSpec {
                max_subs: 5_000,
                ..FilterSpec::default()
            };
            GlobalStore::get(cx).update(cx, |store, cx| store.update_filters(tight_spec, cx));
            assert_eq!(
                cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
                1
            );

            GlobalStore::get(cx).update(cx, |store, cx| {
                store.update_filters(FilterSpec::default(), cx);
            });
            assert_eq!(
                cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
                2
            );

            // 2. Test Bookmark + Watchlist navigation views
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.toggle_bookmark(&v1, cx);
                store.toggle_watch_channel_from_video(&v2, cx);
                store.select_discover_nav(NavTarget::SavedBookmarks, cx);
            });
            window.render_frame(cx);
            assert_eq!(
                cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
                1
            );

            GlobalStore::get(cx).update(cx, |store, cx| {
                store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
            });
            window.render_frame(cx);
            assert_eq!(cx.global::<GlobalStore>().read(cx).watchlist_count(), 1);
            assert_eq!(
                cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
                1
            );

            // 3. Test BC-07 SettingsDialog idempotency across multiple frame renders
            open_settings_dialog(window, cx);
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));
            window.click("settings-proxy-uri", cx);
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));
            window.close_dialog(cx);
            window.render_frame(cx);
        });
        assert!(check.is_ok());
    }

    #[gpui_kit::test]
    fn headless_teardown_inspector_4_tabs_180px_mode_prompt_assembly_and_cmd_i_toggle(
        cx: &mut TestAppContext,
    ) {
        use crate::states::TranscriptLoadState;
        use crate::views::InspectorTab;
        use outspike_core::models::{
            ChannelRecentUpload, HotComment, PromptTemplateKind, TranscriptSegment,
        };
        use outspike_core::niche_presets::PACK_BIZ_FINANCE;

        let _guard = UNIT_LOCALE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let temp_dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let isolated_paths = AppPaths::from_isolated_root(temp_dir.path());
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::register_builtin_themes(&isolated_paths, cx);
            actions::register_keybindings(cx);
            sync_runtime_ui_locale(Locale::En, cx);
            let store =
                cx.new(|cx| AppStore::new_with_paths(AppSettings::default(), isolated_paths, cx));
            cx.set_global(GlobalStore::new(store));
        });

        let mut ws_entity_slot: Option<gpui_kit::Entity<WorkspaceView>> = None;
        let window = cx.open_window(size(px(1440.0), px(900.0)), |window, cx| {
            let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
            let ws = cx.new(|cx| WorkspaceView::new(window, cx));
            bind_workspace_global_actions(window.window_handle(), ws.downgrade(), cx);
            ws_entity_slot = Some(ws.clone());
            Root::new(ws, window, cx)
        });
        let Some(ws_entity) = ws_entity_slot else {
            panic!("WorkspaceView entity must be initialized");
        };

        let mut outlier_record = (*sample_outlier(
            "vid_adobe_1",
            "Adobe Charged Him to Cancel. So He Rebuilt Adobe.",
            "ch_pete",
            PACK_BIZ_FINANCE,
            10_500,
            246.7,
            false,
        ))
        .clone();
        outlier_record.description =
            "Breakdown of Adobe cancellation traps.\n0:00 The $294 Trap\n01:00 FTC Complaint Page 41\n04:20 Why Indie Tools Win"
                .to_owned();
        outlier_record.recent_uploads = (1..=14)
            .map(|i| ChannelRecentUpload {
                video_id: format!("sib_{i}"),
                title: format!("Sibling Video {i}"),
                views: 7_200 + (i as u64 * 80),
                duration_sec: 720,
                published_at: format!("2026-11-{i:02}"),
            })
            .collect();
        let seeded_outlier = std::sync::Arc::new(outlier_record);

        let check = cx.update_window(window.into(), |_, window, cx| {
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.seed_test_outliers(std::slice::from_ref(&seeded_outlier), cx);
                store.seed_test_materials(
                    "vid_adobe_1",
                    Some(vec![
                        HotComment {
                            comment_id: "c1".to_owned(),
                            author: "@design_refugee".to_owned(),
                            text: "Showing the FTC filing at 02:14 hooked me instantly.".to_owned(),
                            like_count: 14_200,
                            reply_count: 31,
                            published_at: "2026-12-03".to_owned(),
                        },
                        HotComment {
                            comment_id: "c2".to_owned(),
                            author: "@indie_builder".to_owned(),
                            text: "Can you make a video comparing Affinity vs Adobe pricing next?"
                                .to_owned(),
                            like_count: 980,
                            reply_count: 14,
                            published_at: "2026-12-04".to_owned(),
                        },
                    ]),
                    Some(vec![
                        TranscriptSegment::new(
                            0.0,
                            7.0,
                            "When Mark clicked Cancel Plan on his $54 Creative Cloud account.",
                        ),
                        TranscriptSegment::new(
                            8.0,
                            9.0,
                            "Instead this red box demanded $294.80 just to stop paying them.",
                        ),
                        TranscriptSegment::new(
                            72.0,
                            10.0,
                            "Open page 41 of the FTC complaint to see the cancellation funnel.",
                        ),
                    ]),
                    cx,
                );
            });
            window.render_frame(cx);

            // List mode starts without the narrow right drawer; opening VideoDetail activates full-width studio
            assert!(!ws_entity.read(cx).is_inspector_open());
            GlobalStore::get(cx).update(cx, |store, cx| {
                let chosen = store
                    .selected_video
                    .clone()
                    .unwrap_or_else(|| panic!("expected selected video"));
                store.open_video_detail(chosen, cx);
            });
            window.render_frame(cx);

            let inspector = ws_entity.read(cx).inspector_view().clone();
            assert!(ws_entity.read(cx).is_inspector_open());
            assert_eq!(inspector.read(cx).active_tab(), InspectorTab::Math);
            assert!(!inspector.read(cx).is_feed_180px_mode());

            // 1. Toggle Full HD -> 180px Mobile Feed legibility stage & back
            inspector.update(cx, |insp, cx| insp.set_thumb_180px_mode(true, cx));
            window.render_frame(cx);
            assert!(inspector.read(cx).is_feed_180px_mode());
            inspector.update(cx, |insp, cx| insp.set_thumb_180px_mode(false, cx));
            window.render_frame(cx);
            assert!(!inspector.read(cx).is_feed_180px_mode());

            // 2. Render Tab 2 (Hot Comments) & Tab 3 (Script + 00:00 - 00:45 Golden Hook)
            inspector.update(cx, |insp, cx| {
                insp.switch_tab(InspectorTab::HotComments, window, cx);
            });
            window.render_frame(cx);
            assert_eq!(inspector.read(cx).active_tab(), InspectorTab::HotComments);

            inspector.update(cx, |insp, cx| {
                insp.switch_tab(InspectorTab::Script, window, cx);
            });
            window.render_frame(cx);
            assert_eq!(inspector.read(cx).active_tab(), InspectorTab::Script);

            // 3. Render Tab 4 (Prompt Studio): verify all 4 templates + target niche + EN/ZhCn switch
            inspector.update(cx, |insp, cx| {
                insp.switch_tab(InspectorTab::Prompt, window, cx);
                insp.set_target_niche("Indie Rust Desktop Tools", window, cx);
            });
            window.render_frame(cx);

            let en_prompt = inspector.read(cx).build_current_forensic_prompt(cx);
            assert!(en_prompt.contains("Adobe Charged Him to Cancel"));
            assert!(en_prompt.contains("246.7x"));
            assert!(en_prompt.contains("Showing the FTC filing at 02:14"));
            assert!(en_prompt.contains("[00:00] When Mark clicked Cancel Plan"));
            assert!(en_prompt.contains("Official Video Chapters"));
            assert!(en_prompt.contains("#### [01:00] FTC Complaint Page 41"));
            assert!(en_prompt.contains("Audience Timestamp Hotspots"));
            assert!(en_prompt.contains("Follow-Up Request"));
            assert!(en_prompt.contains("Indie Rust Desktop Tools"));

            // Verify Full Script <-> Compact 12K budget toggle updates inspector state cleanly
            assert_eq!(
                inspector.read(cx).transcript_budget(),
                outspike_core::prompt_builder::TranscriptBudget::Full
            );
            inspector.update(cx, |insp, cx| {
                insp.set_transcript_budget(
                    outspike_core::prompt_builder::TranscriptBudget::Compact12k,
                    window,
                    cx,
                );
            });
            window.render_frame(cx);
            assert_eq!(
                inspector.read(cx).transcript_budget(),
                outspike_core::prompt_builder::TranscriptBudget::Compact12k
            );
            inspector.update(cx, |insp, cx| {
                insp.set_transcript_budget(
                    outspike_core::prompt_builder::TranscriptBudget::Full,
                    window,
                    cx,
                );
            });
            window.render_frame(cx);

            for kind in PromptTemplateKind::ALL {
                inspector.update(cx, |insp, cx| {
                    insp.set_prompt_template(kind, window, cx);
                });
                window.render_frame(cx);
                assert_eq!(inspector.read(cx).prompt_kind(), kind);
            }

            GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
            window.render_frame(cx);
            let zh_prompt = inspector.read(cx).build_current_forensic_prompt(cx);
            assert!(zh_prompt.contains("跨赛道"));
            assert!(zh_prompt.contains("Indie Rust Desktop Tools"));
            assert!(zh_prompt.contains("黄金开场留存钩子区"));

            // 4. Test no-captions degradation (empty transcript -> Unavailable, zero error, Prompt still works!)
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.seed_test_materials(
                    "vid_adobe_1",
                    Some(vec![
                        HotComment {
                            comment_id: "c1".to_owned(),
                            author: "@design_refugee".to_owned(),
                            text: "Showing the FTC filing at 02:14 hooked me instantly.".to_owned(),
                            like_count: 14_200,
                            reply_count: 31,
                            published_at: "2026-12-03".to_owned(),
                        },
                        HotComment {
                            comment_id: "c2".to_owned(),
                            author: "@indie_builder".to_owned(),
                            text: "Can you make a video comparing Affinity vs Adobe pricing next?"
                                .to_owned(),
                            like_count: 980,
                            reply_count: 14,
                            published_at: "2026-12-04".to_owned(),
                        },
                    ]),
                    Some(Vec::new()),
                    cx,
                );
            });
            assert!(matches!(
                cx.global::<GlobalStore>().read(cx).transcript_state,
                TranscriptLoadState::Unavailable { .. }
            ));
            inspector.update(cx, |insp, cx| {
                insp.switch_tab(InspectorTab::Script, window, cx);
            });
            window.render_frame(cx);
            let fallback_prompt = inspector.read(cx).build_current_forensic_prompt(cx);
            assert!(fallback_prompt.contains("Adobe Charged Him to Cancel"));
            assert!(fallback_prompt.contains("Showing the FTC filing at 02:14"));

            // 5a. Dispatch Cmd+I (`ToggleInspector` action) -> flushes on defer boundary
            window.dispatch_action(Box::new(actions::ToggleInspector), cx);
        });
        assert!(check.is_ok());

        let after_collapse = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(!ws_entity.read(cx).is_inspector_open());

            // 5b. Re-open Inspector via Cmd+I (`ToggleInspector` action)
            window.dispatch_action(Box::new(actions::ToggleInspector), cx);
        });
        assert!(after_collapse.is_ok());

        let after_reopen = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(ws_entity.read(cx).is_inspector_open());
        });
        assert!(after_reopen.is_ok());
    }
}
