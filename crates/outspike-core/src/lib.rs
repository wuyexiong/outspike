//! Core headless library for Outspike (strictly zero GPUI dependency).

pub mod export;
pub mod i18n;
pub mod models;
pub mod niche_presets;
pub mod prompt_builder;
pub mod scoring;
pub mod transcript;
pub mod youtube_api;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid proxy configuration: {0}")]
    InvalidProxy(String),

    #[error("HTTP request failed on {endpoint}: {message}")]
    Http { endpoint: String, message: String },

    #[error("YouTube Data API error (HTTP {status}, {reason}): {message}")]
    YoutubeApi {
        status: u16,
        reason: String,
        message: String,
    },

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("transcript unavailable: {0}")]
    TranscriptUnavailable(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type CoreResult<T> = Result<T, CoreError>;
