use crate::{StorageError, StorageResult, paths::AppPaths};
use atomic_write_file::AtomicWriteFile;
use chrono::Local;
use outspike_core::{
    export::{
        ExportFormat, build_scoped_export_filename, serialize_outliers_csv,
        serialize_outliers_json, write_outliers_json_to,
    },
    models::VideoOutlier,
};
use std::{
    fs::OpenOptions,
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

/// Writes an arbitrary UTF-8 export payload atomically to an explicit file path (such as a path chosen via Save Panel).
pub fn write_text_export_to_path(dest_path: &Path, body: &str) -> StorageResult<()> {
    if let Some(parent) = dest_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = AtomicWriteFile::open(dest_path)?;
    file.write_all(body.as_bytes())?;
    file.commit()?;
    Ok(())
}

/// Writes an arbitrary UTF-8 export payload (such as `.md`, `.json`, or `.csv`) into `paths.downloads_dir()`
/// using collision-resistant `OpenOptions::create_new(true)`.
pub fn write_text_export_file(
    paths: &AppPaths,
    scope: &str,
    extension: &str,
    body: &str,
) -> StorageResult<PathBuf> {
    let dir = paths.downloads_dir();
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
    }

    let clean_ext: String = extension
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let ext = if clean_ext.is_empty() {
        "txt"
    } else {
        clean_ext.as_str()
    };

    let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let base_filename = build_scoped_export_filename(scope, ext, &ts);
    let stem = base_filename
        .strip_suffix(&format!(".{ext}"))
        .unwrap_or("outspike-export");

    for attempt in 1_u32..1_000 {
        let candidate = if attempt == 1 {
            dir.join(&base_filename)
        } else {
            dir.join(format!("{stem}-{attempt}.{ext}"))
        };
        if candidate.parent() != Some(dir.as_path()) {
            return Err(StorageError::Validation(
                "Resolved export filename escaped target downloads directory".to_owned(),
            ));
        }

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

    let fallback_path = dir.join(&base_filename);
    if fallback_path.parent() != Some(dir.as_path()) {
        return Err(StorageError::Validation(
            "Resolved export filename escaped target downloads directory".to_owned(),
        ));
    }
    write_text_export_to_path(&fallback_path, body)?;
    Ok(fallback_path)
}

/// Writes the serialized outlier export directly to an explicit file path (such as a path chosen via `NSSavePanel`).
pub fn write_outlier_export_to_path(
    dest_path: &Path,
    format: ExportFormat,
    outliers: &[Arc<VideoOutlier>],
) -> StorageResult<()> {
    if format == ExportFormat::Json {
        if let Some(parent) = dest_path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = AtomicWriteFile::open(dest_path)?;
        {
            let mut buf = io::BufWriter::with_capacity(64 * 1024, &mut file);
            write_outliers_json_to(outliers, &mut buf)?;
            buf.flush()?;
        }
        file.commit()?;
        return Ok(());
    }
    let body = serialize_outlier_export_body(format, outliers)?;
    write_text_export_to_path(dest_path, &body)
}

/// Writes the filtered outlier list as `.json` or `.csv` into `paths.downloads_dir()`,
/// returning the final written file path.
pub fn write_outlier_export_file(
    paths: &AppPaths,
    scope: &str,
    format: ExportFormat,
    outliers: &[Arc<VideoOutlier>],
) -> StorageResult<PathBuf> {
    let body = serialize_outlier_export_body(format, outliers)?;
    write_text_export_file(paths, scope, format.extension(), &body)
}
