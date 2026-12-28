use directories::{ProjectDirs, UserDirs};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

pub const APP_IDENTIFIER: &str = "com.outspike.app";
pub const ENV_CONFIG_DIR_OVERRIDE: &str = "OUTSPIKE_CONFIG_DIR";
pub const ENV_DISABLE_KEYCHAIN: &str = "OUTSPIKE_DISABLE_KEYCHAIN";

/// Returns `true` when `OUTSPIKE_DISABLE_KEYCHAIN` is set to a truthy value (not `""`, `"0"`, or `"false"`).
pub fn is_keychain_disabled_by_env() -> bool {
    std::env::var(ENV_DISABLE_KEYCHAIN).is_ok_and(|raw| {
        let trimmed = raw.trim();
        !trimmed.is_empty() && trimmed != "0" && !trimmed.eq_ignore_ascii_case("false")
    })
}

fn fallback_temp_user_tag() -> String {
    for var in ["USERNAME", "USER", "LOGNAME"] {
        if let Ok(val) = std::env::var(var) {
            let clean: String = val
                .trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .take(32)
                .collect();
            if !clean.is_empty() {
                return clean.to_ascii_lowercase();
            }
        }
    }
    format!("pid{}", std::process::id())
}

/// Resolved filesystem layout for Outspike configuration, SQLite WAL database, logs, and thumbnail cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub is_isolated: bool,
}

impl AppPaths {
    /// Constructs an isolated directory layout rooted under a single base directory (used for tests & `OUTSPIKE_CONFIG_DIR`).
    pub fn from_isolated_root(root: impl Into<PathBuf>) -> Self {
        let base = root.into();
        let cache_dir = base.join("cache");
        Self {
            config_dir: base,
            cache_dir,
            is_isolated: true,
        }
    }

    /// Returns `true` when secrets use the machine-bound `0600` local file vault instead of OS Keyring
    /// (always true on macOS, when `is_isolated`, or when `OUTSPIKE_DISABLE_KEYCHAIN=1` is active).
    pub fn uses_local_secret_file(&self) -> bool {
        cfg!(target_os = "macos") || self.is_isolated || is_keychain_disabled_by_env()
    }

    /// Resolves paths using an explicit optional override value (testable without mutating process env).
    pub fn resolve_with_override(override_dir: Option<&OsStr>) -> Self {
        if let Some(raw) = override_dir {
            let candidate = PathBuf::from(raw);
            if !candidate.as_os_str().is_empty() {
                return Self::from_isolated_root(candidate);
            }
        }

        let app_dir_token = if cfg!(target_os = "macos") {
            "app"
        } else {
            "outspike"
        };
        if let Some(proj) = ProjectDirs::from("com", "outspike", app_dir_token) {
            return Self {
                config_dir: proj.config_dir().to_path_buf(),
                cache_dir: proj.cache_dir().to_path_buf(),
                is_isolated: false,
            };
        }

        let fallback =
            std::env::temp_dir().join(format!("{APP_IDENTIFIER}-{}", fallback_temp_user_tag()));
        Self::from_isolated_root(fallback)
    }

    /// Resolves paths honoring `OUTSPIKE_CONFIG_DIR` when set, or OS standard `directories::ProjectDirs`.
    pub fn resolve() -> Self {
        let override_val = std::env::var_os(ENV_CONFIG_DIR_OVERRIDE);
        Self::resolve_with_override(override_val.as_deref())
    }

    pub fn sqlite_db_path(&self) -> PathBuf {
        self.config_dir.join("outspike.sqlite3")
    }

    pub fn settings_file_path(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn themes_dir(&self) -> PathBuf {
        self.config_dir.join("themes")
    }

    pub fn fallback_secret_file_path(&self) -> PathBuf {
        self.config_dir.join(".youtube_api_key")
    }

    pub fn thumb_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("thumbs")
    }

    pub fn storyboard_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("storyboards")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.cache_dir.join("logs")
    }

    /// Resolves the target directory for 1-click JSON / CSV result exports (`~/Downloads` in desktop runtime,
    /// or `<isolated_root>/downloads` under `OUTSPIKE_CONFIG_DIR` / isolated test suites).
    pub fn downloads_dir(&self) -> PathBuf {
        if self.is_isolated {
            return self.config_dir.join("downloads");
        }
        if let Some(user_dirs) = UserDirs::new() {
            return user_dirs
                .download_dir()
                .map_or_else(|| user_dirs.home_dir().join("Downloads"), Path::to_path_buf);
        }
        self.config_dir.join("downloads")
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        let reject_if_symlink = |p: &Path| -> std::io::Result<()> {
            if let Ok(meta) = std::fs::symlink_metadata(p)
                && meta.file_type().is_symlink()
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("refusing symlinked storage directory {}", p.display()),
                ));
            }
            Ok(())
        };

        reject_if_symlink(&self.config_dir)?;
        let config_existed = self.config_dir.exists();
        std::fs::create_dir_all(&self.config_dir)?;
        reject_if_symlink(&self.config_dir)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let in_shared_tmp = self.config_dir.starts_with(std::env::temp_dir())
                && self
                    .config_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(APP_IDENTIFIER));
            if in_shared_tmp {
                // `chmod` fails with EPERM if another UID pre-created `/tmp/com.outspike.app-<user>`,
                // blocking multi-user `/tmp` directory hijack without requiring `unsafe` `geteuid()`.
                std::fs::set_permissions(&self.config_dir, std::fs::Permissions::from_mode(0o700))?;
            } else if !config_existed {
                let _ = std::fs::set_permissions(
                    &self.config_dir,
                    std::fs::Permissions::from_mode(0o700),
                );
            }
        }
        #[cfg(not(unix))]
        let _ = config_existed;

        reject_if_symlink(&self.cache_dir)?;
        std::fs::create_dir_all(self.thumb_cache_dir())?;
        std::fs::create_dir_all(self.storyboard_cache_dir())?;
        std::fs::create_dir_all(self.logs_dir())?;
        Ok(())
    }
}

pub fn config_dir() -> PathBuf {
    AppPaths::resolve().config_dir
}

pub fn sqlite_db_path() -> PathBuf {
    AppPaths::resolve().sqlite_db_path()
}

pub fn settings_file_path() -> PathBuf {
    AppPaths::resolve().settings_file_path()
}

pub fn thumb_cache_dir() -> PathBuf {
    AppPaths::resolve().thumb_cache_dir()
}

pub fn logs_dir() -> PathBuf {
    AppPaths::resolve().logs_dir()
}

fn is_windows_reserved_device_stem(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper
                .as_bytes()
                .get(3)
                .is_some_and(|d| (b'1'..=b'9').contains(d)))
}

/// Validates and sanitizes a video ID into a collision-free, cross-platform filename stem (`[A-Za-z0-9_-]{1,64}`).
/// Rejects path separators, traversal sequences, control characters, and Windows reserved DOS device names.
pub fn sanitize_video_id_filename(video_id: &str) -> Option<String> {
    let trimmed = video_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        || is_windows_reserved_device_stem(trimmed)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

pub fn thumb_file_path_in(thumb_dir: &Path, video_id: &str) -> Option<PathBuf> {
    let safe_id = sanitize_video_id_filename(video_id)?;
    Some(thumb_dir.join(format!("{safe_id}.jpg")))
}

pub fn storyboard_sheet_path_in(
    sb_dir: &Path,
    video_id: &str,
    sheet_index: u32,
) -> Option<PathBuf> {
    let safe_id = sanitize_video_id_filename(video_id)?;
    Some(sb_dir.join(format!("{safe_id}_s{sheet_index}.jpg")))
}

pub fn storyboard_frame_path_in(
    sb_dir: &Path,
    video_id: &str,
    sheet_index: u32,
    frame_index: u32,
) -> Option<PathBuf> {
    let safe_id = sanitize_video_id_filename(video_id)?;
    Some(sb_dir.join(format!("{safe_id}_s{sheet_index}_f{frame_index}.png")))
}
