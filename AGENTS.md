# Outspike -- Agent Guide

Outspike is a native, local-first, GPU-accelerated YouTube outlier video scout and forensic teardown studio written in Rust (`Edition 2024`, `MSRV 1.100.0`) with `gpui-kit 1.0.0` (`gpui = "=0.3.0"`). It ships on macOS, Windows 10/11, and Linux with zero paid backend (BYOK free YouTube Data API v3 quota) and is dual-licensed under MIT OR Apache-2.0.

This file is the canonical agent contract: workspace boundaries, submodule navigation, non-negotiable invariants, platform pitfalls, and verification gates. Deep design specs and build/packaging recipes live in `docs/` -- read them on demand before making structural changes.

## Architecture & Submodule Map

| Crate / Path | Role & Hard Boundary |
|---|---|
| `crates/outspike-core` | Pure domain models, 4-stage YouTube outlier funnel, Shorts/paid-ad guards, 15-upload median & VPH/streak scoring, Watchlist RSS & SNR health, Creator Lab DNA, `Most Replayed`/storyboard forensics, timedtext/VTT + `yt-dlp` transcripts, 4 5-locale AI prompts, `TopicComparisonBrief` & `StoryBlueprint`, `SourceDossier`, RFC 4180 UTF-8 BOM CSV/JSON exporters, compile-time typed 5-locale TOML i18n (`locales/*.toml` + `build.rs`), 3-tier proxy (`ureq 3` + `rustls`), `configure_hidden_command`. **Zero GPUI. Zero Tokio.** |
| `crates/outspike-storage` | Bundled SQLite (`WAL`), OS credential vault (`keyring` + `0600` AEAD fallback), atomic `settings.json`, DST-aware `America/Los_Angeles` quota ledger, Watchlist TXT/JSON & curated-seed merger (`watchlist_io.rs`), concurrent proxied thumbnail/storyboard cache, Downloads export writer. **Zero GPUI. Zero Tokio.** |
| `crates/outspike-cli` | Headless CLI sharing SQLite, settings, and encrypted vault (`inspect`, `channel`, `compare`, `blueprint`, `atoms search`, `watchlist hot`, `scan`, `dossier`). **Zero GPUI. Zero Tokio.** |
| `src/` (`outspike` root crate) | Native 120Hz GPU UI (`gpui-kit 1.0.0`): bootstrap & global actions (`lib.rs`, `main.rs`, `actions.rs`), `GlobalStore` / `AppStore` (`states/app_store/`), dual-theme tokens & control sizing (`theme/`), Lucide SVG bundle (`assets.rs`), Bounded LRU image caches (`image_cache.rs`), dialogs (`dialogs/`), views (`views/`), cards/pills/banners (`components/`). |
| `tests/`, `crates/*/tests/` | Single-binary integration suites (`tests/headless_ui_suite.rs` -> `tests/headless_ui/*`; `core_suite.rs` -> `core_cases/*`; `storage_suite.rs` -> `storage_cases/*`; `cli_suite.rs`). |
| `scripts/`, `build.rs` | Static CI gates (`check-static-gates.py`), packaging (`package-macos.sh`, `package-windows.ps1`, `windows/outspike.iss`), icon generation (`generate-icons.py`), Windows icon resource (`build.rs`). |

### Submodule Directory Index (read targeted `400--890`-line files instead of broad greps)

| Domain Directory | Submodules |
|---|---|
| `crates/outspike-core/src/` | `models/{mod,scan_quota,studio}` \| `niche_presets` (+ `niche_presets/anchors`) \| `youtube_api/{mod,proxy,client,funnel,direct_lookup,watchlist_rss,watchlist_sync}` \| `retention/{mod,heatmap,storyboard}` \| `briefing/{mod,comparison,blueprint,inspect_markdown,reports_markdown}` \| `dossier/{mod,links,synthesis,render,tests}` |
| `crates/outspike-storage/src/db/` | `mod` (WAL/migrations) \| `cache_quota` (`SqliteApiCache`/PT quota) \| `outliers_packs` \| `watchlist_db` \| `forensics_creator` \| `notes_swipes` |
| `crates/outspike-cli/src/` | `lib` (types/dispatch) \| `args` \| `discovery` (`scan`/`watchlist hot`/`atoms`) \| `forensics` (`inspect`/`channel`/`compare`/`blueprint`/`dossier`) \| `output` |
| `src/states/app_store/` | `mod` (fields/events/cold-start) \| `pools` \| `scan_filters` \| `scan_jobs` \| `packs_settings` \| `settings_prefs` \| `video_detail` \| `watchlist` \| `watchlist_jobs` \| `creator_lab` \| `forensics` \| `compare_export` \| `notes_swipes` |
| `src/views/` & `src/dialogs/` | `{workspace,sidebar,recent_lookups,swipe_library}.rs` \| `radar_grid/{mod,scope_bar,filter_bar,compact_table,watchlist_banner,watchlist_roster/{mod,row_focus},compare_bar,shadowbox_bar,banners_empty}` \| `inspector/{mod,render_shell,legibility_stage,study_note_panel,tab_math,description_refs,tab_comments,tab_script,blueprint_panel,film_strip,retention_cards,tab_prompt,tests}` \| `creator_lab/{mod,dna_contrast,packaging_wall}` \| `dialogs/{watchlist_dialog/{mod,import_dialog,group_dialog,batch_assign_dialog},settings_dialog/{mod,workbench,general_page,appearance_page},pack_editor_dialog/{mod,seed_columns,open_modal},swipe_atom_dialog.rs}` \| `theme/{mod,presets,controls}` \| `components/{outlier_card,shadowbox_card,dialog_error_banner}.rs` |
| `tests/headless_ui/` | `bootstrap_layout` \| `settings_theme` \| `navigation_v1` \| `radar_modes` \| `radar_packs_export` \| `watchlist` \| `watchlist_split_roster` \| `creator_lab` \| `forensics_inspector` \| `video_detail_studio` \| `compare_dossier` \| `shadowbox_swipe` |

### Deep Reference Docs (read on demand)

- [docs/PRODUCT_EVOLUTION_ROADMAP.md](docs/PRODUCT_EVOLUTION_ROADMAP.md) -- Active `< 12 KB` North Star guardrails, anti-pitfall decisions, Stage 1--5 module map, and Deferred Backlog.
- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) -- Toolchain setup, build/test commands (including Windows PowerShell), packaging, release artifacts.

## Evidence, Root-Cause & Context Hygiene

- **Verify Before Editing**: Treat every report or review comment as a hypothesis; verify against `HEAD` source/tests first. Scope searches to targeted submodules or `git grep` -- never grep `target/` or `dist/`.
- **Root-Cause & Deduplication**: Fix root causes at their owning module boundary without silent shims. Consolidate duplicated policy on the **second** copy (`check-static-gates.py`, `src/theme/controls.rs`, `DialogErrorBanner`, `configure_hidden_command`).
- **File Granularity & Test Binaries**: Keep `.rs` files `<= 900` lines; split files `> 1,000` lines into `foo/mod.rs` + `impl SuperStruct` child submodules using private / `pub(super)` visibility and `pub use` re-exports. Keep **one top-level integration test file per crate** (`tests/headless_ui_suite.rs`, `core_suite.rs`, `storage_suite.rs`) routing to subdirectory modules -- never add extra top-level `tests/*.rs` files (each links a multi-hundred-MB GPUI binary).
- **Roadmap & README Hygiene**: Keep `docs/PRODUCT_EVOLUTION_ROADMAP.md` `< 12 KB` (historical stage logs belong in git history, not active prompt docs). Synchronize bilingual `README.md` and `README.zh-CN.md` on user-visible feature/CLI/shortcut changes or stage wrap-ups, not internal refactors or substeps.

## Non-Negotiable Workspace Invariants

### Zero-Emoji Policy (CI-Enforced)

- All source files, tests, comments, scripts, JSON catalogs, HTML prototypes, and Markdown docs (including `README*.md` and `AGENTS.md`) must contain **zero Unicode emoji or symbol glyphs** in `U+1F000..U+1FAFF`, `U+2600..U+27BF` (includes `U+2713`, `U+26A1`), or `U+FE0F` (enforced by `contains_forbidden_emoji` and `scripts/check-static-gates.py`). Use plain ASCII or Lucide SVGs.

### Rust, Lints & Single Async Runtime

- **Toolchain (`BC-02`)**: Rust Edition 2024, `rust-version = "1.100.0"` (`rust-toolchain.toml`, required by `gpui-pre-macros = "=0.3.16"`).
- **Workspace Lints under `-D warnings`**: Every crate inherits `[lints] workspace = true` (`unsafe_code = "deny"`, `undocumented_unsafe_blocks = "deny"`, `unwrap_used = "deny"`, `dbg_macro = "deny"`, `todo = "deny"`, plus `clippy::pedantic`, `expect_used`, `exit`, `allow_attributes`, `allow_attributes_without_reason` at `warn`). **Never use `.unwrap()`, `.expect()`, `std::process::exit`, or `#[allow(...)]` even in tests** -- use `?` / `.unwrap_or_else(|e| panic!(...))` and `#[expect(lint, reason = "...")]`.
- **High-Frequency `clippy::pedantic` Rules**: Pass read-only inputs as `&[T]` / `&str` instead of owned `Vec<T>` / `String` (`needless_pass_by_value`); collapse nested conditionals with Edition 2024 `if cond && let Some(...) = ...` (`collapsible_if`) and `let Some(...) = ... else { ... }` (`manual_let_else`); inline format vars `format!("{x}")`; and in tests assert length/emptiness directly (`assert_eq!(v.len(), 0)` / `assert_ne!(s, "")` / `assert!(v.is_empty())`, never `assert_eq!(v.is_empty(), true)`).
- **Zero Tokio**: Never add `tokio`. Run background HTTP, SQLite, thumbnail, and export tasks on GPUI's native `smol` `background_executor`, guarded by monotonic tokens (`scan_generation`, `materials_generation`, `packs_mutation_epoch`).
- **Error Types & Secret Hygiene**: `outspike-core` and `outspike-storage` return `thiserror` errors; UI/CLI may use `anyhow` / typed CLI errors. Keep the YouTube API key strictly in `outspike_storage::secrets` -- never in `settings.json`, SQLite, exports, or logs.
- **Single GPUI Identity (`BC-01`)**: Never add `gpui` directly to `Cargo.toml`; keep `extern crate gpui_kit as gpui;` at `src/lib.rs` and `tests/headless_ui_suite.rs`. After `Cargo.toml`/`Cargo.lock` edits, verify `cargo tree -i gpui` resolves to one `gpui = "=0.3.0"` and `cargo tree -i gpui-pre` is empty.

## GPUI Kit 1.0.0 UI & State Contracts (`src/`)

- **Async `open_window` & Visibility (`BC-03`)**: Always `.detach_and_log_err(cx)` or `.await` `gpui_kit::open_window`. Keep `show: cfg!(not(target_os = "macos"))` in `WindowOptions` so Windows/Linux map and receive first-frame paint signals.
- **Lucide Icons (`BC-04`, `BC-05`)**: Import `gpui_kit::assets::IconName` (never `gpui_kit::component::IconName`). Register non-default icons in `OutspikeIcons` (`src/assets.rs`); Niche Pack icons require 3-point sync (`CURATED_PACK_ICONS`, `try_parse_pack_icon`, `OutspikeIcons`, verified by `src/assets.rs` tests).
- **Re-Entrant Dialog Closures (`BC-07`)**: `open_dialog`/`open_sheet` closures run every redraw -- construct all `Entity<InputState>`/`TextareaState`/`SelectState` *before* `open_dialog`, guard initial focus with `Cell<bool>`, and render validation errors with `DialogErrorBanner`.
- **Theme, Zero-Green Palette & Control Sizing (`BC-10`, `src/theme/`)**:
  - Switch themes exclusively via `theme::apply_outspike_theme(...)` (restores `14px` base font, custom palette, and toast docking above `STATUSBAR_HEIGHT`).
  - **Zero-Green Rule**: `OutspikePalette` bans green/lime hues (enforced by `src/theme/tests.rs`; use Cobalt Blue / Sky Cyan tokens, never hardcoded green `rgb(...)`).
  - Wrap `Select` in `fixed_select_box`/`full_width_select_box` and single-line `Input` in `fixed_height_input` (`TOPBAR_CONTROL_HEIGHT = 30px`, `FILTER_CONTROL_HEIGHT = 28px`, `FORM_CONTROL_HEIGHT = 32px`, `PRIMARY_CTA_HEIGHT = 34px`, `SIDEBAR_ITEM_HEIGHT = 34px`).
- **Layout, Clipping & Bounded Image Caches (`BC-08`, `BC-09`, `src/image_cache.rs`)**: Fixed `ResizablePanel` panes require `.fixed().flex_none()`; apply `.rounded(...)` on `gpui::img(...)` itself. Never call bare `gpui::img(path)` for dynamic/user images (leaks `App::loading_assets`); bind `Entity<BoundedImageCache>` via `img(...).image_cache(&cache)` (and `div().image_cache(...)` on virtual-list containers), downscale off the UI thread, and flush on `StoreEvent::CachesCleared`.
- **Subscriptions, Quota, Window Lease & Selectors**: Store `_subscriptions: Vec<Subscription>`. Clicking an empty Niche Pack must never auto-scan; synthetic tests must call `store.set_auto_network_fetch(false)`. Global actions updating `win_handle` in `src/lib.rs` must wrap in `cx.defer(...)`; keep `MenuItem::os_action` in `src/actions.rs`. Before changing any `.id(...)`, grep `tests/headless_ui/` and `src/lib.rs`.

## Windows & Cross-Platform Contracts

`macOS-green` proves **nothing** about `windows`/`linux` `#[cfg]` branches -- manually audit imports and signatures across all OS branches whenever editing cfg-gated code, and report local vs CI coverage.

- **Manifest & Icon (`WIN-BC-01`, `WIN-BC-02`)**: Never call `set_manifest*` in `build.rs` (`gpui 0.3.0` embeds `1 RT_MANIFEST`). Keep `res.set_icon_with_id("assets/icon.ico", "1")` and >= 6-frame PNG-in-ICO `assets/icon.ico` (`python3 scripts/generate-icons.py <source.png>`).
- **TitleBar, Subprocesses, Proxy & Copy (`WIN-BC-03`..`WIN-BC-08`)**: Call `.occlude()` on all interactive `TitleBar` children; keep `TitlebarOptions.title = Some("Outspike".into())` and `1120x640` min window size. Keep `windows_subsystem = "windows"` in `src/main.rs`, `OUTSPIKE_SMOKE_TEST=1` hook in `src/lib.rs`, and pass every `std::process::Command` through `outspike_core::configure_hidden_command`. Preserve proxy semantics (`""` = OS system proxy, `"none"` = direct / `--proxy ""`). Keep `+crt-static` in `scripts/package-windows.ps1`, `PRIMARY_MOD` / `os_credential_vault_name(locale)` in UI copy, and `CSV_UTF8_BOM` on CSV exports.

## Build, Run & Tiered Verification

Always isolate state with `OUTSPIKE_CONFIG_DIR="$(mktemp -d)"` (`OUTSPIKE_DISABLE_KEYCHAIN=1` forces `0600` file secrets). Because `default-members = ["."]`, always pass `-p <crate>` or `--workspace`:

1. **Inner loop**: `cargo test -p outspike-core <name>` / `-p outspike-storage` / `-p outspike-cli`; UI: `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --test headless_ui_suite <name>` (hold `GLOBAL_LOCALE_LOCK.write()` when mutating locale away from `"en"`, `.read()` otherwise; `UNIT_LOCALE_LOCK` in `src/lib.rs`); startup/bootstrap edits: `OUTSPIKE_SMOKE_TEST=1 OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo run`.
2. **Pre-commit / pre-push gate** (1:1 with `.github/workflows/ci.yml`):
   - `python3 scripts/check-static-gates.py` && `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace`

## Git & Maintaining Guidance

- **Commits**: Conventional Commits (`type(scope): imperative lowercase description`), small and single-purpose, **strictly zero AI attribution or bot trailers**.
- **Canonical Guidance**: `AGENTS.md` is canonical (`.claude/CLAUDE.md` only imports `@../AGENTS.md`). Keep `AGENTS.md` `<= 150` lines; suggest edits in responses rather than modifying it as a side effect unless explicitly asked.
