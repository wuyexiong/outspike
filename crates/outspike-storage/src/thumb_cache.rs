use crate::{
    StorageError, StorageResult,
    paths::{AppPaths, storyboard_sheet_path_in, thumb_file_path_in},
};
use outspike_core::models::VideoOutlier;
use std::{
    collections::HashSet,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use ureq::Agent;

const MAX_THUMBNAIL_BYTES: usize = 10 * 1024 * 1024; // 10 MiB safety ceiling
const DEFAULT_CONCURRENCY: usize = 6;
static THUMB_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn validate_http_image_url(raw_url: &str, label: &str) -> StorageResult<()> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(StorageError::Validation(format!(
            "{label} URL must not be empty"
        )));
    }
    let bytes = trimmed.as_bytes();
    let is_http = (bytes.len() > 8 && bytes[..8].eq_ignore_ascii_case(b"https://"))
        || (bytes.len() > 7 && bytes[..7].eq_ignore_ascii_case(b"http://"));
    if !is_http {
        return Err(StorageError::Validation(format!(
            "{label} URL must use http:// or https://"
        )));
    }
    Ok(())
}

fn with_path_singleflight<T>(dst: &Path, f: impl FnOnce() -> T) -> T {
    use std::collections::HashMap;
    use std::sync::LazyLock;

    static IN_FLIGHT: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    let path_lock = {
        let mut table = IN_FLIGHT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(
            table
                .entry(dst.to_path_buf())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    };

    let path_guard = path_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let out = f();
    drop(path_guard);

    let mut table = IN_FLIGHT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // `table` holds 1 strong ref and `path_lock` holds 1 strong ref -> no waiters queued
    if Arc::strong_count(&path_lock) <= 2 {
        table.remove(dst);
    }
    out
}

/// Downloads a single video thumbnail through the proxied `ureq::Agent` and commits it atomically
/// to `<thumb_dir>/<video_id>.jpg`, returning its local `PathBuf`.
/// Returns immediately without network I/O if a non-empty cached file already exists, and coalesces
/// concurrent duplicate requests targeting the same destination file.
pub fn fetch_or_cache_thumbnail(
    agent: &Agent,
    thumb_dir: &Path,
    video_id: &str,
    thumbnail_url: &str,
) -> StorageResult<PathBuf> {
    let dst = thumb_file_path_in(thumb_dir, video_id).ok_or_else(|| {
        StorageError::Validation(format!(
            "Invalid video_id for thumbnail cache: '{video_id}'"
        ))
    })?;

    if let Ok(meta) = std::fs::metadata(&dst)
        && meta.is_file()
        && meta.len() > 0
    {
        return Ok(dst);
    }

    validate_http_image_url(thumbnail_url, "Thumbnail")?;

    with_path_singleflight(&dst, || {
        if let Ok(meta) = std::fs::metadata(&dst)
            && meta.is_file()
            && meta.len() > 0
        {
            return Ok(dst.clone());
        }

        let resp = agent
            .get(thumbnail_url)
            .header("Accept", "image/jpeg,image/webp,image/*,*/*;q=0.8")
            .call()
            .map_err(|e| StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: e.to_string(),
            })?;

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: format!("HTTP {status} from {thumbnail_url}"),
            });
        }

        let bytes = resp
            .into_body()
            .with_config()
            .limit(MAX_THUMBNAIL_BYTES as u64)
            .read_to_vec()
            .map_err(|e| StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: e.to_string(),
            })?;

        if bytes.is_empty() {
            return Err(StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: "Empty image payload".to_owned(),
            });
        }

        write_thumbnail_bytes_atomic(&dst, &bytes)?;
        Ok(dst.clone())
    })
}

/// Downloads a single YouTube Storyboard sprite sheet through the proxied `ureq::Agent` and commits it
/// atomically to `<sb_dir>/<video_id>_s<sheet_index>.jpg`. Returns immediately from disk cache if present,
/// and coalesces rapid hover sweeps targeting the same sprite sheet onto a single HTTP download.
pub fn fetch_or_cache_storyboard_sheet(
    agent: &Agent,
    sb_dir: &Path,
    video_id: &str,
    sheet_index: u32,
    sheet_url: &str,
) -> StorageResult<PathBuf> {
    let dst = storyboard_sheet_path_in(sb_dir, video_id, sheet_index).ok_or_else(|| {
        StorageError::Validation(format!(
            "Invalid video_id for storyboard cache: '{video_id}'"
        ))
    })?;

    if let Ok(meta) = std::fs::metadata(&dst)
        && meta.is_file()
        && meta.len() > 0
    {
        return Ok(dst);
    }

    validate_http_image_url(sheet_url, "Storyboard sheet")?;

    with_path_singleflight(&dst, || {
        if let Ok(meta) = std::fs::metadata(&dst)
            && meta.is_file()
            && meta.len() > 0
        {
            return Ok(dst.clone());
        }

        let resp = agent
            .get(sheet_url)
            .header("Accept", "image/jpeg,image/webp,image/*,*/*;q=0.8")
            .call()
            .map_err(|e| StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: e.to_string(),
            })?;

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: format!("HTTP {status} from storyboard sheet {sheet_url}"),
            });
        }

        let bytes = resp
            .into_body()
            .with_config()
            .limit(MAX_THUMBNAIL_BYTES as u64)
            .read_to_vec()
            .map_err(|e| StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: e.to_string(),
            })?;

        if bytes.is_empty() {
            return Err(StorageError::ThumbnailDownload {
                video_id: video_id.to_owned(),
                message: "Empty storyboard sheet payload".to_owned(),
            });
        }

        write_thumbnail_bytes_atomic(&dst, &bytes)?;
        Ok(dst.clone())
    })
}

/// Atomically writes raw image bytes to `<dst>` via a same-directory temporary file and `rename`,
/// guaranteeing readers never observe partial files without paying double hardware `fsync` barriers
/// on every regenerable 25 KB thumbnail.
pub fn write_thumbnail_bytes_atomic(dst: &Path, bytes: &[u8]) -> StorageResult<()> {
    let parent = dst.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(dir) = parent
        && !dir.exists()
    {
        std::fs::create_dir_all(dir)?;
    }
    let seq = THUMB_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = dst
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("thumb.bin");
    let tmp_name = format!(".{file_name}.{pid}.{seq}.tmp");
    let tmp_path = parent.map_or_else(|| PathBuf::from(&tmp_name), |d| d.join(&tmp_name));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        drop(file);
        std::fs::rename(&tmp_path, dst)
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

/// Downloads missing thumbnails concurrently using bounded OS worker threads sharing `&Agent` (zero `tokio`),
/// populating `local_thumb_path` on every succeeded `VideoOutlier` and skipping OS thread creation when
/// all items are already warm on disk.
pub fn cache_thumbnails_concurrently(
    agent: &Agent,
    thumb_dir: &Path,
    outliers: &mut [Arc<VideoOutlier>],
    max_workers: usize,
) -> Vec<(String, PathBuf)> {
    if outliers.is_empty() {
        return Vec::new();
    }
    if !thumb_dir.exists() {
        let _ = std::fs::create_dir_all(thumb_dir);
    }

    // Single `read_dir` pass hydrates already-cached thumbnails first so warm scans spawn 0 threads.
    hydrate_existing_local_thumbnails(thumb_dir, outliers);

    let mut summary = Vec::with_capacity(outliers.len());
    let mut jobs: Vec<(usize, String, String)> = Vec::new();
    for (idx, item) in outliers.iter().enumerate() {
        if let Some(ref existing) = item.local_thumb_path {
            summary.push((item.video_id.clone(), existing.clone()));
        } else {
            jobs.push((idx, item.video_id.clone(), item.thumbnail_url.clone()));
        }
    }

    if jobs.is_empty() {
        return summary;
    }

    let worker_count = max_workers.clamp(1, 16).min(jobs.len());
    let queue = Mutex::new(jobs.into_iter());
    let completed: Mutex<Vec<(usize, String, PathBuf)>> =
        Mutex::new(Vec::with_capacity(worker_count * 4));

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let queue_ref = &queue;
            let completed_ref = &completed;
            scope.spawn(move || {
                loop {
                    let next_job = queue_ref.lock().ok().and_then(|mut q| q.next());
                    let Some((idx, vid, url)) = next_job else {
                        break;
                    };
                    if let Ok(path) = fetch_or_cache_thumbnail(agent, thumb_dir, &vid, &url)
                        && let Ok(mut done) = completed_ref.lock()
                    {
                        done.push((idx, vid, path));
                    }
                }
            });
        }
    });

    let mut results = completed.into_inner().unwrap_or_default();
    results.sort_by_key(|(idx, _, _)| *idx);

    for (idx, vid, path) in results {
        if let Some(slot) = outliers.get_mut(idx) {
            Arc::make_mut(slot).local_thumb_path = Some(path.clone());
        }
        summary.push((vid, path));
    }
    summary
}

/// Convenience wrapper using the default 6-worker concurrency pool.
pub fn populate_outlier_thumbnails(
    agent: &Agent,
    thumb_dir: &Path,
    outliers: &mut [Arc<VideoOutlier>],
) -> Vec<(String, PathBuf)> {
    cache_thumbnails_concurrently(agent, thumb_dir, outliers, DEFAULT_CONCURRENCY)
}

fn scan_existing_thumb_filenames(thumb_dir: &Path) -> HashSet<String> {
    let Ok(entries) = std::fs::read_dir(thumb_dir) else {
        return HashSet::new();
    };
    let mut names = HashSet::new();
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
            && meta.len() > 0
            && let Some(name) = entry.file_name().to_str()
        {
            names.insert(name.to_owned());
        }
    }
    names
}

/// Attaches existing on-disk cached thumbnail paths (`<thumb_dir>/<video_id>.jpg`) onto owned
/// `[VideoOutlier]` slices via a single `read_dir` pass before wrapping in `Arc`.
pub fn hydrate_existing_local_thumbnails_plain(thumb_dir: &Path, outliers: &mut [VideoOutlier]) {
    if outliers.is_empty() {
        return;
    }
    if outliers.len() <= 2 {
        for item in outliers {
            let already_valid = item
                .local_thumb_path
                .as_ref()
                .and_then(|p| std::fs::metadata(p).ok())
                .is_some_and(|m| m.is_file() && m.len() > 0);
            if already_valid {
                continue;
            }
            if let Some(candidate) = thumb_file_path_in(thumb_dir, &item.video_id)
                && let Ok(meta) = std::fs::metadata(&candidate)
                && meta.is_file()
                && meta.len() > 0
            {
                item.local_thumb_path = Some(candidate);
            } else {
                item.local_thumb_path = None;
            }
        }
        return;
    }

    let present = scan_existing_thumb_filenames(thumb_dir);
    for item in outliers {
        if let Some(ref existing) = item.local_thumb_path {
            let still_valid = if existing.parent() == Some(thumb_dir) {
                existing
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| present.contains(n))
            } else {
                std::fs::metadata(existing).is_ok_and(|m| m.is_file() && m.len() > 0)
            };
            if still_valid {
                continue;
            }
            item.local_thumb_path = None;
        }
        if let Some(candidate) = thumb_file_path_in(thumb_dir, &item.video_id)
            && candidate
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| present.contains(n))
        {
            item.local_thumb_path = Some(candidate);
        }
    }
}

/// Attaches existing on-disk cached thumbnail paths (`<thumb_dir>/<video_id>.jpg`) without network I/O,
/// using a single `read_dir` scan for batches instead of `O(N)` individual `stat` syscalls.
pub fn hydrate_existing_local_thumbnails(thumb_dir: &Path, outliers: &mut [Arc<VideoOutlier>]) {
    if outliers.is_empty() {
        return;
    }
    if outliers.len() <= 2 {
        for slot in outliers {
            let already_valid = slot
                .local_thumb_path
                .as_ref()
                .and_then(|p| std::fs::metadata(p).ok())
                .is_some_and(|m| m.is_file() && m.len() > 0);
            if already_valid {
                continue;
            }
            if let Some(candidate) = thumb_file_path_in(thumb_dir, &slot.video_id)
                && let Ok(meta) = std::fs::metadata(&candidate)
                && meta.is_file()
                && meta.len() > 0
            {
                Arc::make_mut(slot).local_thumb_path = Some(candidate);
            } else if slot.local_thumb_path.is_some() {
                Arc::make_mut(slot).local_thumb_path = None;
            }
        }
        return;
    }

    let present = scan_existing_thumb_filenames(thumb_dir);
    for slot in outliers {
        if let Some(ref existing) = slot.local_thumb_path {
            let still_valid = if existing.parent() == Some(thumb_dir) {
                existing
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| present.contains(n))
            } else {
                std::fs::metadata(existing).is_ok_and(|m| m.is_file() && m.len() > 0)
            };
            if still_valid {
                continue;
            }
        }
        if let Some(candidate) = thumb_file_path_in(thumb_dir, &slot.video_id)
            && candidate
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| present.contains(n))
        {
            Arc::make_mut(slot).local_thumb_path = Some(candidate);
        } else if slot.local_thumb_path.is_some() {
            Arc::make_mut(slot).local_thumb_path = None;
        }
    }
}

fn sum_flat_dir_bytes(dir: &Path) -> u64 {
    let mut bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    bytes
}

/// Measures combined disk usage (in bytes) of the SQLite database (+ `-wal`/`-shm`), thumbnail cache,
/// and sibling storyboard cache directory.
pub fn measure_local_cache_bytes(db_path: &Path, thumb_dir: &Path) -> u64 {
    let mut total: u64 = 0;
    for suffix in ["", "-wal", "-shm"] {
        let candidate = if suffix.is_empty() {
            db_path.to_path_buf()
        } else {
            let mut os = db_path.as_os_str().to_os_string();
            os.push(suffix);
            PathBuf::from(os)
        };
        if let Ok(meta) = std::fs::metadata(candidate)
            && meta.is_file()
        {
            total = total.saturating_add(meta.len());
        }
    }
    total = total.saturating_add(sum_flat_dir_bytes(thumb_dir));
    if let Some(cache_parent) = thumb_dir.parent() {
        let sb_dir = cache_parent.join("storyboards");
        if sb_dir != thumb_dir {
            total = total.saturating_add(sum_flat_dir_bytes(&sb_dir));
        }
    }
    total
}

/// Measures total local cache bytes across `sqlite_db_path()`, `thumb_cache_dir()`, and `storyboard_cache_dir()`.
pub fn measure_app_cache_bytes(paths: &AppPaths) -> u64 {
    measure_local_cache_bytes(&paths.sqlite_db_path(), &paths.thumb_cache_dir())
}

/// Removes all cached `.jpg` thumbnail files inside `thumb_dir`, returning the count of removed files.
pub fn clear_thumbnail_cache_dir(thumb_dir: &Path) -> StorageResult<usize> {
    if !thumb_dir.exists() {
        return Ok(0);
    }
    let mut removed = 0usize;
    for entry in std::fs::read_dir(thumb_dir)? {
        let entry = entry?;
        if entry.file_type().is_ok_and(|ft| ft.is_file()) {
            std::fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}
