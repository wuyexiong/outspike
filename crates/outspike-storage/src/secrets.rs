use crate::{
    StorageError, StorageResult,
    paths::{APP_IDENTIFIER, AppPaths},
};
use atomic_write_file::AtomicWriteFile;
use std::{io::Write as _, path::Path};

pub const KEYRING_SERVICE: &str = APP_IDENTIFIER;
pub const YOUTUBE_API_KEY_ACCOUNT: &str = "youtube_api_key";

fn write_fallback_secret_file(path: &Path, secret: &str) -> StorageResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let mut file = AtomicWriteFile::open(path)?;
    file.write_all(secret.trim().as_bytes())?;
    file.commit()?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }

    Ok(())
}

fn read_fallback_secret_file(path: &Path) -> StorageResult<String> {
    if !path.exists() {
        return Err(StorageError::SecretNotFound);
    }
    let content = std::fs::read_to_string(path)?;
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(StorageError::SecretNotFound);
    }
    Ok(trimmed.to_owned())
}

fn delete_fallback_secret_file(path: &Path) -> StorageResult<()> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Writes the YouTube Data API v3 Key using OS Keychain in production, or an isolated `0600` local file
/// when `paths.is_isolated` is active (`OUTSPIKE_CONFIG_DIR` / test mode) or headless secret service is unavailable.
pub fn write_youtube_api_key_with_paths(paths: &AppPaths, api_key: &str) -> StorageResult<()> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return Err(StorageError::Validation(
            "YouTube Data API Key cannot be empty".to_owned(),
        ));
    }

    let fallback_path = paths.fallback_secret_file_path();
    if paths.is_isolated {
        return write_fallback_secret_file(&fallback_path, trimmed);
    }

    match keyring::Entry::new(KEYRING_SERVICE, YOUTUBE_API_KEY_ACCOUNT) {
        Ok(entry) => match entry.set_password(trimmed) {
            Ok(()) => Ok(()),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "OS keyring unavailable; falling back to 0600 local secret file"
                );
                write_fallback_secret_file(&fallback_path, trimmed)
            }
        },
        Err(err) => {
            tracing::warn!(
                error = %err,
                "Failed to initialize OS keyring entry; falling back to 0600 local secret file"
            );
            write_fallback_secret_file(&fallback_path, trimmed)
        }
    }
}

/// Reads the YouTube Data API v3 Key from OS Keychain (or `0600` fallback file in isolated/dev mode).
pub fn read_youtube_api_key_with_paths(paths: &AppPaths) -> StorageResult<String> {
    let fallback_path = paths.fallback_secret_file_path();
    if paths.is_isolated {
        return read_fallback_secret_file(&fallback_path);
    }

    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, YOUTUBE_API_KEY_ACCOUNT) {
        match entry.get_password() {
            Ok(secret) if !secret.trim().is_empty() => return Ok(secret.trim().to_owned()),
            Ok(_) | Err(keyring::Error::NoEntry) => {}
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "OS keyring read failed; attempting 0600 fallback file"
                );
            }
        }
    }

    read_fallback_secret_file(&fallback_path)
}

/// Deletes the stored YouTube Data API v3 Key from OS Keychain and/or fallback file.
pub fn delete_youtube_api_key_with_paths(paths: &AppPaths) -> StorageResult<()> {
    let fallback_path = paths.fallback_secret_file_path();
    if !paths.is_isolated
        && let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, YOUTUBE_API_KEY_ACCOUNT)
    {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(err) => {
                tracing::warn!(error = %err, "Failed to remove credential from OS keyring");
            }
        }
    }
    delete_fallback_secret_file(&fallback_path)
}

pub fn write_youtube_api_key(api_key: &str) -> StorageResult<()> {
    let paths = AppPaths::resolve();
    write_youtube_api_key_with_paths(&paths, api_key)
}

pub fn read_youtube_api_key() -> StorageResult<String> {
    let paths = AppPaths::resolve();
    read_youtube_api_key_with_paths(&paths)
}

pub fn delete_youtube_api_key() -> StorageResult<()> {
    let paths = AppPaths::resolve();
    delete_youtube_api_key_with_paths(&paths)
}
