extern crate gpui_kit as gpui;

mod headless_ui;

use gpui_kit::TestAppContext;
use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, ScrollDelta, WindowHandle, point, px, size};
use outspike::core::models::{ContentStyle, SourceMode, VideoOutlier};
use outspike::states::{AppStore, GlobalStore};
use outspike::storage::paths::AppPaths;
use outspike::storage::settings::AppSettings;
use outspike::views::WorkspaceView;
use outspike::{actions, bind_workspace_global_actions, theme};
use std::sync::{Arc, RwLock};
use tempfile::TempDir;

pub(crate) struct GlobalLocaleLock(RwLock<()>);

pub(crate) struct LocaleWriteGuard<'a>(
    #[expect(
        dead_code,
        reason = "Held strictly for RAII lifetime scoping until Drop restores Locale::En"
    )]
    std::sync::RwLockWriteGuard<'a, ()>,
);

impl Drop for LocaleWriteGuard<'_> {
    fn drop(&mut self) {
        outspike::core::i18n::set_active_ui_locale(outspike::core::i18n::Locale::En);
        gpui_kit::component::set_locale(outspike::core::i18n::Locale::En.gpui_code());
    }
}

impl GlobalLocaleLock {
    pub const fn new() -> Self {
        Self(RwLock::new(()))
    }

    pub fn read(&self) -> std::sync::LockResult<std::sync::RwLockReadGuard<'_, ()>> {
        self.0.read()
    }

    pub fn write(&self) -> std::sync::LockResult<LocaleWriteGuard<'_>> {
        self.0
            .write()
            .map(LocaleWriteGuard)
            .map_err(|e| std::sync::PoisonError::new(LocaleWriteGuard(e.into_inner())))
    }
}

/// Serializes tests that mutate process-global `gpui_kit::component::set_locale(...)` (`rust_i18n`)
/// and automatically restores `Locale::En` on drop before releasing any `.write()` guard.
pub(crate) static GLOBAL_LOCALE_LOCK: GlobalLocaleLock = GlobalLocaleLock::new();

pub(crate) fn mount_isolated_workspace_with_size(
    cx: &mut TestAppContext,
    win_size: gpui_kit::Size<gpui_kit::Pixels>,
) -> (TempDir, AppPaths, WindowHandle<Root>, Entity<WorkspaceView>) {
    let temp_dir = TempDir::new().unwrap_or_else(|e| panic!("tempdir creation failed: {e}"));
    let paths = AppPaths::from_isolated_root(temp_dir.path());
    let paths_for_store = paths.clone();

    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::register_builtin_themes(&paths_for_store, cx);
        actions::register_keybindings(cx);
        if outspike::core::i18n::active_ui_locale() == outspike::core::i18n::Locale::En {
            cx.set_menus(actions::build_app_menus(outspike::core::i18n::Locale::En));
        } else {
            outspike::sync_runtime_ui_locale(outspike::core::i18n::Locale::En, cx);
        }
        let store = cx.new(|cx| {
            let mut s = AppStore::new_with_paths(AppSettings::default(), paths_for_store, cx);
            s.set_auto_network_fetch(false);
            s
        });
        cx.set_global(GlobalStore::new(store));
    });

    let mut ws_slot: Option<Entity<WorkspaceView>> = None;
    let window = cx.open_window(win_size, |window, cx| {
        let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
        let ws = cx.new(|cx| WorkspaceView::new(window, cx));
        bind_workspace_global_actions(window.window_handle(), ws.downgrade(), cx);
        ws_slot = Some(ws.clone());
        Root::new(ws, window, cx)
    });

    cx.run_until_parked();
    let Some(ws_entity) = ws_slot else {
        panic!("WorkspaceView must mount");
    };
    (temp_dir, paths, window, ws_entity)
}

pub(crate) fn mount_isolated_workspace(
    cx: &mut TestAppContext,
) -> (TempDir, AppPaths, WindowHandle<Root>, Entity<WorkspaceView>) {
    mount_isolated_workspace_with_size(cx, size(px(1440.0), px(900.0)))
}

pub(crate) fn make_fixture_outlier(
    video_id: &str,
    title: &str,
    channel_id: &str,
    pack_id: &str,
    subs: u64,
    views: u64,
    mult: f64,
) -> Arc<VideoOutlier> {
    Arc::new(VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: title.to_owned(),
        description: "Headless integration fixture".to_owned(),
        channel_id: channel_id.to_owned(),
        channel_title: format!("Creator {channel_id}"),
        channel_handle: format!("@{channel_id}"),
        channel_url: format!("https://www.youtube.com/@{channel_id}"),
        published_at: "2026-12-08".to_owned(),
        age_days: 10.0,
        age_hours: 240.0,
        duration_sec: 840,
        duration_fmt: "14:00".to_owned(),
        views,
        likes: views / 25,
        comments: 320,
        views_per_day: views / 10,
        views_per_hour: views / 240,
        thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: pack_id.to_owned(),
        lane_label: "Fixture Lane".to_owned(),
        matched_query: "boring app makes month".to_owned(),
        source_mode: SourceMode::Search,
        content_style: ContentStyle::Teardown,
        subs,
        channel_video_count: 20,
        median_views: 5_000,
        recent_longform_count: 10,
        outlier_multiplier: mult,
        velocity_multiplier: mult,
        views_to_subs: (views as f64 / subs.max(1) as f64),
        is_consistent_winner: false,
        effective_outlier_score: mult,
        teardown_priority_score: mult * 1.15,
        recent_uploads: Vec::new(),
        is_bookmarked: false,
    })
}

/// Writes an uncompressed 24-bit 480x360 (4:3 YouTube `hqdefault` aspect ratio) BMP image file
/// without requiring external image encoder dev-dependencies.
pub(crate) fn write_4x3_bmp_fixture(path: &std::path::Path) {
    let width: u32 = 480;
    let height: u32 = 360;
    let row_bytes = width * 3; // 1440 is already a multiple of 4
    let pixel_data_size = row_bytes * height;
    let file_size = 54 + pixel_data_size;

    let mut buf = Vec::with_capacity(file_size as usize);
    // BITMAPFILEHEADER (14 bytes)
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    buf.extend_from_slice(&54_u32.to_le_bytes());
    // BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&40_u32.to_le_bytes());
    buf.extend_from_slice(&width.to_le_bytes());
    buf.extend_from_slice(&height.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes());
    buf.extend_from_slice(&24_u16.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    buf.extend_from_slice(&pixel_data_size.to_le_bytes());
    buf.extend_from_slice(&2835_u32.to_le_bytes());
    buf.extend_from_slice(&2835_u32.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    buf.extend_from_slice(&0_u32.to_le_bytes());
    // Solid slate BGR pixels
    buf.resize(file_size as usize, 0x28);

    std::fs::write(path, buf).unwrap_or_else(|e| panic!("write bmp fixture: {e}"));
}

/// Scrolls `scroll_id` vertically until `target_id` lies cleanly inside the scroll viewport
/// (platform-independent across macOS where the Application Icon block is shown vs Windows/Linux).
pub(crate) fn scroll_into_view(
    window: &mut gpui_kit::Window,
    scroll_id: &'static str,
    target_id: &'static str,
    cx: &mut gpui_kit::App,
) {
    window.render_frame(cx);
    for _ in 0..16 {
        let viewport = window.find(scroll_id).bounds();
        let target = window.find(target_id).bounds();
        if window.find(target_id).visible()
            && target.top() >= viewport.top() + px(4.0)
            && target.bottom() <= viewport.bottom() - px(4.0)
        {
            return;
        }
        let delta_y = if target.top() < viewport.top() + px(12.0) {
            (viewport.top() + px(24.0) - target.top()).min(px(240.0))
        } else {
            (viewport.top() + px(24.0) - target.top()).max(px(-240.0))
        };
        window.scroll(scroll_id, ScrollDelta::Pixels(point(px(0.0), delta_y)), cx);
        window.render_frame(cx);
    }
    assert!(
        window.find(target_id).visible(),
        "element '{target_id}' did not become visible inside '{scroll_id}' after scrolling"
    );
}

pub(crate) fn write_solid_png(
    dir: &std::path::Path,
    name: &str,
    width: u32,
    height: u32,
    rgb: [u8; 3],
) -> std::path::PathBuf {
    let path = dir.join(name);
    let img = image::RgbImage::from_pixel(width, height, image::Rgb(rgb));
    img.save_with_format(&path, image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("failed saving fixture png {name}: {e}"));
    path
}
