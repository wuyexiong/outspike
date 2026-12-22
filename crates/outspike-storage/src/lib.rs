//! Persistence, encrypted credential storage, atomic settings, and proxied thumbnail cache for Outspike.
//! Strictly zero GPUI dependency.

pub mod db;
pub mod exporter;
pub mod paths;
pub mod secrets;
pub mod settings;
pub mod thumb_cache;
pub mod watchlist_io;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("core engine error: {0}")]
    Core(#[from] outspike_core::CoreError),

    #[error("YouTube Data API Key is not configured yet")]
    SecretNotFound,

    #[error("local secret vault crypto error: {0}")]
    Crypto(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("thumbnail download failed for {video_id}: {message}")]
    ThumbnailDownload { video_id: String, message: String },
}

pub type StorageResult<T> = Result<T, StorageError>;
