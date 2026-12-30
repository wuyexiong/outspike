# Changelog

All notable changes to Outspike will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

<!-- Lead each release with a user-benefit `### Highlights` section (2--4 plain-language upgrade takeaways) before `### Added` / `### Changed` / `### Fixed`. -->

## [0.2.2] - 2026-12-27

### Highlights

- **Desktop + Headless CLI in One Download**: Every macOS `.dmg`, Windows installer/portable `.zip`, and Linux `.deb`/`.tar.gz` now ships `outspike-cli` alongside the 120Hz desktop app -- automate scans, `watchlist hot` RSS checks, and `SourceDossier` exports without compiling from source.
- **Smoother Multi-Channel Scans & Chinese Discovery**: Private, suspended, or unsupported channel playlists no longer abort batch Fresh Breakouts or Watchlist refreshes, and `zh-CN` / `zh-TW` searches now query YouTube with normalized `zh-Hans` / `zh-Hant` language codes.
- **Reliable Local Vault Across Desktop, Shell & Cron**: Encrypted API keys now decrypt cleanly across upgrades, headless terminals, and scheduled jobs, with 5-language one-click recovery guidance if a vault is moved between machines.

### Added

- **Bundled `outspike-cli` Across All Desktop Release Packages**: Packaged the companion zero-GPUI `outspike-cli` binary directly inside macOS `.app` / `.dmg` (`Contents/MacOS/outspike-cli`), Windows portable `.zip` and Inno Setup `Setup.exe`, and Linux `.deb` / `.tar.gz` archives alongside the desktop app.
- **Localized 5-Language Vault Recovery Guidance**: Added 5-locale (`EN`, `zh-CN`, `zh-TW`, `JA`, `KO`) scan notifications and a Settings Preferences (`Cmd+,` / `Ctrl+,`) recovery banner whenever an encrypted local API key vault cannot be unlocked after cross-device migration or file corruption, allowing one-click key replacement.

### Fixed

- **Secret Vault Cross-Version & Headless Daemon Key Compatibility**: Restored `USER=<account>` (Unix) and `USERNAME=<account>` (Windows) HKDF user-identity bindings for `outspike-aead-v1:` envelopes so secrets decrypt identically across v0.2.x desktop bundles, interactive shells, `cron` / `launchd` / `systemd`, and Git Bash, with automatic on-read self-healing for transitional bare-account envelopes.
- **Fresh Breakouts Stage 4 Playlist Resilience & Chinese Language Normalization**: Degraded per-channel private or unsupported `playlistItems.list` errors (`403 forbidden`, `400 playlistOperationUnsupported`, `403 accountSuspended` / `accountClosed`) in Stage 4 and Watchlist deep refreshes to an empty baseline without aborting batch multi-channel scans (while strictly propagating global quota, rate-limit, API key, and proxy errors), and normalized `zh-CN` / `zh-TW` `relevanceLanguage` queries to `zh-Hans` / `zh-Hant`.
- **SQLite Built-in Dual-Track Seed Drift Self-Healing**: Added a lightweight indexed startup check so uncustomized built-in Niche Pack dual-track seeds automatically heal if an older binary previously shared and rolled back `outspike.sqlite3`.
- **Quota Accounting, Proxy Safety, Forensics & Async UI Hardening**: Persisted live YouTube API quota spend immediately per request without double-counting on batch commit, upgraded `socks5://` proxies to remote-DNS `socks5h://` with credential redaction, guarded in-flight scan/clear/credential background tasks with monotonic epochs, and enforced WCAG contrast invariants across all built-in themes.

## [0.2.1] - 2026-12-25

### Added

- **Persistent Single-Video Hide & Restore Across All Views**: Right-click any video card or compact leaderboard row across `Outlier Scout`, `Fresh Breakouts`, `Watchlist`, `Saved Bookmarks`, or `Creator Lab` to hide unwanted videos persistently in SQLite (`hidden_videos`), with one-click filtered or batch restoration when viewing hidden items.
- **Expanded Starter Niche Pack Templates (`5 -> 8` Verticals)**: Added three 5-locale one-click starter templates in the Dual-Track Pack Builder (`Cmd+N` / `Ctrl+N`): `Camera, Gear & Filmmaking`, `Science & Video Essays`, and `Fitness & 30-Day Experiments`.

### Changed

- **Empirically Benchmarked Dual-Track Seeds Across All 9 Built-in Niche Packs**: Upgraded factory `Outlier Scout` (`order=relevance`) and `Fresh Breakouts` (`order=viewCount`) seed queries across all 9 built-in creator verticals using live 4-stage YouTube Data API v3 benchmark data (eliminating zero-hit B2B/stopword queries, adding high-signal entity `OR` clusters, covering moto-camping and ultralight outdoor gear in `cycling_gear`, and adding sleeper-train/cinematic travel hooks in `travel_vlog`), automatically upgrading unmodified built-in packs on launch while preserving user-customized packs.

### Fixed

- **Domain Anchor Precision & Off-Topic Guardrails**: Split dedicated `TECH_AI_ANCHORS` and `BIZ_FINANCE_ANCHORS` vocabularies (rescuing non-`$` retail, corporate collapse, stock-market, sleeper-train, character-design, backpacking, ecosystem-tank, and analog-notebook outliers), removed dollar-amount anchor bypass on `tech_ai`, blocked `CIBIL` loan-app spam in English-mode filters, and unified `DEFAULT_PINNED_BUILTIN_PACKS` as a single source of truth.
- **Graceful `HTTP 404 playlistNotFound` Fallback in `playlistItems.list`**: Degrade missing or unmaterialized channel `UU...` uploads playlists to a cached empty upload list instead of aborting batch 4-stage Niche Pack scans, Watchlist deep refreshes, or direct channel lookups.

## [0.2.0] - 2026-12-24

### Added

- **Intent-First Primary Navigation, Dual-Mode Radar & Dual-Seed Niche Packs**:
  - Reorganized the left navigation around creator workflows (`Viral Outliers`, `Hot Trends`, `Channel Watchlist`, `Creator Lab`, `Saved Bookmarks`, `Swipe Library`, and `Recent Lookups`) with isolated result pools, a unified top scope bar, pre-scan API quota estimation, and 1-click Cover Grid / Compact Leaderboard Table switching.
  - Added **Hot Trends** short-window breakout discovery (`24h`, `5d`, `7d`, `14d`, `30d`) powered by dual-engine `order=viewCount` search, hourly `VPH` velocity, daily view velocity, `velocity_multiplier`, and a Top-45 channel quota guardrail alongside long-horizon `3.5x--500x` **Viral Outliers** scouting.
  - Upgraded the Niche Pack Editor with dual-track seeds (`Keyword Seeds` + `Benchmark Channel Seeds`) and individual per-seed enable/disable toggles, plus direct YouTube URL, 11-character video ID, and `@handle` / channel URL routing inside `Cmd+K` / `Ctrl+K`.
- **Split Master-Detail Channel Watchlist Workbench, 80 Curated Seeds & 0-Quota RSS / Batch Pruning**:
  - Rebuilt **Channel Watchlist** into a 120Hz split master-detail workbench with standardized `30px` group capsules (Lucide icons + monospace counts), `28px` segmented filter controls (`Today 24h / 5d / 7d / 30d / All`, duration, sort, and persistent roster collapse), an independent `v_virtual_list` left channel roster (`search` + 5 sort modes), and a `width_sensor`-driven right video feed with single-click creator stream focus.
  - Bundled an audited 80-channel curated seed catalog across creator verticals with TXT/JSON import/export, batch group assignment, and 0-quota YouTube Atom RSS fast scanning.
  - Added event-driven 0-quota channel health diagnostics (`All`, `Active`, `Dormant >90d`, and `Low SNR` for Shorts-heavy or paid-ad-skewed feeds) and checklist batch pruning (`>90d`, `>180d`, `+Low SNR`) backed by atomic SQLite `SAVEPOINT` removal with automatic empty-group fallback.
- **Full-Width Focused Video Detail Studio & Retention / Storyboard Forensics**:
  - Replaced the narrow right-hand inspector drawer with a full-width Focused Video Detail Studio (`1080px` centered hero + 4 wide tabs, `Cmd+I` / `Esc` / `1--4` tab hotkeys / `J` & `K` batch stepping) that preserves 100% of originating scroll and filter state on return.
  - Added clickable 15-upload chronological baseline bars, cleaned & deduplicated video description reference link extraction, official YouTube chapter parsing, and audience comment signal mining (questions, pain points, debates).
  - Added lazy `Most Replayed` 100-point retention curve extraction, a 40-bin `Storyboard` hover film study strip, `SponsorBlock` segment markers, pacing telemetry, and act-by-act `StoryBlueprint` synthesis with `?t=` timestamp deep links.
- **Creator Lab, 180px Feed Shadow-Boxing, Topic Comparison & Atomic Swipe Library**:
  - **Creator Lab**: 50-upload channel audit featuring a 15-upload packaging wall, top-outlier vs channel-median DNA contrast, and optional side-by-side **My Channel** benchmarking.
  - **180px Feed Shadow-Boxing**: Interactive blind-test sandbox that injects local draft thumbnails and titles at true `180px` mobile feed scale amidst real niche outliers.
  - **Multi-Video Topic Comparison & Tool-Agnostic `SourceDossier` (`outspike.source_dossier.v1`)**: Select `2--5` videos for zero-quota horizontal comparison briefs or export objective single/multi-video `SourceDossier` bundles (hard metrics, cleaned description links, chapters, chapter-segmented transcripts, `Most Replayed` Top 3 quotes, and viewer debates) in Markdown or JSON.
  - **Video Study Notes & Atomic Swipe Library**: Per-video study notes and workflow status tags (`Inbox`, `Studying`, `Adaptable`, `Archived`) automatically injected into AI prompts, plus structured clipping of reusable `Hooks`, `Title Frames`, `Cover Compositions`, and `Transitions` with tag filtering and one-way Markdown/JSON export.
- **Zero-GPUI Headless CLI (`outspike-cli`) & 5-Locale Compile-Time Typed i18n**:
  - Shipped `outspike-cli` sharing the desktop SQLite WAL database, `settings.json` proxy config, and encrypted API key vault (`scan`, `watchlist hot`, `inspect`, `channel`, `compare`, `blueprint`, `dossier`, `atoms search`) with clean `stdout` JSON/Markdown output for scripts and automated pipelines.
  - Expanded compile-time typed TOML localization to 5 languages (`English`, `简体中文`, `繁體中文`, `日本語`, `한국어`) across the desktop UI, 4 AI Prompt Studio templates, Markdown briefings, and CLI (`--lang`), with `Cmd+L` / `Ctrl+L` instant zero-reload toggling between your two most recent languages.

### Fixed

- **Video Detail & Caption Cache Hygiene**: Cached per-video forensic inspection state across rapid video switches and recorded known captionless videos so navigating back never triggers redundant network probes.
- **Serialized Watchlist SQLite Persistence & Bounded Group Picker**: Routed all background `watched_channels` writes (channel adds, seed imports, Creator Lab profile syncs, and batch pruning) through a single causal FIFO drainer queue to eliminate multi-threaded write races, and added bounded vertical scrolling to the Group Editor channel picker for `80+` channel rosters.
- **Saved Bookmarks & Curated Seed Catalog Accuracy**: Bypassed discovery subscriber/multiplier caps when filtering `Saved Bookmarks`, included saved study notes in keyword search, and replaced 404, squatted, or dormant handles in the curated Watchlist seed catalog.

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

[Unreleased]: https://github.com/wuyexiong/outspike/compare/v0.2.2...HEAD
[0.2.2]: https://github.com/wuyexiong/outspike/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/wuyexiong/outspike/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/wuyexiong/outspike/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/wuyexiong/outspike/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/wuyexiong/outspike/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/wuyexiong/outspike/releases/tag/v0.1.0
