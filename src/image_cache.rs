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
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader, imageops::FilterType};
use smallvec::SmallVec;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::{self, Cursor, Read as _},
    path::Path,
    sync::Arc,
};

/// Upper bound on local thumbnail file size read into memory before decoding (16 MiB).
const MAX_LOCAL_IMAGE_BYTES: u64 = 16 * 1024 * 1024;

/// Default entry cap for the virtualized center Radar Grid (~20-30 cards visible + overscan).
pub const GRID_THUMB_MAX_ENTRIES: usize = 48;
/// Default decoded BGRA CPU memory cap for the virtualized center Radar Grid (48 MiB).
pub const GRID_THUMB_MAX_BYTES: usize = 48 * 1024 * 1024;
/// Default max decode dimensions for grid cards (640x360 for 16:9 -> 0.88 MiB vs 3.52 MiB at 720p).
pub const GRID_THUMB_MAX_DECODE_DIMS: (u32, u32) = (640, 480);

/// Default entry cap for the right-hand Inspector preview (active video + 3 recent hops).
pub const INSPECTOR_THUMB_MAX_ENTRIES: usize = 4;
/// Default decoded BGRA CPU memory cap for the Inspector preview (16 MiB).
pub const INSPECTOR_THUMB_MAX_BYTES: usize = 16 * 1024 * 1024;
/// Default max decode dimensions for the Inspector "Full HD" legibility audit stage.
pub const INSPECTOR_THUMB_MAX_DECODE_DIMS: (u32, u32) = (1280, 720);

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
        self.lru_order.retain(|item| item != resource);
        if let Some(entry) = self.entries.remove(resource) {
            self.total_bytes = self.total_bytes.saturating_sub(entry.decoded_bytes);
            if let EntryState::Loaded(Ok(image)) = entry.state {
                cx.drop_image(image, Some(window));
            }
        }
    }

    fn drop_all_entries(&mut self, mut window: Option<&mut Window>, cx: &mut App) {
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

    fn evict_over_budget(
        &mut self,
        protected: Option<&Resource>,
        mut window: Option<&mut Window>,
        cx: &mut App,
    ) {
        while self.entries.len() > self.config.max_entries
            || self.total_bytes > self.config.max_bytes
        {
            let candidate_pos = self
                .lru_order
                .iter()
                .position(|key| protected.is_none_or(|p| p != key));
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
        let weak_self = self.weak_self.clone();
        let resource_owned = resource.clone();

        let bg_task = match resource {
            Resource::Path(path) => {
                let path = Arc::clone(path);
                let svg_renderer = cx.svg_renderer();
                cx.background_executor().spawn(async move {
                    decode_local_image_bounded(&path, max_dims, &svg_renderer)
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

        if let Some(entry) = self.entries.get_mut(resource) {
            let out = match &mut entry.state {
                EntryState::Loading { waiting_views } => {
                    waiting_views.insert(view_id);
                    None
                }
                EntryState::Loaded(result) => Some(result.clone()),
            };
            self.touch(resource);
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

/// Reads and decodes a local image file, optionally downscaling it on the calling background
/// thread to fit within `max_dims` (preserving aspect ratio) before BGRA conversion.
pub fn decode_local_image_bounded(
    path: &Path,
    max_dims: Option<(u32, u32)>,
    svg_renderer: &gpui_kit::SvgRenderer,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    let bytes = read_local_image_capped(path, MAX_LOCAL_IMAGE_BYTES)?;
    decode_bytes_bounded(&bytes, max_dims, svg_renderer)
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
    svg_renderer: &gpui_kit::SvgRenderer,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(ImageCacheError::from)?;

    if reader.format().is_none() {
        return svg_renderer
            .render_single_frame(bytes, 1.0)
            .map_err(Into::into);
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
    // GPUI RenderImage expects BGRA pixel layout on all desktop backends.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }

    Ok(Arc::new(RenderImage::new(SmallVec::from_elem(
        Frame::new(rgba),
        1,
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::path::PathBuf;

    fn write_solid_png(dir: &Path, name: &str, width: u32, height: u32, rgb: [u8; 3]) -> PathBuf {
        let path = dir.join(name);
        let img = RgbImage::from_pixel(width, height, Rgb(rgb));
        img.save_with_format(&path, ImageFormat::Png)
            .unwrap_or_else(|e| panic!("save fixture png {name}: {e}"));
        path
    }

    #[test]
    fn downscales_1280x720_to_640x360_preserving_aspect_and_4x_memory_reduction() {
        let tmp = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let hd_path = write_solid_png(tmp.path(), "hd.png", 1280, 720, [32, 128, 240]);
        let sd_path = write_solid_png(tmp.path(), "sd.png", 480, 360, [240, 128, 32]);

        let svg = gpui_kit::SvgRenderer::new(Arc::new(()));

        // Grid preset: 1280x720 -> 640x360 (921,600 bytes instead of 3,686,400 bytes)
        let grid_img = decode_local_image_bounded(&hd_path, Some(GRID_THUMB_MAX_DECODE_DIMS), &svg)
            .unwrap_or_else(|e| panic!("decode hd for grid: {e}"));
        let grid_sz = grid_img.size(0);
        assert_eq!(grid_sz.width.0, 640);
        assert_eq!(grid_sz.height.0, 360);
        assert_eq!(render_image_byte_size(&grid_img), 640 * 360 * 4);

        // Smaller 4:3 image (480x360) is NOT upscaled
        let sd_img = decode_local_image_bounded(&sd_path, Some(GRID_THUMB_MAX_DECODE_DIMS), &svg)
            .unwrap_or_else(|e| panic!("decode sd for grid: {e}"));
        assert_eq!(sd_img.size(0).width.0, 480);
        assert_eq!(sd_img.size(0).height.0, 360);

        // Inspector preset retains full 1280x720 legibility
        let insp_img =
            decode_local_image_bounded(&hd_path, Some(INSPECTOR_THUMB_MAX_DECODE_DIMS), &svg)
                .unwrap_or_else(|e| panic!("decode hd for inspector: {e}"));
        assert_eq!(insp_img.size(0).width.0, 1280);
        assert_eq!(insp_img.size(0).height.0, 720);
        assert_eq!(render_image_byte_size(&insp_img), 1280 * 720 * 4);

        // BGRA byte order check: input RGB [32, 128, 240] -> BGRA [240, 128, 32, 255]
        let bytes = grid_img
            .as_bytes(0)
            .unwrap_or_else(|| panic!("frame 0 bytes must exist"));
        assert_eq!(&bytes[0..4], &[240, 128, 32, 255]);
    }

    #[gpui_kit::test]
    fn bounded_lru_cache_evicts_oldest_entries_drops_gpu_atlas_and_respects_byte_budget(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{IntoElement, ParentElement as _, Render, Styled as _, div, img, px, size};

        struct SingleImageView {
            cache: Entity<BoundedImageCache>,
            active_path: Option<PathBuf>,
        }

        impl Render for SingleImageView {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut Context<Self>,
            ) -> impl IntoElement {
                let mut root = div().size_full();
                if let Some(path) = self.active_path.clone() {
                    root = root.child(img(path).image_cache(&self.cache).w(px(320.0)).h(px(180.0)));
                }
                root
            }
        }

        let tmp = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let paths: Vec<PathBuf> = (0..5)
            .map(|i| {
                write_solid_png(
                    tmp.path(),
                    &format!("card_{i}.png"),
                    1280,
                    720,
                    [20 + (i as u8) * 30, 80, 180],
                )
            })
            .collect();

        // Cap at 3 entries and 2 MiB (~2 downscaled 640x360 images at 0.88 MiB each)
        let cfg = BoundedImageCacheConfig {
            max_entries: 3,
            max_bytes: 2 * 1024 * 1024,
            max_decode_dims: Some(GRID_THUMB_MAX_DECODE_DIMS),
        };

        let cache = cx.update(|cx| BoundedImageCache::new(cfg, cx));
        let window = cx.open_window(size(px(400.0), px(300.0)), |_window, _cx| SingleImageView {
            cache: cache.clone(),
            active_path: Some(paths[0].clone()),
        });

        // Render images one by one through real GPUI layout + paint + GPU atlas upload
        let mut first_image_handle: Option<Arc<RenderImage>> = None;
        for (idx, path) in paths.iter().enumerate() {
            let _ = window.update(cx, |view, _window, cx| {
                view.active_path = Some(path.clone());
                cx.notify();
            });
            let _ = cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
            });
            cx.run_until_parked();
            // Second frame paints the newly decoded image into the sprite atlas
            let _ = cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                if idx == 0 {
                    let res = Resource::from(path.clone());
                    let loaded = cache.read(cx).get_loaded(&res);
                    assert!(loaded.is_some(), "first image must decode and cache");
                    if let Some(ref handle) = loaded {
                        assert!(
                            window.has_image_atlas_entry(handle),
                            "painted image must be uploaded into window sprite atlas"
                        );
                    }
                    first_image_handle = loaded;
                }
            });
        }

        let verify_eviction = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            let c = cache.read(cx);
            assert!(
                c.len() <= 2,
                "byte cap (2 MiB) must evict down to <= 2 images (got {})",
                c.len()
            );
            assert!(
                c.total_decoded_bytes() <= cfg.max_bytes,
                "total decoded bytes ({}) must stay <= budget ({})",
                c.total_decoded_bytes(),
                cfg.max_bytes
            );
            // Oldest images must be evicted; newest two must remain warm
            assert!(!c.contains(&Resource::from(paths[0].clone())));
            assert!(!c.contains(&Resource::from(paths[1].clone())));
            assert!(!c.contains(&Resource::from(paths[2].clone())));
            assert!(c.contains(&Resource::from(paths[3].clone())));
            assert!(c.contains(&Resource::from(paths[4].clone())));

            // Evicted image must also have been dropped from GPUI's GPU sprite atlas
            if let Some(ref evicted_img) = first_image_handle {
                assert!(
                    !window.has_image_atlas_entry(evicted_img),
                    "evicted thumbnail must be removed from GPU sprite atlas via cx.drop_image"
                );
            }

            // Global GPUI asset cache must remain completely untouched
            for path in &paths {
                assert!(
                    !gpui_kit::ImageSource::from(path.clone()).is_asset_cached(cx),
                    "thumbnail {} leaked into global App::loading_assets",
                    path.display()
                );
            }
        });
        assert!(verify_eviction.is_ok());

        // Clear must drop all entries, reset byte count to 0, and drop remaining GPU atlas textures
        let last_handle =
            cx.read(|cx| cache.read(cx).get_loaded(&Resource::from(paths[4].clone())));
        let _ = window.update(cx, |view, _window, cx| {
            view.active_path = None;
            cx.notify();
        });
        let _ = cx.update_window(window.into(), |_, window, cx| {
            cache.update(cx, |c, cx| c.clear(window, cx));
            window.render_frame(cx);
            let c = cache.read(cx);
            assert!(c.is_empty());
            assert_eq!(c.total_decoded_bytes(), 0);
            if let Some(ref img_handle) = last_handle {
                assert!(
                    !window.has_image_atlas_entry(img_handle),
                    "cleared thumbnail must be dropped from GPU sprite atlas"
                );
            }
        });
    }
}
