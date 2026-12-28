use crate::{StorageResult, paths::AppPaths};
use atomic_write_file::AtomicWriteFile;
use outspike_core::{i18n::Locale, models::RadarViewMode, youtube_api::DEFAULT_LOCAL_PROXY};
use serde::{Deserialize, Serialize};
use std::{io::Write as _, path::Path};

pub const DEFAULT_DARK_THEME_NAME: &str = "Outspike Cobalt Dark";
pub const DEFAULT_LIGHT_THEME_NAME: &str = "Outspike Cobalt Light";
pub const MAX_UI_RADIUS_PX: u8 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];

    /// Inverts the currently rendered effective appearance (`TI-BC-05`).
    #[must_use]
    pub const fn toggle_from_effective(is_currently_dark: bool) -> Self {
        if is_currently_dark {
            Self::Light
        } else {
            Self::Dark
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiScale {
    Small,
    #[default]
    Normal,
    Large,
    ExtraLarge,
}

impl UiScale {
    pub const ALL: [Self; 4] = [Self::Small, Self::Normal, Self::Large, Self::ExtraLarge];

    #[must_use]
    pub const fn percent(self) -> u16 {
        match self {
            Self::Small => 90,
            Self::Normal => 100,
            Self::Large => 110,
            Self::ExtraLarge => 125,
        }
    }

    #[must_use]
    pub const fn factor(self) -> f32 {
        match self {
            Self::Small => 0.90,
            Self::Normal => 1.00,
            Self::Large => 1.10,
            Self::ExtraLarge => 1.25,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppIcon {
    #[default]
    AmberIce,
    Obsidian,
    Quartz,
    Prism,
}

impl AppIcon {
    pub const ALL: [Self; 4] = [Self::AmberIce, Self::Obsidian, Self::Quartz, Self::Prism];

    #[must_use]
    pub const fn is_default(self) -> bool {
        matches!(self, Self::AmberIce)
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::AmberIce => "amber_ice",
            Self::Obsidian => "obsidian",
            Self::Quartz => "quartz",
            Self::Prism => "prism",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGeometry {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
    pub left_sidebar_width: f32,
    pub left_sidebar_collapsed: bool,
    #[serde(default)]
    pub watchlist_roster_collapsed: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            width: 1440.0,
            height: 900.0,
            x: None,
            y: None,
            maximized: false,
            left_sidebar_width: 236.0,
            left_sidebar_collapsed: false,
            watchlist_roster_collapsed: false,
        }
    }
}

impl WindowGeometry {
    /// Clamps persisted window bounds to Outspike's minimum `1120 x 640` desktop constraints.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.width = self.width.clamp(1120.0, 8192.0);
        self.height = self.height.clamp(640.0, 8192.0);
        self.left_sidebar_width = self.left_sidebar_width.clamp(180.0, 360.0);
        self
    }
}

/// Persisted application preferences (`settings.json`).
/// Note: API Keys are strictly excluded from this struct and stored via `secrets.rs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub proxy_url: String,
    pub my_channel_handle: String,
    pub locale: Locale,
    #[serde(default)]
    pub follow_system_locale: bool,
    #[serde(default)]
    pub previous_locale: Option<Locale>,
    pub theme: ThemePreference,
    pub theme_dark: String,
    pub theme_light: String,
    pub ui_radius: Option<u8>,
    pub ui_scale: UiScale,
    pub app_icon: AppIcon,
    pub outlier_view_mode: RadarViewMode,
    pub fresh_view_mode: RadarViewMode,
    pub window: WindowGeometry,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            proxy_url: DEFAULT_LOCAL_PROXY.to_owned(),
            my_channel_handle: String::new(),
            locale: Locale::En,
            follow_system_locale: false,
            previous_locale: None,
            theme: ThemePreference::Dark,
            theme_dark: DEFAULT_DARK_THEME_NAME.to_owned(),
            theme_light: DEFAULT_LIGHT_THEME_NAME.to_owned(),
            ui_radius: None,
            ui_scale: UiScale::Normal,
            app_icon: AppIcon::AmberIce,
            outlier_view_mode: RadarViewMode::Grid,
            fresh_view_mode: RadarViewMode::CompactTable,
            window: WindowGeometry::default(),
        }
    }
}

impl AppSettings {
    /// Sanitizes window geometry, blank theme names, my_channel handle, and corner radius bounds (`0..=16`).
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.window = self.window.sanitized();
        let trimmed_my_ch = self.my_channel_handle.trim();
        if trimmed_my_ch.len() != self.my_channel_handle.len() {
            self.my_channel_handle = trimmed_my_ch.to_owned();
        }
        let trimmed_dark = self.theme_dark.trim();
        if trimmed_dark.is_empty() {
            DEFAULT_DARK_THEME_NAME.clone_into(&mut self.theme_dark);
        } else if trimmed_dark.len() != self.theme_dark.len() {
            self.theme_dark = trimmed_dark.to_owned();
        }
        let trimmed_light = self.theme_light.trim();
        if trimmed_light.is_empty() {
            DEFAULT_LIGHT_THEME_NAME.clone_into(&mut self.theme_light);
        } else if trimmed_light.len() != self.theme_light.len() {
            self.theme_light = trimmed_light.to_owned();
        }
        self.ui_radius = self.ui_radius.map(|r| r.min(MAX_UI_RADIUS_PX));
        if self.previous_locale == Some(self.locale) {
            self.previous_locale = None;
        }
        self
    }
}

/// Loads `AppSettings` from `path`, returning `AppSettings::default()` if the file does not exist yet.
/// Strips any leading UTF-8 BOM and gracefully defaults individual fields with unknown future enum variants.
pub fn load_settings_from(path: &Path) -> StorageResult<AppSettings> {
    if !path.exists() {
        return Ok(AppSettings::default());
    }
    let raw = std::fs::read_to_string(path)?;
    let body = raw.trim_start_matches('\u{FEFF}');
    let primary_err = match serde_json::from_str::<AppSettings>(body) {
        Ok(parsed) => return Ok(parsed.sanitized()),
        Err(err) => err,
    };
    let val: serde_json::Value = serde_json::from_str(body)?;
    let Some(obj) = val.as_object() else {
        return Err(primary_err.into());
    };
    let mut out = AppSettings::default();
    if let Some(v) = obj.get("proxy_url").and_then(serde_json::Value::as_str) {
        v.clone_into(&mut out.proxy_url);
    }
    if let Some(v) = obj
        .get("my_channel_handle")
        .and_then(serde_json::Value::as_str)
    {
        v.clone_into(&mut out.my_channel_handle);
    }
    if let Some(v) = obj
        .get("locale")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.locale = v;
    }
    if let Some(v) = obj
        .get("follow_system_locale")
        .and_then(serde_json::Value::as_bool)
    {
        out.follow_system_locale = v;
    }
    if let Some(v) = obj
        .get("previous_locale")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.previous_locale = v;
    }
    if let Some(v) = obj
        .get("theme")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.theme = v;
    }
    if let Some(v) = obj.get("theme_dark").and_then(serde_json::Value::as_str) {
        v.clone_into(&mut out.theme_dark);
    }
    if let Some(v) = obj.get("theme_light").and_then(serde_json::Value::as_str) {
        v.clone_into(&mut out.theme_light);
    }
    if let Some(v) = obj
        .get("ui_radius")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.ui_radius = v;
    }
    if let Some(v) = obj
        .get("ui_scale")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.ui_scale = v;
    }
    if let Some(v) = obj
        .get("app_icon")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.app_icon = v;
    }
    if let Some(v) = obj
        .get("outlier_view_mode")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.outlier_view_mode = v;
    }
    if let Some(v) = obj
        .get("fresh_view_mode")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.fresh_view_mode = v;
    }
    if let Some(v) = obj
        .get("window")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.window = v;
    }
    Ok(out.sanitized())
}

/// Atomically writes `AppSettings` to `path` via temporary file + rename (`AtomicWriteFile`).
pub fn save_settings_to(path: &Path, settings: &AppSettings) -> StorageResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let clean = settings.clone().sanitized();
    let mut payload = serde_json::to_vec_pretty(&clean)?;
    payload.push(b'\n');

    let mut file = AtomicWriteFile::open(path)?;
    file.write_all(&payload)?;
    file.commit()?;
    Ok(())
}

pub fn load_settings() -> StorageResult<AppSettings> {
    let path = AppPaths::resolve().settings_file_path();
    load_settings_from(&path)
}

pub fn save_settings(settings: &AppSettings) -> StorageResult<()> {
    let path = AppPaths::resolve().settings_file_path();
    save_settings_to(&path, settings)
}
