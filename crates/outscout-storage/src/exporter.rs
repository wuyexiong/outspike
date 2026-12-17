use crate::{StorageResult, paths::AppPaths};
use atomic_write_file::AtomicWriteFile;
use chrono::Local;
use outscout_core::{
    export::{
        ExportFormat, build_export_filename, serialize_outliers_csv, serialize_outliers_json,
    },
    models::VideoOutlier,
};
use std::{io::Write as _, path::PathBuf, sync::Arc};

/// Atomically writes the filtered outlier list as `.json` or `.csv` into `paths.downloads_dir()`,
/// returning the final written file path.
pub fn write_outlier_export_file(
    paths: &AppPaths,
    scope: &str,
    format: ExportFormat,
    outliers: &[Arc<VideoOutlier>],
) -> StorageResult<PathBuf> {
    let dir = paths.downloads_dir();
    std::fs::create_dir_all(&dir)?;

    let ts = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let base_filename = build_export_filename(scope, format, &ts);
    let mut dest_path = dir.join(&base_filename);

    // Avoid overwriting if user triggers two exports within the same second
    if dest_path.exists() {
        let stem = base_filename
            .strip_suffix(&format!(".{}", format.extension()))
            .unwrap_or("outscout-export");
        for n in 2_u32..1_000 {
            let candidate = dir.join(format!("{stem}-{n}.{}", format.extension()));
            if !candidate.exists() {
                dest_path = candidate;
                break;
            }
        }
    }

    let body = match format {
        ExportFormat::Json => serialize_outliers_json(outliers)?,
        ExportFormat::Csv => serialize_outliers_csv(outliers),
    };

    let mut file = AtomicWriteFile::open(&dest_path)?;
    file.write_all(body.as_bytes())?;
    file.commit()?;

    Ok(dest_path)
}
