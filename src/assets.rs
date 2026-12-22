use anyhow::anyhow;
use gpui_kit::assets::{Assets as ComponentAssets, IconName, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "fonts/*.ttf"]
#[include = "icons/previews/*.png"]
pub struct EmbeddedFiles;

// Statically borrow only the extra Lucide SVGs used by Outspike UI & Niche Pack catalog.
// Zero runtime heap copy; each entry points directly to &'static [u8] inside gpui-kit-assets.
icon_assets!(
    OutspikeIcons,
    [
        // 9 Built-in Niche Pack Icons
        Rocket,
        Cpu,
        Briefcase,
        Languages,
        Compass,
        Bike,
        PawPrint,
        Gamepad2,
        Layers,
        // Curated Extra Icons for Niche Pack Catalog & Forensic Studio UI
        Radar,
        Target,
        Crosshair,
        Bookmark,
        BookmarkCheck,
        Eye,
        EyeOff,
        ChartColumn,
        MessageSquare,
        FileText,
        Sparkles,
        SlidersHorizontal,
        ListFilter,
        Flame,
        TrendingUp,
        Zap,
        Trash,
        Pencil,
        ShieldCheck,
        Database,
        HardDrive,
        Clock,
        Camera,
        Music,
        Video,
        Mic,
        Code,
        Terminal,
        Wrench,
        GraduationCap,
        Dumbbell,
        Utensils,
        BookOpen,
        Globe,
        KeyRound,
        Network,
        Wifi,
        Activity,
        FolderOpen,
        Download,
        RefreshCw,
        RotateCw,
        ExternalLink,
        Play,
        ArrowLeft,
        ArrowUpDown,
        UserPlus,
        UserCheck,
        Settings,
        Palette,
        Sun,
        Moon,
        Search,
        Plus,
        PanelLeft,
        PanelRight,
        Copy,
        Check,
        Smartphone,
        Monitor,
        ThumbsUp,
        Info,
        TriangleAlert,
        // Stage 3 Icons (Feed Shadow-Boxing, Storyboard Strip & Atomic Swipe Library)
        Image,
        Shuffle,
        X,
        Film,
        Scissors,
        Tag,
        BookmarkPlus,
        // Stage 5.3 Icons (Grid vs Compact Leaderboard Table Dual-View Switcher)
        LayoutGrid,
        List,
    ]
);

#[derive(Clone, Copy, Debug, Default)]
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(file) = ComponentAssets::get(path) {
            return Ok(Some(file.data));
        }
        if let Some(bytes) = OutspikeIcons.load(path)? {
            return Ok(Some(bytes));
        }
        EmbeddedFiles::get(path)
            .map(|f| Some(f.data))
            .ok_or_else(|| anyhow!("asset not found: \"{path}\""))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = ComponentAssets::iter()
            .filter_map(|p| p.starts_with(path).then(|| p.into()))
            .collect();
        out.extend(OutspikeIcons.list(path)?);
        out.extend(EmbeddedFiles::iter().filter_map(|p| p.starts_with(path).then(|| p.into())));
        Ok(out)
    }
}

/// Strict parser mapping an explicit Niche Pack `icon` key to a bundled Lucide [`IconName`].
///
/// Returns `None` for unrecognized keys so tests catch missing arms instead of silently falling
/// back to [`IconName::Layers`].
pub fn try_parse_pack_icon(icon_key: &str) -> Option<IconName> {
    match icon_key.trim() {
        "Rocket" => Some(IconName::Rocket),
        "Cpu" => Some(IconName::Cpu),
        "Briefcase" => Some(IconName::Briefcase),
        "Languages" => Some(IconName::Languages),
        "Compass" => Some(IconName::Compass),
        "Bike" => Some(IconName::Bike),
        "PawPrint" => Some(IconName::PawPrint),
        "Gamepad2" => Some(IconName::Gamepad2),
        "Layers" => Some(IconName::Layers),
        "Code" => Some(IconName::Code),
        "ChartColumn" => Some(IconName::ChartColumn),
        "Camera" => Some(IconName::Camera),
        "BookOpen" => Some(IconName::BookOpen),
        "Dumbbell" => Some(IconName::Dumbbell),
        "Sparkles" => Some(IconName::Sparkles),
        "Globe" => Some(IconName::Globe),
        "Search" => Some(IconName::Search),
        "Radar" => Some(IconName::Radar),
        "Music" => Some(IconName::Music),
        "Video" => Some(IconName::Video),
        "Mic" => Some(IconName::Mic),
        "Terminal" => Some(IconName::Terminal),
        "Wrench" => Some(IconName::Wrench),
        "GraduationCap" => Some(IconName::GraduationCap),
        "Utensils" => Some(IconName::Utensils),
        _ => None,
    }
}

/// Maps a persisted Niche Pack `icon` string identifier to a pure Lucide [`IconName`],
/// falling back to [`IconName::Layers`] for unknown legacy or user-edited SQLite strings.
pub fn parse_pack_icon(icon_key: &str) -> IconName {
    try_parse_pack_icon(icon_key).unwrap_or(IconName::Layers)
}

#[cfg(test)]
mod tests {
    use super::{AppAssets, parse_pack_icon, try_parse_pack_icon};
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconName;
    use outspike_core::niche_presets::{
        CURATED_PACK_ICONS, builtin_niche_packs, starter_niche_templates,
    };
    use std::collections::{BTreeSet, HashMap};
    use std::path::{Path, PathBuf};

    fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
        if !dir.exists() {
            return Ok(());
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                collect_rust_files(&path, out)?;
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                out.push(path);
            }
        }
        Ok(())
    }

    fn extract_icon_variants_from_source(source: &str) -> Vec<String> {
        const NEEDLE: &str = "IconName::";
        let mut found = Vec::new();
        let mut cursor = 0usize;
        while let Some(rel) = source[cursor..].find(NEEDLE) {
            let start = cursor + rel + NEEDLE.len();
            let rest = &source[start..];
            let ident: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let step = ident.len().max(1);
            if !ident.is_empty()
                && ident
                    .chars()
                    .next()
                    .is_some_and(|first| first.is_ascii_uppercase())
                && ident != "ALL"
            {
                found.push(ident);
            }
            cursor = start + step;
        }
        found
    }

    #[test]
    fn every_referenced_icon_name_in_workspace_loads_valid_svg() -> anyhow::Result<()> {
        let catalog: HashMap<String, IconName> = IconName::ALL
            .iter()
            .map(|&icon| (format!("{icon:?}"), icon))
            .collect();

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut rs_files = Vec::new();
        collect_rust_files(&manifest_dir.join("src"), &mut rs_files)?;
        collect_rust_files(&manifest_dir.join("crates"), &mut rs_files)?;
        collect_rust_files(&manifest_dir.join("tests"), &mut rs_files)?;
        assert!(!rs_files.is_empty(), "expected Rust source files to scan");

        let mut referenced_variants = BTreeSet::new();
        for file in &rs_files {
            let content = std::fs::read_to_string(file)?;
            for variant in extract_icon_variants_from_source(&content) {
                referenced_variants.insert((file.display().to_string(), variant));
            }
        }

        // Enforce 3-point sync (CURATED_PACK_ICONS / builtin_niche_packs -> try_parse_pack_icon -> OutspikeIcons)
        // with zero silent fallback to IconName::Layers.
        let mut failures = Vec::new();
        for pack in builtin_niche_packs()
            .into_iter()
            .chain(starter_niche_templates())
        {
            let key = pack.icon.trim();
            if let Some(icon) = try_parse_pack_icon(key) {
                let variant = format!("{icon:?}");
                if variant != key {
                    failures.push(format!(
                        "builtin_niche_packs ({}): key `{key}` mapped to mismatched IconName::{variant}",
                        pack.id
                    ));
                }
                referenced_variants.insert(("builtin_niche_packs".to_owned(), variant));
            } else {
                failures.push(format!(
                    "builtin_niche_packs ({}): icon key `{key}` missing from try_parse_pack_icon",
                    pack.id
                ));
            }
        }
        for &raw_key in CURATED_PACK_ICONS {
            let key = raw_key.trim();
            if let Some(icon) = try_parse_pack_icon(key) {
                let variant = format!("{icon:?}");
                if variant != key {
                    failures.push(format!(
                        "CURATED_PACK_ICONS: key `{key}` mapped to mismatched IconName::{variant}"
                    ));
                }
                referenced_variants.insert(("CURATED_PACK_ICONS".to_owned(), variant));
            } else {
                failures.push(format!(
                    "CURATED_PACK_ICONS: icon key `{key}` missing from try_parse_pack_icon"
                ));
            }
        }

        assert!(
            try_parse_pack_icon("__unknown_future_icon__").is_none(),
            "unknown pack icon keys must return None from try_parse_pack_icon"
        );
        assert_eq!(
            parse_pack_icon("__unknown_future_icon__"),
            IconName::Layers,
            "runtime parse_pack_icon must safely fall back to IconName::Layers"
        );

        assert!(
            !referenced_variants.is_empty(),
            "expected at least one IconName::<Variant> reference"
        );

        for (origin, variant_name) in referenced_variants {
            let Some(&icon) = catalog.get(&variant_name) else {
                failures.push(format!(
                    "{origin}: unknown IconName variant `{variant_name}`"
                ));
                continue;
            };
            let asset_path = icon.path();
            match AppAssets.load(asset_path.as_ref()) {
                Ok(Some(bytes)) => {
                    let text = std::str::from_utf8(&bytes).unwrap_or("");
                    if !text.contains("<svg") {
                        failures.push(format!(
                            "{origin}: IconName::{variant_name} (`{asset_path}`) did not contain `<svg`"
                        ));
                    }
                }
                Ok(None) => {
                    failures.push(format!(
                        "{origin}: IconName::{variant_name} (`{asset_path}`) returned None (missing from OutspikeIcons!)"
                    ));
                }
                Err(err) => {
                    failures.push(format!(
                        "{origin}: IconName::{variant_name} (`{asset_path}`) failed to load: {err}"
                    ));
                }
            }
        }

        assert!(
            failures.is_empty(),
            "Blank SVG icon guard detected unbundled or unmapped icons:\n{}",
            failures.join("\n")
        );
        Ok(())
    }

    #[test]
    fn teardown_inspector_icons_load_valid_lucide_svgs() -> anyhow::Result<()> {
        let inspector_icons = [
            IconName::ChartColumn,
            IconName::MessageSquare,
            IconName::FileText,
            IconName::Terminal,
            IconName::Sparkles,
            IconName::Play,
            IconName::Bookmark,
            IconName::BookmarkCheck,
            IconName::UserPlus,
            IconName::UserCheck,
            IconName::Copy,
            IconName::Check,
            IconName::Smartphone,
            IconName::Monitor,
            IconName::ThumbsUp,
            IconName::Info,
            IconName::TriangleAlert,
            IconName::RefreshCw,
            IconName::Crosshair,
            IconName::PanelRight,
            IconName::FolderOpen,
            IconName::WindowMinimize,
            IconName::WindowMaximize,
            IconName::WindowRestore,
            IconName::WindowClose,
        ];

        for icon in inspector_icons {
            let path = icon.path();
            let loaded = AppAssets.load(path.as_ref())?;
            let bytes =
                loaded.ok_or_else(|| anyhow::anyhow!("missing SVG asset for {icon:?} ({path})"))?;
            let svg_str = std::str::from_utf8(&bytes)?;
            assert!(
                svg_str.contains("<svg"),
                "expected valid `<svg` payload for {icon:?} ({path})"
            );
        }
        Ok(())
    }
}
