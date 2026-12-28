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
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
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
    let last_handle = cx.read(|cx| cache.read(cx).get_loaded(&Resource::from(paths[4].clone())));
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

#[gpui_kit::test]
fn single_frame_exceeding_max_entries_converges_without_domino_thrashing_and_evicts_once_offscreen(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{IntoElement, ParentElement as _, Render, Styled as _, div, img, px, size};

    struct MultiImageView {
        cache: Entity<BoundedImageCache>,
        visible_paths: Vec<PathBuf>,
    }

    impl Render for MultiImageView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().children(
                self.visible_paths
                    .iter()
                    .cloned()
                    .map(|path| img(path).image_cache(&self.cache).w(px(80.0)).h(px(45.0))),
            )
        }
    }

    let tmp = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let paths: Vec<PathBuf> = (0..5)
        .map(|i| {
            write_solid_png(
                tmp.path(),
                &format!("multi_{i}.png"),
                320,
                180,
                [40 + (i as u8) * 35, 100, 200],
            )
        })
        .collect();

    // Intentionally configure max_entries = 3 while mounting 5 distinct images in one frame
    let cfg = BoundedImageCacheConfig {
        max_entries: 3,
        max_bytes: 2 * 1024 * 1024,
        max_decode_dims: Some((320, 180)),
    };
    let cache = cx.update(|cx| BoundedImageCache::new(cfg, cx));
    let all_five = paths.clone();
    let window = cx.open_window(size(px(600.0), px(300.0)), |_window, _cx| MultiImageView {
        cache: cache.clone(),
        visible_paths: all_five,
    });

    let _ = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
    });
    cx.run_until_parked();

    // All 5 visible images must converge to Loaded(Ok) in a single settle cycle without domino eviction
    let load_id_after_converge = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let c = cache.read(cx);
        assert_eq!(
            c.loaded_image_count(),
            5,
            "all 5 simultaneously visible images must remain resident without intra-frame domino eviction"
        );
        c.next_load_id
    }).unwrap_or_else(|e| panic!("converge check failed: {e}"));

    // Another frame + park must spawn ZERO background reloads (`next_load_id` stays constant)
    cx.run_until_parked();
    let _ = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(cache.read(cx).next_load_id, load_id_after_converge);
    });

    // Once the view scrolls / collapses back to 1 visible image, off-screen entries evict down to <= max_entries
    let only_last = vec![paths[4].clone()];
    let _ = window.update(cx, |view, _window, cx| {
        view.visible_paths = only_last;
        cx.notify();
    });
    let _ = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let c = cache.read(cx);
        assert!(
            c.len() <= cfg.max_entries,
            "cache must evict off-screen entries back within max_entries={} once working set shrinks (got {})",
            cfg.max_entries,
            c.len()
        );
        assert!(c.contains(&Resource::from(paths[4].clone())));
    });
}

#[test]
fn crop_storyboard_frame_to_disk_extracts_exact_tile_coordinates_and_pixels() {
    let tmp = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let sheet_path = tmp.path().join("sheet_0.png");

    // Build a 2x2 storyboard sprite sheet (320x180) with 4 distinct 160x90 colored tiles
    let mut sheet = RgbImage::new(320, 180);
    for y in 0..180 {
        for x in 0..320 {
            let rgb = match (x >= 160, y >= 90) {
                (false, false) => Rgb([20, 80, 220]),
                (true, false) => Rgb([240, 110, 20]),
                (false, true) => Rgb([14, 165, 233]),
                (true, true) => Rgb([180, 50, 210]),
            };
            sheet.put_pixel(x, y, rgb);
        }
    }
    sheet
        .save_with_format(&sheet_path, ImageFormat::Png)
        .unwrap_or_else(|e| panic!("save sprite sheet: {e}"));

    let frame_ref = StoryboardFrameRef {
        sheet_url: "https://example.invalid/M0.jpg".to_owned(),
        sheet_index: 0,
        frame_index: 3,
        col: 1,
        row: 1,
        x_px: 160,
        y_px: 90,
        frame_width: 160,
        frame_height: 90,
    };
    let dst = tmp.path().join("tile_3.png");
    let written = crop_storyboard_frame_to_disk(&sheet_path, &frame_ref, &dst)
        .unwrap_or_else(|e| panic!("crop tile 3 failed: {e}"));
    assert_eq!(written, dst);

    let svg = gpui_kit::SvgRenderer::new(Arc::new(()));
    let decoded = decode_local_image_bounded(&dst, Some(STORYBOARD_FRAME_MAX_DECODE_DIMS), &svg)
        .unwrap_or_else(|e| panic!("decode cropped tile failed: {e}"));
    assert_eq!(decoded.size(0).width.0, 160);
    assert_eq!(decoded.size(0).height.0, 90);
    // Bottom-right tile RGB [180, 50, 210] -> BGRA [210, 50, 180, 255]
    let bytes = decoded
        .as_bytes(0)
        .unwrap_or_else(|| panic!("expected frame 0 bytes"));
    assert_eq!(&bytes[0..4], &[210, 50, 180, 255]);
}
