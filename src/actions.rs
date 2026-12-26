use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{App, KeyBinding, Menu, MenuItem, OsAction};
use outspike_core::i18n::{Locale, tr};

gpui_kit::actions!(
    outspike,
    [
        QuickSearch,
        OpenSettings,
        NewNichePack,
        ExportJson,
        ExportCsv,
        RefreshRadar,
        ToggleSidebar,
        ToggleInspector,
        CloseVideoDetail,
        ToggleLocale,
        ToggleTheme,
        AboutOutspike,
        OpenLogsFolder,
        Hide,
        HideOthers,
        ShowAll,
        CloseWindow,
        Quit,
    ]
);

macro_rules! platform_shortcut {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(platform_shortcut!("k"), QuickSearch, None),
        KeyBinding::new(platform_shortcut!(","), OpenSettings, None),
        KeyBinding::new(platform_shortcut!("n"), NewNichePack, None),
        KeyBinding::new(platform_shortcut!("e"), ExportCsv, None),
        KeyBinding::new(platform_shortcut!("shift-e"), ExportJson, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-e", ExportCsv, None),
        KeyBinding::new(platform_shortcut!("r"), RefreshRadar, None),
        KeyBinding::new(platform_shortcut!("b"), ToggleSidebar, None),
        KeyBinding::new(platform_shortcut!("i"), ToggleInspector, None),
        KeyBinding::new(platform_shortcut!("["), CloseVideoDetail, None),
        KeyBinding::new(platform_shortcut!("l"), ToggleLocale, None),
        KeyBinding::new(platform_shortcut!("shift-l"), ToggleTheme, None),
        KeyBinding::new(platform_shortcut!("w"), CloseWindow, None),
        KeyBinding::new(platform_shortcut!("q"), Quit, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-h", Hide, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-alt-h", HideOthers, None),
    ]);
}

pub fn build_app_menus(locale: Locale) -> Vec<Menu> {
    use tr::workspace as w;
    let menu = |name: &'static str, items: Vec<MenuItem>| Menu {
        name: name.into(),
        items,
        disabled: false,
    };

    let mut app_items = vec![
        MenuItem::action(w::menu_about(locale), AboutOutspike),
        MenuItem::separator(),
        MenuItem::action(w::menu_settings(locale), OpenSettings),
        MenuItem::separator(),
    ];
    #[cfg(target_os = "macos")]
    {
        app_items.push(MenuItem::action(w::menu_hide(locale), Hide));
        app_items.push(MenuItem::action(w::menu_hide_others(locale), HideOthers));
        app_items.push(MenuItem::action(w::menu_show_all(locale), ShowAll));
        app_items.push(MenuItem::separator());
    }
    app_items.push(MenuItem::action(w::menu_quit(locale), Quit));

    vec![
        menu("Outspike", app_items),
        menu(
            w::menu_file(locale),
            vec![
                MenuItem::action(w::menu_new_pack(locale), NewNichePack),
                MenuItem::action(w::menu_quick_search(locale), QuickSearch),
                MenuItem::action(w::menu_refresh_radar(locale), RefreshRadar),
                MenuItem::separator(),
                MenuItem::action(w::menu_export_json(locale), ExportJson),
                MenuItem::action(w::menu_export_csv(locale), ExportCsv),
                MenuItem::separator(),
                MenuItem::action(w::menu_close_window(locale), CloseWindow),
            ],
        ),
        // CRITICAL: macOS Edit menu MUST route OsAction::Paste / Copy / Cut / SelectAll
        // so Cmd+V inside SettingsDialog pastes the user's YouTube Data API v3 Key natively.
        menu(
            w::menu_edit(locale),
            vec![
                MenuItem::os_action(w::menu_undo(locale), Undo, OsAction::Undo),
                MenuItem::os_action(w::menu_redo(locale), Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action(w::menu_cut(locale), Cut, OsAction::Cut),
                MenuItem::os_action(w::menu_copy(locale), Copy, OsAction::Copy),
                MenuItem::os_action(w::menu_paste(locale), Paste, OsAction::Paste),
                MenuItem::separator(),
                MenuItem::os_action(w::menu_select_all(locale), SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(
            w::menu_view(locale),
            vec![
                MenuItem::action(w::menu_toggle_sidebar(locale), ToggleSidebar),
                MenuItem::action(w::menu_toggle_inspector(locale), ToggleInspector),
                MenuItem::separator(),
                MenuItem::action(w::menu_switch_language(locale), ToggleLocale),
                MenuItem::action(w::menu_toggle_theme(locale), ToggleTheme),
            ],
        ),
        menu(
            w::menu_help(locale),
            vec![MenuItem::action(w::menu_open_logs(locale), OpenLogsFolder)],
        ),
    ]
}
