use crate::platform::os::is_smoke_test;
use outspike_storage::settings::AppIcon;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconApplyOutcome {
    DefaultUnchanged,
    SkippedIsolated,
    AppliedToLiveDockOnly,
    AppliedToBundleAndDock,
    UnsupportedPlatform,
    Failed(String),
}

/// Strictly validates whether `exe` resides inside a real macOS application bundle
/// (`<Bundle>.app/Contents/MacOS/<binary>` with a real `Contents/Info.plist` file) (`TI-BC-07`).
pub fn app_bundle_root_from_exe(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name().and_then(|n| n.to_str()) != Some("Contents") {
        return None;
    }
    let bundle_dir = contents_dir.parent()?;
    if bundle_dir.extension().and_then(|e| e.to_str()) != Some("app") {
        return None;
    }
    if !contents_dir.join("Info.plist").is_file() {
        return None;
    }
    Some(bundle_dir.to_path_buf())
}

/// Returns the running `.app` bundle path when executing from a packaged macOS `.app`.
pub fn running_macos_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    app_bundle_root_from_exe(&exe)
}

#[cfg(target_os = "macos")]
mod macos_impl {
    use super::{IconApplyOutcome, running_macos_app_bundle};
    use crate::assets::EmbeddedFiles;
    use objc2::{AnyThread as _, MainThreadMarker, rc::Retained};
    use objc2_app_kit::{NSApplication, NSImage, NSWorkspace, NSWorkspaceIconCreationOptions};
    use objc2_foundation::{NSData, NSString};
    use outspike_storage::settings::AppIcon;

    fn load_ns_image(icon: AppIcon) -> Option<Retained<NSImage>> {
        let slug = icon.slug();

        // 1. Packaged .app bundle alternate .icns (highest resolution multi-size icon)
        if let Some(bundle_dir) = running_macos_app_bundle() {
            let icns_path = bundle_dir
                .join("Contents")
                .join("Resources")
                .join("Icons")
                .join(format!("{slug}.icns"));
            if icns_path.is_file()
                && let Some(path_str) = icns_path.to_str()
            {
                let ns_path = NSString::from_str(path_str);
                if let Some(img) = NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_path) {
                    return Some(img);
                }
            }
        }

        // 2. Debug dev run (`cargo run`): resolve locked 1024px master PNG via CARGO_MANIFEST_DIR
        #[cfg(debug_assertions)]
        {
            let dev_master = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join("icons")
                .join("masters")
                .join(format!("{slug}-1024.png"));
            if dev_master.is_file()
                && let Some(path_str) = dev_master.to_str()
            {
                let ns_path = NSString::from_str(path_str);
                if let Some(img) = NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_path) {
                    return Some(img);
                }
            }
        }

        // 3. Always-available fallback: embedded 128x128 Retina preview PNG
        let embedded = EmbeddedFiles::get(&format!("icons/previews/{slug}.png"))?;
        let ns_data = NSData::with_bytes(&embedded.data);
        NSImage::initWithData(NSImage::alloc(), &ns_data)
    }

    fn set_live_dock_image(mtm: MainThreadMarker, image: Option<&NSImage>) {
        let app = NSApplication::sharedApplication(mtm);
        #[expect(
            unsafe_code,
            reason = "NSApplication::setApplicationIconImage is marked unsafe in objc2-app-kit 0.3.2 due to nullable parameter annotation"
        )]
        // SAFETY: We hold a verified `MainThreadMarker` on the AppKit main thread, and `image` is
        // either a valid retained `NSImage` reference or `None` (which Apple's AppKit API documents
        // as resetting the live Dock icon back to the bundle's default icon).
        unsafe {
            app.setApplicationIconImage(image);
        }
    }

    pub(super) fn preview_dock_icon(icon: AppIcon) -> IconApplyOutcome {
        let Some(mtm) = MainThreadMarker::new() else {
            return IconApplyOutcome::Failed(
                "AppKit icon update requires the main thread".to_owned(),
            );
        };

        if icon.is_default() && running_macos_app_bundle().is_some() {
            set_live_dock_image(mtm, None);
            return IconApplyOutcome::AppliedToLiveDockOnly;
        }

        let Some(img) = load_ns_image(icon) else {
            return IconApplyOutcome::Failed(format!(
                "Failed to load NSImage asset for app icon `{}`",
                icon.slug()
            ));
        };
        set_live_dock_image(mtm, Some(&img));
        IconApplyOutcome::AppliedToLiveDockOnly
    }

    pub(super) fn commit_app_icon(icon: AppIcon) -> IconApplyOutcome {
        let Some(mtm) = MainThreadMarker::new() else {
            return IconApplyOutcome::Failed(
                "AppKit icon commit requires the main thread".to_owned(),
            );
        };

        let bundle_opt = running_macos_app_bundle();
        if icon.is_default() {
            if let Some(bundle_dir) = bundle_opt {
                set_live_dock_image(mtm, None);
                if let Some(path_str) = bundle_dir.to_str() {
                    let ns_path = NSString::from_str(path_str);
                    let ok = NSWorkspace::sharedWorkspace().setIcon_forFile_options(
                        None,
                        &ns_path,
                        NSWorkspaceIconCreationOptions::empty(),
                    );
                    if ok {
                        return IconApplyOutcome::AppliedToBundleAndDock;
                    }
                    tracing::info!(
                        bundle = %bundle_dir.display(),
                        "Bundle is not writable (e.g. DMG volume or App Translocation); restored live Dock icon only"
                    );
                }
                return IconApplyOutcome::AppliedToLiveDockOnly;
            }
            return preview_dock_icon(icon);
        }

        let Some(img) = load_ns_image(icon) else {
            return IconApplyOutcome::Failed(format!(
                "Failed to load NSImage asset for app icon `{}`",
                icon.slug()
            ));
        };
        set_live_dock_image(mtm, Some(&img));

        if let Some(bundle_dir) = bundle_opt
            && let Some(path_str) = bundle_dir.to_str()
        {
            let ns_path = NSString::from_str(path_str);
            let ok = NSWorkspace::sharedWorkspace().setIcon_forFile_options(
                Some(&img),
                &ns_path,
                NSWorkspaceIconCreationOptions::empty(),
            );
            if ok {
                return IconApplyOutcome::AppliedToBundleAndDock;
            }
            tracing::info!(
                bundle = %bundle_dir.display(),
                icon = icon.slug(),
                "Bundle is not writable (e.g. DMG volume or App Translocation); applied to live Dock icon only"
            );
        }

        IconApplyOutcome::AppliedToLiveDockOnly
    }
}

/// Channel-1-only live Dock icon preview (zero disk writes; safe for live selection & Cancel rollback) (`TI-BC-07`).
pub fn preview_dock_icon(icon: AppIcon, is_isolated: bool) -> IconApplyOutcome {
    if is_isolated || cfg!(test) || is_smoke_test() {
        return IconApplyOutcome::SkippedIsolated;
    }

    #[cfg(target_os = "macos")]
    {
        macos_impl::preview_dock_icon(icon)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = icon;
        IconApplyOutcome::UnsupportedPlatform
    }
}

/// Commits the selected application icon across live Dock (Channel 1) and writable `.app` Finder/Launchpad
/// metadata (Channel 2). Invoked exclusively on `Save Settings` when the icon actually changed (`TI-BC-07`).
pub fn commit_app_icon(icon: AppIcon, is_isolated: bool) -> IconApplyOutcome {
    if is_isolated || cfg!(test) || is_smoke_test() {
        return IconApplyOutcome::SkippedIsolated;
    }

    #[cfg(target_os = "macos")]
    {
        macos_impl::commit_app_icon(icon)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = icon;
        IconApplyOutcome::UnsupportedPlatform
    }
}

/// Cold-start icon restoration (`TI-BC-07`):
/// - Default icon (`AmberIce`): zero AppKit calls (`DefaultUnchanged`), preserving any user-pasted Finder icon.
/// - Non-default icon: restores live Dock icon, and if running from a packaged `.app` whose `Icon\r` file
///   is missing (e.g. right after dragging a freshly upgraded `.app` from a DMG), performs a one-time Channel 2 repair.
pub fn restore_on_startup(icon: AppIcon, is_isolated: bool) -> IconApplyOutcome {
    if is_isolated {
        return IconApplyOutcome::SkippedIsolated;
    }
    if icon.is_default() {
        return IconApplyOutcome::DefaultUnchanged;
    }
    if cfg!(test) || is_smoke_test() {
        return IconApplyOutcome::SkippedIsolated;
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(bundle_dir) = running_macos_app_bundle() {
            let custom_icon_marker = bundle_dir.join("Icon\r");
            if !custom_icon_marker.exists() {
                return macos_impl::commit_app_icon(icon);
            }
        }
        macos_impl::preview_dock_icon(icon)
    }

    #[cfg(not(target_os = "macos"))]
    {
        IconApplyOutcome::UnsupportedPlatform
    }
}

#[cfg(test)]
mod tests {
    use super::{
        IconApplyOutcome, app_bundle_root_from_exe, commit_app_icon, preview_dock_icon,
        restore_on_startup,
    };
    use crate::assets::EmbeddedFiles;
    use outspike_storage::settings::AppIcon;

    #[test]
    fn app_bundle_root_validates_strict_macos_bundle_hierarchy() -> anyhow::Result<()> {
        let dir = tempfile::TempDir::new()?;

        // 1. Standard packaged .app/Contents/MacOS/outspike with real Info.plist
        let valid_bundle = dir.path().join("Outspike.app");
        let valid_macos = valid_bundle.join("Contents").join("MacOS");
        std::fs::create_dir_all(&valid_macos)?;
        std::fs::write(valid_bundle.join("Contents").join("Info.plist"), "<plist/>")?;
        let valid_exe = valid_macos.join("outspike");
        std::fs::write(&valid_exe, b"")?;
        assert_eq!(
            app_bundle_root_from_exe(&valid_exe).as_deref(),
            Some(valid_bundle.as_path())
        );

        // 2. Fake .app directory missing Contents/Info.plist must be rejected
        let fake_bundle = dir.path().join("Fake.app");
        let fake_macos = fake_bundle.join("Contents").join("MacOS");
        std::fs::create_dir_all(&fake_macos)?;
        let fake_exe = fake_macos.join("outspike");
        std::fs::write(&fake_exe, b"")?;
        assert!(app_bundle_root_from_exe(&fake_exe).is_none());

        // 3. Regular cargo target/debug/outspike must be rejected
        let dev_exe = dir.path().join("target").join("debug").join("outspike");
        assert!(app_bundle_root_from_exe(&dev_exe).is_none());
        Ok(())
    }

    #[test]
    fn icon_primitives_enforce_isolation_and_default_startup_noop() {
        assert_eq!(
            restore_on_startup(AppIcon::AmberIce, false),
            IconApplyOutcome::DefaultUnchanged
        );
        assert_eq!(
            restore_on_startup(AppIcon::AmberIce, true),
            IconApplyOutcome::SkippedIsolated
        );
        assert_eq!(
            restore_on_startup(AppIcon::Obsidian, true),
            IconApplyOutcome::SkippedIsolated
        );
        assert_eq!(
            preview_dock_icon(AppIcon::Prism, true),
            IconApplyOutcome::SkippedIsolated
        );
        assert_eq!(
            commit_app_icon(AppIcon::Quartz, true),
            IconApplyOutcome::SkippedIsolated
        );
    }

    #[test]
    fn embedded_icon_previews_exist_and_decode_to_128x128_png() {
        for icon in AppIcon::ALL {
            let path = format!("icons/previews/{}.png", icon.slug());
            let file = EmbeddedFiles::get(&path)
                .unwrap_or_else(|| panic!("missing embedded icon preview `{path}`"));
            let bytes = file.data.as_ref();
            assert!(
                bytes.len() > 24
                    && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                    && &bytes[12..16] == b"IHDR",
                "embedded preview `{path}` is not a valid PNG"
            );
            let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            assert_eq!(
                (width, height),
                (128, 128),
                "embedded preview `{path}` must be 128x128, got {width}x{height}"
            );
        }
    }
}
