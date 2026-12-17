extern crate gpui_kit as gpui;

pub use outscout_core as core;
pub use outscout_storage as storage;

use chrono::Utc;
use imbl::Vector;
use outscout_core::{i18n::Locale, models::VideoOutlier};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(RustEmbed)]
#[folder = "docs"]
#[include = "PRD.md"]
pub struct EmbeddedMetaStub;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BootstrapDiagnostics {
    pub app_id: String,
    pub detected_locale: Locale,
    pub initialized_at_unix: i64,
    pub cached_count: usize,
}

/// Detects system locale (`Locale::ZhCn` when OS locale starts with `zh`, otherwise default `Locale::En`).
pub fn detect_system_locale() -> Locale {
    sys_locale::get_locale().map_or(Locale::En, |code| Locale::from_code(&code))
}

/// Minimal Milestone 1 headless bootstrap check verifying single GPUI dependency tree and logging crates.
pub fn app_identifier() -> gpui::SharedString {
    gpui::SharedString::new_static(outscout_storage::paths::APP_IDENTIFIER)
}

pub fn headless_diagnostics_json() -> anyhow::Result<String> {
    let _ = tracing_subscriber::EnvFilter::try_from_default_env();
    let _ = std::any::type_name::<tracing_appender::non_blocking::WorkerGuard>();
    let _ = EmbeddedMetaStub::iter().count();
    let empty_snapshot: Vector<Arc<VideoOutlier>> = Vector::new();
    let diag = BootstrapDiagnostics {
        app_id: app_identifier().to_string(),
        detected_locale: detect_system_locale(),
        initialized_at_unix: Utc::now().timestamp(),
        cached_count: empty_snapshot.len(),
    };
    Ok(serde_json::to_string(&diag)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_root_stub_resolves_app_id_and_isolated_dir() -> anyhow::Result<()> {
        let dir = tempfile::TempDir::new()?;
        let paths = outscout_storage::paths::AppPaths::from_isolated_root(dir.path());
        assert!(paths.is_isolated);
        assert_eq!(app_identifier().as_ref(), "com.outscout.app");
        assert_ne!(headless_diagnostics_json()?, "");
        Ok(())
    }
}
