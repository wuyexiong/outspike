//! Core headless library for Outspike (strictly zero GPUI dependency).

pub mod briefing;
pub mod creator_lab;
pub mod dossier;
pub mod export;
pub mod forensics;
pub mod i18n;
pub mod models;
pub mod niche_presets;
pub mod prompt_builder;
pub mod retention;
pub mod scoring;
pub mod transcript;
pub mod watchlist;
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

/// Configures a child `std::process::Command` so it never flashes a console window
/// when spawned from a GUI-subsystem Windows executable (`WIN-BC-05`).
pub fn configure_hidden_command(cmd: &mut std::process::Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

#[cfg(test)]
mod tests {
    use super::configure_hidden_command;
    use crate::niche_presets::contains_forbidden_emoji;

    #[test]
    fn configure_hidden_command_preserves_program_and_args() {
        let mut cmd = std::process::Command::new("yt-dlp");
        cmd.arg("--version");
        configure_hidden_command(&mut cmd);
        assert_eq!(cmd.get_program(), "yt-dlp");
        assert_eq!(cmd.get_args().count(), 1);
    }

    #[test]
    fn zero_emoji_guard_covers_unified_unicode_ranges() {
        assert!(!contains_forbidden_emoji("Plain ASCII & 中文 120Hz [OK]"));
        for cp in [0x26A1_u32, 0x2713, 0xFE0F, 0x1F195, 0x1F680, 0x1FA90] {
            let ch = char::from_u32(cp).unwrap_or('?');
            assert!(
                contains_forbidden_emoji(&format!("item {ch}")),
                "expected U+{cp:04X} to be rejected by Zero-Emoji policy"
            );
        }
    }
}
