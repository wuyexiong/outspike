//! Bounded LRU image cache for high-volume dynamic thumbnails in GPUI.
//!
//! GPUI's default global asset cache (`App::loading_assets`, used by bare `gpui::img(path)`)
//! has no capacity cap or eviction policy -- it is designed for small, fixed static UI assets.
//! Dynamic scrollable lists and detail previews MUST bind a scoped `Entity<BoundedImageCache>`
//! that:
//! 1. Decodes & aspect-preserves downscaled local images on GPUI's background executor before
//!    converting to BGRA `RenderImage` (preventing 1280x720 = 3.52 MiB bitmaps per grid card).
//! 2. Enforces strict LRU caps on both entry count and total decoded pixel bytes.
//! 3. Explicitly calls `cx.drop_image(...)` on every eviction, manual clear, and entity release
//!    so both CPU pixel buffers and GPU sprite atlas textures (Metal / DirectX / Vulkan) are
//!    reclaimed deterministically.

use gpui_kit::{
    App, AppContext as _, Asset as _, AssetLogger, Context, Entity, EntityId, ImageAssetLoader,
    ImageCache, ImageCacheError, RenderImage, Resource, Task, WeakEntity, Window,
};
use image::{
    DynamicImage, Frame, ImageDecoder as _, ImageFormat, ImageReader, imageops::FilterType,
};
use outspike_core::retention::StoryboardFrameRef;
use outspike_storage::thumb_cache::write_thumbnail_bytes_atomic;
use smallvec::SmallVec;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::{self, Cursor, Read as _},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

/// Upper bound on local thumbnail file size read into memory before decoding (16 MiB).
const MAX_LOCAL_IMAGE_BYTES: u64 = 16 * 1024 * 1024;

/// Default entry cap for the virtualized center Radar Grid & Compact Table (~40-80 items + overscan on 4K).
pub const GRID_THUMB_MAX_ENTRIES: usize = 96;
/// Default decoded BGRA CPU memory cap for the virtualized center Radar Grid (96 MiB).
pub const GRID_THUMB_MAX_BYTES: usize = 96 * 1024 * 1024;
/// Default max decode dimensions for grid cards (640x360 for 16:9 -> 0.88 MiB vs 3.52 MiB at 720p).
pub const GRID_THUMB_MAX_DECODE_DIMS: (u32, u32) = (640, 480);

/// Entry cap for dense multi-card Creator Lab Packaging Wall (up to 50 tiles) & Swipe Library thumbnails.
pub const WALL_SWIPE_THUMB_MAX_ENTRIES: usize = 128;
/// Decoded BGRA CPU memory cap for Packaging Wall & Swipe Library thumbnails (36 MiB).
pub const WALL_SWIPE_THUMB_MAX_BYTES: usize = 36 * 1024 * 1024;
/// Max decode dimensions for Packaging Wall (108px tall) & Swipe Library (160x90) thumbnails.
pub const WALL_SWIPE_THUMB_MAX_DECODE_DIMS: (u32, u32) = (360, 202);

/// Default entry cap for the right-hand Inspector preview (active video + 3 recent hops).
pub const INSPECTOR_THUMB_MAX_ENTRIES: usize = 4;
/// Default decoded BGRA CPU memory cap for the Inspector preview (16 MiB).
pub const INSPECTOR_THUMB_MAX_BYTES: usize = 16 * 1024 * 1024;
/// Default max decode dimensions for the Inspector "Full HD" legibility audit stage.
pub const INSPECTOR_THUMB_MAX_DECODE_DIMS: (u32, u32) = (1280, 720);

/// Entry cap for Storyboard hover preview tiles in the Inspector film-study strip.
pub const STORYBOARD_FRAME_MAX_ENTRIES: usize = 16;
/// Decoded BGRA CPU memory cap for Storyboard hover preview tiles (4 MiB).
pub const STORYBOARD_FRAME_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Max decode dimensions for Storyboard hover preview tiles (320x180).
pub const STORYBOARD_FRAME_MAX_DECODE_DIMS: (u32, u32) = (320, 180);

/// Capacity and decode-resolution budget for a [`BoundedImageCache`] instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundedImageCacheConfig {
    /// Maximum number of entries (loaded + in-flight) retained in the LRU cache.
    pub max_entries: usize,
    /// Maximum total decoded BGRA pixel bytes retained in CPU RAM.
    pub max_bytes: usize,
    /// Optional `(max_width, max_height)` bounding box for aspect-preserving downscaling
    /// on the background thread prior to BGRA conversion.
    pub max_decode_dims: Option<(u32, u32)>,
}

impl BoundedImageCacheConfig {
    /// Preset for the virtualized Radar Grid (`48` entries, `48 MiB`, `640x480` decode cap).
    pub const fn grid_thumbnails() -> Self {
        Self {
            max_entries: GRID_THUMB_MAX_ENTRIES,
            max_bytes: GRID_THUMB_MAX_BYTES,
            max_decode_dims: Some(GRID_THUMB_MAX_DECODE_DIMS),
        }
    }

    /// Preset for the right-hand Teardown Inspector (`4` entries, `16 MiB`, `1280x720` HD cap).
    pub const fn inspector_preview() -> Self {
        Self {
            max_entries: INSPECTOR_THUMB_MAX_ENTRIES,
            max_bytes: INSPECTOR_THUMB_MAX_BYTES,
            max_decode_dims: Some(INSPECTOR_THUMB_MAX_DECODE_DIMS),
        }
    }

    /// Preset for Inspector Storyboard hover tiles (`16` entries, `4 MiB`, `320x180` cap).
    pub const fn storyboard_frames() -> Self {
        Self {
            max_entries: STORYBOARD_FRAME_MAX_ENTRIES,
            max_bytes: STORYBOARD_FRAME_MAX_BYTES,
            max_decode_dims: Some(STORYBOARD_FRAME_MAX_DECODE_DIMS),
        }
    }

    /// Preset for Creator Lab 50-upload Packaging Wall & Swipe Library (`128` entries, `36 MiB`, `360x202` cap).
    pub const fn wall_and_swipe_thumbnails() -> Self {
        Self {
            max_entries: WALL_SWIPE_THUMB_MAX_ENTRIES,
            max_bytes: WALL_SWIPE_THUMB_MAX_BYTES,
            max_decode_dims: Some(WALL_SWIPE_THUMB_MAX_DECODE_DIMS),
        }
    }

    fn sanitized(self) -> Self {
        Self {
            max_entries: self.max_entries.max(1),
            max_bytes: self.max_bytes.max(1),
            max_decode_dims: self.max_decode_dims.map(|(w, h)| (w.max(1), h.max(1))),
        }
    }
}

enum EntryState {
    Loading { waiting_views: HashSet<EntityId> },
    Loaded(Result<Arc<RenderImage>, ImageCacheError>),
}

struct CacheEntry {
    load_id: u64,
    decoded_bytes: usize,
    state: EntryState,
    /// Retained outside `EntryState` so `finish_load` never drops the task while it is completing,
    /// while eviction or `clear()` drops `_task` and cancels any still-running background decode.
    _task: Option<Task<()>>,
}

/// Scoped, bounded LRU [`ImageCache`] that downscales local thumbnails off the UI thread and
/// explicitly drops evicted/cleared/released images from GPUI's GPU sprite atlas.
pub struct BoundedImageCache {
    config: BoundedImageCacheConfig,
    weak_self: WeakEntity<Self>,
    next_load_id: u64,
    total_bytes: usize,
    /// Resources requested during the active (or most recently completed) window paint pass,
    /// protected from intra-frame Belady domino eviction when a single frame mounts `> max_entries`.
    frame_touched: HashSet<Resource>,
    in_frame_pass: bool,
    /// Oldest key at the front; most-recently-used key at the back.
    lru_order: VecDeque<Resource>,
    entries: HashMap<Resource, CacheEntry>,
}

impl BoundedImageCache {
    /// Creates a new bounded image cache entity with automatic GPU texture cleanup on release.
    pub fn new(config: BoundedImageCacheConfig, cx: &mut App) -> Entity<Self> {
        let sanitized = config.sanitized();
        let entity = cx.new(|cx| Self {
            config: sanitized,
            weak_self: cx.weak_entity(),
            next_load_id: 0,
            total_bytes: 0,
            frame_touched: HashSet::with_capacity(sanitized.max_entries),
            in_frame_pass: false,
            lru_order: VecDeque::with_capacity(sanitized.max_entries),
            entries: HashMap::with_capacity(sanitized.max_entries),
        });
        cx.observe_release(&entity, |cache, cx| {
            cache.drop_all_entries(None, cx);
        })
        .detach();
        entity
    }

    /// Returns the cache's active capacity and downscale configuration.
    pub const fn config(&self) -> BoundedImageCacheConfig {
        self.config
    }

    /// Returns the total number of tracked entries (loaded + in-flight).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no entries are cached.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the number of successfully decoded images currently resident in CPU RAM.
    pub fn loaded_image_count(&self) -> usize {
        self.entries
            .values()
            .filter(|e| matches!(e.state, EntryState::Loaded(Ok(_))))
            .count()
    }

    /// Returns total decoded BGRA pixel bytes currently resident in CPU RAM.
    pub const fn total_decoded_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Returns whether `resource` is currently tracked by this cache.
    pub fn contains(&self, resource: &Resource) -> bool {
        self.entries.contains_key(resource)
    }

    /// Returns a cloned handle to a loaded `RenderImage` if present (useful for diagnostics/tests).
    pub fn get_loaded(&self, resource: &Resource) -> Option<Arc<RenderImage>> {
        match self.entries.get(resource) {
            Some(CacheEntry {
                state: EntryState::Loaded(Ok(image)),
                ..
            }) => Some(Arc::clone(image)),
            _ => None,
        }
    }

    /// Clears every entry immediately, cancelling in-flight loads and dropping all GPU textures.
    pub fn clear(&mut self, window: &mut Window, cx: &mut App) {
        self.drop_all_entries(Some(window), cx);
    }

    /// Removes a single resource from the cache and drops its GPU texture if loaded.
    pub fn remove(&mut self, resource: &Resource, window: &mut Window, cx: &mut App) {
        self.frame_touched.remove(resource);
        self.lru_order.retain(|item| item != resource);
        if let Some(entry) = self.entries.remove(resource) {
            self.total_bytes = self.total_bytes.saturating_sub(entry.decoded_bytes);
            if let EntryState::Loaded(Ok(image)) = entry.state {
                cx.drop_image(image, Some(window));
            }
        }
    }

    fn drop_all_entries(&mut self, mut window: Option<&mut Window>, cx: &mut App) {
        self.frame_touched.clear();
        self.in_frame_pass = false;
        self.lru_order.clear();
        self.total_bytes = 0;
        let drained = std::mem::take(&mut self.entries);
        for (_, entry) in drained {
            if let EntryState::Loaded(Ok(image)) = entry.state {
                cx.drop_image(image, window.as_deref_mut());
            }
        }
    }

    fn touch(&mut self, resource: &Resource) {
        if let Some(pos) = self.lru_order.iter().position(|item| item == resource)
            && pos + 1 != self.lru_order.len()
            && let Some(key) = self.lru_order.remove(pos)
        {
            self.lru_order.push_back(key);
        }
    }

    fn record_frame_touch(&mut self, resource: &Resource, cx: &mut App) {
        if !self.in_frame_pass {
            self.frame_touched.clear();
            self.in_frame_pass = true;
            let weak_self = self.weak_self.clone();
            cx.defer(move |cx| {
                let _ = weak_self.update(cx, |cache, cx| {
                    cache.in_frame_pass = false;
                    cache.evict_over_budget(None, None, cx);
                });
            });
        }
        self.frame_touched.insert(resource.clone());
    }

    fn evict_over_budget(
        &mut self,
        protected: Option<&Resource>,
        mut window: Option<&mut Window>,
        cx: &mut App,
    ) {
        while self.entries.len() > self.config.max_entries
            || self.total_bytes > self.config.max_bytes
        {
            let candidate_pos = self.lru_order.iter().position(|key| {
                protected.is_none_or(|p| p != key) && !self.frame_touched.contains(key)
            });
            let Some(pos) = candidate_pos else {
                break;
            };
            let Some(victim_key) = self.lru_order.remove(pos) else {
                break;
            };
            if let Some(entry) = self.entries.remove(&victim_key) {
                self.total_bytes = self.total_bytes.saturating_sub(entry.decoded_bytes);
                if let EntryState::Loaded(Ok(image)) = entry.state {
                    cx.drop_image(image, window.as_deref_mut());
                }
            }
        }
    }

    fn finish_load(
        &mut self,
        resource: &Resource,
        load_id: u64,
        result: Result<Arc<RenderImage>, ImageCacheError>,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.entries.get_mut(resource) else {
            return;
        };
        if entry.load_id != load_id {
            return;
        }

        let decoded_bytes = result
            .as_ref()
            .map_or(0, |img| render_image_byte_size(img.as_ref()));
        let prev_state = std::mem::replace(&mut entry.state, EntryState::Loaded(result));
        entry.decoded_bytes = decoded_bytes;
        self.total_bytes = self.total_bytes.saturating_add(decoded_bytes);

        let waiting_views = match prev_state {
            EntryState::Loading { waiting_views } => waiting_views,
            EntryState::Loaded(_) => HashSet::new(),
        };

        self.evict_over_budget(Some(resource), None, cx);

        for view_id in waiting_views {
            App::notify(cx, view_id);
        }
    }

    fn start_load(&mut self, resource: &Resource, view_id: EntityId, cx: &mut App) {
        self.next_load_id = self.next_load_id.wrapping_add(1);
        let load_id = self.next_load_id;
        let max_dims = self.config.max_decode_dims;
        let max_entry_bytes = self.config.max_bytes;
        let weak_self = self.weak_self.clone();
        let resource_owned = resource.clone();

        let bg_task = match resource {
            Resource::Path(path) => {
                let path = Arc::clone(path);
                let svg_renderer = cx.svg_renderer();
                cx.background_executor().spawn(async move {
                    decode_local_image_bounded_with_budget(
                        &path,
                        max_dims,
                        max_entry_bytes,
                        &svg_renderer,
                    )
                })
            }
            Resource::Uri(_) | Resource::Embedded(_) => {
                let future = AssetLogger::<ImageAssetLoader>::load(resource.clone(), cx);
                cx.background_executor().spawn(future)
            }
        };

        let key_for_commit = resource_owned.clone();
        let fg_task = cx.spawn(async move |cx| {
            let outcome = bg_task.await;
            let _ = weak_self.update(cx, |cache, cx| {
                cache.finish_load(&key_for_commit, load_id, outcome, cx);
            });
        });

        let mut waiting_views = HashSet::with_capacity(2);
        waiting_views.insert(view_id);

        self.entries.insert(
            resource_owned.clone(),
            CacheEntry {
                load_id,
                decoded_bytes: 0,
                state: EntryState::Loading { waiting_views },
                _task: Some(fg_task),
            },
        );
        self.lru_order.push_back(resource_owned);
    }
}

impl ImageCache for BoundedImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let view_id = window.current_view();
        self.record_frame_touch(resource, cx);

        if let Some(entry) = self.entries.get_mut(resource) {
            let (out, should_promote) = match &mut entry.state {
                EntryState::Loading { waiting_views } => {
                    waiting_views.insert(view_id);
                    (None, true)
                }
                EntryState::Loaded(Ok(img)) => (Some(Ok(Arc::clone(img))), true),
                // Do not promote failed entries to MRU so transient decode/read errors age out naturally.
                EntryState::Loaded(Err(err)) => (Some(Err(err.clone())), false),
            };
            if should_promote {
                self.touch(resource);
            }
            return out;
        }

        self.start_load(resource, view_id, cx);
        self.evict_over_budget(Some(resource), Some(window), cx);
        None
    }
}

/// Computes total decoded BGRA pixel bytes owned by a `RenderImage` across all frames.
pub fn render_image_byte_size(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .filter_map(|ix| image.as_bytes(ix).map(<[u8]>::len))
        .sum()
}

/// Upper bound on decoded bitmap width/height and intermediate allocation (64 MiB) to defeat decompression bombs.
const MAX_DECODE_DIMENSION_PX: u32 = 8_192;
const MAX_DECODE_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

fn strict_image_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIMENSION_PX);
    limits.max_image_height = Some(MAX_DECODE_DIMENSION_PX);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    limits
}

/// Reads and decodes a local image file, optionally downscaling it on the calling background
/// thread to fit within `max_dims` (preserving aspect ratio) before BGRA conversion.
pub fn decode_local_image_bounded(
    path: &Path,
    max_dims: Option<(u32, u32)>,
    svg_renderer: &gpui_kit::SvgRenderer,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    decode_local_image_bounded_with_budget(
        path,
        max_dims,
        usize::try_from(MAX_DECODE_ALLOC_BYTES).unwrap_or(usize::MAX),
        svg_renderer,
    )
}

fn decode_local_image_bounded_with_budget(
    path: &Path,
    max_dims: Option<(u32, u32)>,
    max_decoded_bytes: usize,
    svg_renderer: &gpui_kit::SvgRenderer,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    let bytes = read_local_image_capped(path, MAX_LOCAL_IMAGE_BYTES)?;
    decode_bytes_bounded(&bytes, max_dims, max_decoded_bytes, svg_renderer)
}

fn read_local_image_capped(path: &Path, max_bytes: u64) -> Result<Vec<u8>, ImageCacheError> {
    let too_large = || {
        io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!(
                "thumbnail file {} exceeds {max_bytes} bytes",
                path.display()
            ),
        )
    };

    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("thumbnail path {} is not a regular file", path.display()),
        )
        .into());
    }
    if metadata.len() > max_bytes {
        return Err(too_large().into());
    }

    let file = fs::File::open(path)?;
    let capacity = usize::try_from(metadata.len()).unwrap_or(0);
    let mut bytes = Vec::with_capacity(capacity);
    file.take(max_bytes + 1).read_to_end(&mut bytes)?;
    if (bytes.len() as u64) > max_bytes {
        return Err(too_large().into());
    }
    Ok(bytes)
}

fn decode_bytes_bounded(
    bytes: &[u8],
    max_dims: Option<(u32, u32)>,
    max_decoded_bytes: usize,
    svg_renderer: &gpui_kit::SvgRenderer,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(ImageCacheError::from)?;
    reader.limits(strict_image_limits());

    if reader.format().is_none() {
        let rendered = svg_renderer
            .render_single_frame(bytes, 1.0)
            .map_err(ImageCacheError::from)?;
        let byte_size = render_image_byte_size(&rendered);
        if byte_size > max_decoded_bytes {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                format!("rendered SVG frame ({byte_size} bytes) exceeds cache budget ({max_decoded_bytes} bytes)"),
            )
            .into());
        }
        return Ok(rendered);
    }

    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut dynamic = DynamicImage::from_decoder(decoder)?;
    dynamic.apply_orientation(orientation);

    let resized = match max_dims {
        Some((max_w, max_h)) if dynamic.width() > max_w || dynamic.height() > max_h => {
            dynamic.resize(max_w, max_h, FilterType::Triangle)
        }
        _ => dynamic,
    };

    let mut rgba = resized.into_rgba8();
    if rgba.len() > max_decoded_bytes {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!(
                "decoded raster frame ({} bytes) exceeds cache budget ({max_decoded_bytes} bytes)",
                rgba.len()
            ),
        )
        .into());
    }
    // GPUI RenderImage expects BGRA pixel layout on all desktop backends.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }

    Ok(Arc::new(RenderImage::new(SmallVec::from_elem(
        Frame::new(rgba),
        1,
    ))))
}

type StoryboardSheetEntry = (PathBuf, u64, Arc<DynamicImage>);

static STORYBOARD_SHEET_CACHE: LazyLock<Mutex<VecDeque<StoryboardSheetEntry>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(2)));

fn load_or_decode_storyboard_sheet(
    sheet_path: &Path,
) -> Result<Arc<DynamicImage>, ImageCacheError> {
    let file_len = fs::metadata(sheet_path)?.len();
    {
        let guard = STORYBOARD_SHEET_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, cached_len, img)) = guard.iter().find(|(p, _, _)| p == sheet_path)
            && *cached_len == file_len
        {
            return Ok(Arc::clone(img));
        }
    }

    let bytes = read_local_image_capped(sheet_path, MAX_LOCAL_IMAGE_BYTES)?;
    let mut reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(ImageCacheError::from)?;
    reader.limits(strict_image_limits());
    let decoded = Arc::new(reader.decode()?);

    let mut guard = STORYBOARD_SHEET_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.retain(|(p, _, _)| p != sheet_path);
    if guard.len() >= 2 {
        guard.pop_front();
    }
    guard.push_back((sheet_path.to_path_buf(), file_len, Arc::clone(&decoded)));
    Ok(decoded)
}

/// Crops a single tile defined by [`StoryboardFrameRef`] out of a locally cached sprite sheet
/// on a background thread and commits it atomically to `dst_frame_path`.
/// Returns immediately without decoding if `dst_frame_path` already exists and is non-empty.
pub fn crop_storyboard_frame_to_disk(
    sheet_path: &Path,
    frame: &StoryboardFrameRef,
    dst_frame_path: &Path,
) -> Result<PathBuf, ImageCacheError> {
    if let Ok(meta) = fs::metadata(dst_frame_path)
        && meta.is_file()
        && meta.len() > 0
    {
        return Ok(dst_frame_path.to_path_buf());
    }

    let dynamic = load_or_decode_storyboard_sheet(sheet_path)?;
    let sheet_w = dynamic.width();
    let sheet_h = dynamic.height();
    if sheet_w == 0 || sheet_h == 0 || frame.frame_width == 0 || frame.frame_height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "storyboard sprite sheet or frame dimension is zero",
        )
        .into());
    }

    let crop_x = frame.x_px.min(sheet_w.saturating_sub(1));
    let crop_y = frame.y_px.min(sheet_h.saturating_sub(1));
    let crop_w = frame.frame_width.min(sheet_w.saturating_sub(crop_x)).max(1);
    let crop_h = frame
        .frame_height
        .min(sheet_h.saturating_sub(crop_y))
        .max(1);

    let tile = dynamic.crop_imm(crop_x, crop_y, crop_w, crop_h);
    let mut encoded = Cursor::new(Vec::with_capacity((crop_w * crop_h) as usize));
    tile.write_to(&mut encoded, ImageFormat::Png)?;
    write_thumbnail_bytes_atomic(dst_frame_path, &encoded.into_inner())
        .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(dst_frame_path.to_path_buf())
}

#[cfg(test)]
mod tests;
