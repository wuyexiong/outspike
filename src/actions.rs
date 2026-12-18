use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{App, KeyBinding, Menu, MenuItem, OsAction};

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

pub fn build_app_menus() -> Vec<Menu> {
    let menu = |name: &'static str, items: Vec<MenuItem>| Menu {
        name: name.into(),
        items,
        disabled: false,
    };

    vec![
        menu(
            "Outspike",
            vec![
                MenuItem::action("About Outspike", AboutOutspike),
                MenuItem::separator(),
                MenuItem::action("Settings...", OpenSettings),
                MenuItem::separator(),
                MenuItem::action("Hide Outspike", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Outspike", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("New Niche Pack...", NewNichePack),
                MenuItem::action("Quick Scout Keyword", QuickSearch),
                MenuItem::action("Refresh Radar", RefreshRadar),
                MenuItem::separator(),
                MenuItem::action("Export Filtered Results as JSON", ExportJson),
                MenuItem::action("Export Filtered Results as CSV", ExportCsv),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
            ],
        ),
        // CRITICAL: macOS Edit menu MUST route OsAction::Paste / Copy / Cut / SelectAll
        // so Cmd+V inside SettingsDialog pastes the user's YouTube Data API v3 Key natively.
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::separator(),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Toggle Sidebar", ToggleSidebar),
                MenuItem::action("Toggle Teardown Inspector", ToggleInspector),
                MenuItem::separator(),
                MenuItem::action("Switch Language (EN / 中文)", ToggleLocale),
                MenuItem::action("Toggle Light / Dark Theme", ToggleTheme),
            ],
        ),
        menu(
            "Help",
            vec![MenuItem::action("Open Logs Folder", OpenLogsFolder)],
        ),
    ]
}
