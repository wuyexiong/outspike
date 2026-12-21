# Changelog

All notable changes to Outspike will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.2] - 2026-12-21

### Fixed

- **Unbounded Thumbnail Memory & GPU Texture Growth (`BoundedImageCache`)**: Replaced bare global-cached `gpui::img(...)` calls on video cards and the right-hand inspector with scoped, LRU-bounded `BoundedImageCache` entities (`src/image_cache.rs`) that enforce strict entry and decoded-byte budgets (`48` entries / `48 MiB` for the virtualized Radar Grid; `4` entries / `16 MiB` for the Inspector preview) and explicitly call `cx.drop_image(...)` on eviction, manual cache clear, and view release so both CPU pixel buffers and GPU sprite atlas textures (Metal / Direct3D 11 / Vulkan) are reclaimed deterministically instead of accumulating past 1 GB during long scrolling sessions.
- **Background Downscaling for Radar Grid Thumbnails**: Decodes and aspect-preserves downscaled grid thumbnails (`<= 640x480`, turning 16:9 `1280x720` covers into `640x360` at `0.88 MiB` instead of `3.52 MiB` -- a 4x memory and VRAM reduction while retaining crisp Retina density), while preserving native `1280x720` resolution in the Inspector **Full HD** legibility audit stage.
- **SQLite `api_cache` Growth & Cache-Clear Reclamation**: Cold-start hydration now automatically purges expired (`>24h`) `api_cache` rows on boot, and clicking **Clear Cache** in Preferences now flushes both in-memory image caches via `StoreEvent::CachesCleared` and runs `VACUUM; PRAGMA wal_checkpoint(TRUNCATE);` to reclaim SQLite disk space immediately while preserving Saved Bookmarks, Channel Watchlist, Custom Niche Packs, and API credentials.

## [0.1.1] - 2026-12-19

### Added

- **Zero-Disk `OUTSPIKE_YOUTUBE_API_KEY` Environment Override**: Supply your YouTube Data API v3 key strictly in memory via environment variable (for example with shell profiles or 1Password CLI `op run`) on macOS, Windows, and Linux without touching disk or OS credential stores. Settings Preferences detects active env injection, displays a zero-disk status badge, routes **Test Ping** through the env key, and never writes the env secret to disk on save.

### Changed

- **Zero-Prompt Machine-Bound AES-256-GCM Secret Vault on macOS**: Replaced legacy macOS Login Keychain (`SecKeychain`) linkage with a machine-bound `AES-256-GCM` (`HKDF-SHA256` from `IOPlatformUUID` + local user identity, fresh random 96-bit nonce per write, AAD domain binding) `0600` local vault file at `~/Library/Application Support/com.outspike.app/.youtube_api_key`. Ad-hoc signed open-source macOS builds and version upgrades now launch with zero repetitive Keychain password prompts while keeping zero plaintext API keys on disk. *(macOS users upgrading from `v0.1.0` simply paste their API key once in Preferences `Cmd+,`; Windows continues using Windows Credential Manager DPAPI and Linux continues using Secret Service with encrypted `0600` fallback.)*

### Security

- **AEAD Encryption for All Local Vault & Fallback Files**: Isolated (`OUTSPIKE_CONFIG_DIR`) and headless fallback `.youtube_api_key` files across all platforms now use authenticated `AES-256-GCM` encryption (`outspike-aead-v1:`) with atomic `0600` permissions set before file commit, tamper/cross-machine detection, and seamless one-time auto-upgrade for legacy plaintext isolated files.

## [0.1.0] - 2026-12-19

### Added

- **Native 120Hz Three-Pane Desktop Workbench**: Rust (`Edition 2024`, `MSRV 1.100.0`) + `gpui-kit 1.0.0` (`gpui 0.3.0`) native desktop client rendering via Metal (macOS), Direct3D 11 (Windows), and Vulkan/X11/Wayland (Linux) with zero Electron and zero Tokio overhead.
- **Four-Stage Low-Quota YouTube Outlier Funnel**:
  - Dual-track outlier scoring detecting both single-video `3.5x--500x+` breakouts above a channel's 15-upload long-form median and consistent multi-hit **STREAK** winners on young channels.
  - Zero-extra-quota sibling deep-mining (`MINED`) surfacing additional breakouts while auditing a channel's recent uploads.
  - Built-in Shorts filter (`<180s`) and Paid-Ad promotion guard (`likes / views < 0.15%`, while preserving videos with hidden public like counts).
  - 24-hour bundled SQLite (`WAL`) cache enabling `<1 ms` zero-quota re-filtering by subscriber cap, multiplier, language, publish window, per-channel cap, content style, and sort order.
- **Four-Tab Forensic Teardown Inspector**:
  - **Outlier Math & 180px Mobile Feed Stage**: 15-upload chronological bar chart, organic paid-ad verification, and 1-click `Full HD` / `180x101` mobile thumbnail legibility preview.
  - **Hot Comments (Top 20)**: On-demand audience comment fetching (`1` quota unit) cached offline in SQLite for zero repeat quota.
  - **Zero-Quota Opening Hook Transcript**: Timed caption extraction (native timedtext + silent local `yt-dlp` fallback) with automatic `00:00 - 00:45` Golden Opening Hook isolation and timeline keyword filter.
  - **Forensic AI Prompt Studio**: 4 bilingual Markdown prompt templates (Full Forensic Teardown, Title/Cover CTR Gap, Opening 45s Reverse-Engineering, and Cross-Niche Adaptation) with 1-click clipboard export.
- **9 Built-in Creator Niche Packs & Visual Pack Builder**: Curated starter verticals plus universal keyword blitz (`Cmd+K` / `Ctrl+K`) and custom pack creation/editing (`Cmd+N` / `Ctrl+N`) with a 24-icon pure Lucide vector picker (strict Zero-Emoji UI).
- **48+ Themes, Scaling, Dual-Page Preferences & Dynamic macOS App Icons**:
  - 5 official Zero-Green Outspike brand theme pairs, OpenLogi Dark/Light, 21 curated upstream theme packs (Catppuccin, Tokyo Night, Gruvbox, Flexoki, Ayu, Everforest, Solarized, macOS Classic, and more), plus automatic loading of user `themes/*.json` files with WCAG contrast self-healing.
  - Light / Dark / Follow System (`NSAppearance` sync on macOS), Corner Radius (`Sharp 0px` / `Default 6px` / `Round 12px`), and Interface Scale (`90%` / `100%` / `110%` / `125%`) with live preview and atomic 6-exit rollback on cancel.
  - 4 dynamic 3D macOS app icons (`Amber Ice`, `Obsidian`, `Quartz`, `Cyber Prism`) with instant Dock preview and Finder/Launchpad persistence on save.
- **Cross-Platform Desktop Integration & Exports**:
  - Native Windows 10/11 adaptation with static CRT (zero VC++ Redistributable dependency), Win11 Snap Layouts titlebar, `PerMonitorV2` HiDPI (`1120x640` minimum viewport), 6-frame PNG-in-ICO icon resource, WinINET registry proxy fallback, and Inno Setup `Setup.exe` + portable `.zip` packaging.
  - macOS Apple Silicon & Intel `.dmg` and Linux `.deb` & `.tar.gz` release packaging.
  - 1-click UTF-8 JSON (`Cmd+Shift+E` / `Ctrl+Shift+E`) and Excel-compatible UTF-8 BOM CSV (`Cmd+E` / `Ctrl+E`) exports to Downloads.
  - Instant zero-reload `EN / 简体中文` UI and Prompt Studio localization (`Cmd+L` / `Ctrl+L`), plus Pacific Time (`America/Los_Angeles`) DST-aware daily 10,000-unit quota tracking.

### Security

- **OS Credential Vault & Local-First Isolation**: Stores the BYOK YouTube Data API v3 key exclusively inside `macOS Keychain`, `Windows Credential Manager`, or `Linux Secret Service` (with `0600` file fallback under `OUTSPIKE_CONFIG_DIR` / `OUTSPIKE_DISABLE_KEYCHAIN=1`), never persisting keys to `settings.json`, SQLite, exports, or logs.
- **Three-Tier Pure-Rust Networking (`ureq 3` + `rustls`)**: Supports explicit HTTP/SOCKS5 proxies, automatic OS manual system proxy fallback (`scutil --proxy` / WinINET registry / environment variables), and explicit `none` direct mode with zero vendor telemetry.

[Unreleased]: https://github.com/wuyexiong/outspike/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/wuyexiong/outspike/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/wuyexiong/outspike/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/wuyexiong/outspike/releases/tag/v0.1.0
