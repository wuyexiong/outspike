use crate::{StorageResult, paths::AppPaths};
use chrono::Local;
use outspike_core::{
    export::{
        ExportFormat, build_export_filename, serialize_outliers_csv, serialize_outliers_json,
    },
    models::VideoOutlier,
};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};

/// Serializes the filtered outlier list into its UTF-8 `.json` or `.csv` (with UTF-8 BOM) string payload.
pub fn serialize_outlier_export_body(
    format: ExportFormat,
    outliers: &[Arc<VideoOutlier>],
) -> StorageResult<String> {
    match format {
        ExportFormat::Json => Ok(serialize_outliers_json(outliers)?),
        ExportFormat::Csv => Ok(serialize_outliers_csv(outliers)),
    }
}

/// Writes the serialized outlier export directly to an explicit file path (such as a path chosen via `NSSavePanel`).
pub fn write_outlier_export_to_path(
    dest_path: &Path,
    format: ExportFormat,
    outliers: &[Arc<VideoOutlier>],
) -> StorageResult<()> {
    if let Some(parent) = dest_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)?;
    }
    let body = serialize_outlier_export_body(format, outliers)?;
    let mut file = File::create(dest_path)?;
    file.write_all(body.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

/// Writes the filtered outlier list as `.json` or `.csv` into `paths.downloads_dir()`,
/// returning the final written file path.
///
/// Uses `OpenOptions::create_new(true)` instead of opening `~/Downloads` with `O_DIRECTORY`
/// + directory `fsync`, avoiding unnecessary macOS TCC folder-enumeration blocks on `~/Downloads`.
pub fn write_outlier_export_file(
    paths: &AppPaths,
    scope: &str,
    format: ExportFormat,
    outliers: &[Arc<VideoOutlier>],
) -> StorageResult<PathBuf> {
    let dir = paths.downloads_dir();
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
    }

    let body = serialize_outlier_export_body(format, outliers)?;
    let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let base_filename = build_export_filename(scope, format, &ts);
    let stem = base_filename
        .strip_suffix(&format!(".{}", format.extension()))
        .unwrap_or("outspike-export");

    for attempt in 1_u32..1_000 {
        let candidate = if attempt == 1 {
            dir.join(&base_filename)
        } else {
            dir.join(format!("{stem}-{attempt}.{}", format.extension()))
        };

        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                file.write_all(body.as_bytes())?;
                file.sync_all()?;
                return Ok(candidate);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err.into()),
        }
    }

    // Fallback overwrite if 1,000 exports somehow occurred within the exact same second
    let fallback_path = dir.join(&base_filename);
    let mut file = File::create(&fallback_path)?;
    file.write_all(body.as_bytes())?;
    file.sync_all()?;
    Ok(fallback_path)
}
