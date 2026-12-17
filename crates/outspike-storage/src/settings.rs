use crate::{StorageResult, paths::AppPaths};
use atomic_write_file::AtomicWriteFile;
use outspike_core::{i18n::Locale, youtube_api::DEFAULT_LOCAL_PROXY};
use serde::{Deserialize, Serialize};
use std::{io::Write as _, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
}

impl ThemePreference {
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
    pub left_sidebar_width: f32,
    pub right_inspector_width: f32,
    pub left_sidebar_collapsed: bool,
    pub right_inspector_open: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            width: 1440.0,
            height: 900.0,
            x: None,
            y: None,
            maximized: false,
            left_sidebar_width: 232.0,
            right_inspector_width: 418.0,
            left_sidebar_collapsed: false,
            right_inspector_open: true,
        }
    }
}

impl WindowGeometry {
    /// Clamps persisted window bounds to Outspike's minimum `1120 x 640` desktop constraints.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.width = self.width.max(1120.0);
        self.height = self.height.max(640.0);
        self.left_sidebar_width = self.left_sidebar_width.clamp(180.0, 360.0);
        self.right_inspector_width = self.right_inspector_width.clamp(320.0, 640.0);
        self
    }
}

/// Persisted application preferences (`settings.json`).
/// Note: API Keys are strictly excluded from this struct and stored via `secrets.rs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub proxy_url: String,
    pub locale: Locale,
    pub theme: ThemePreference,
    pub window: WindowGeometry,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            proxy_url: DEFAULT_LOCAL_PROXY.to_owned(),
            locale: Locale::En,
            theme: ThemePreference::Dark,
            window: WindowGeometry::default(),
        }
    }
}

/// Loads `AppSettings` from `path`, returning `AppSettings::default()` if the file does not exist yet.
pub fn load_settings_from(path: &Path) -> StorageResult<AppSettings> {
    if !path.exists() {
        return Ok(AppSettings::default());
    }
    let raw = std::fs::read_to_string(path)?;
    let mut parsed: AppSettings = serde_json::from_str(&raw)?;
    parsed.window = parsed.window.sanitized();
    Ok(parsed)
}

/// Atomically writes `AppSettings` to `path` via temporary file + rename (`AtomicWriteFile`).
pub fn save_settings_to(path: &Path, settings: &AppSettings) -> StorageResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let mut clean = settings.clone();
    clean.window = clean.window.sanitized();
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
