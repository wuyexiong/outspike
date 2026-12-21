# Outspike -- Agent Guide

Outspike is a native, local-first, GPU-accelerated YouTube outlier video scout and forensic teardown studio written in Rust (`Edition 2024`, `MSRV 1.100.0`) with `gpui-kit 1.0.0` (`gpui = "=0.3.0"`). It ships on macOS, Windows 10/11, and Linux with zero paid backend (BYOK free YouTube Data API v3 quota) and is dual-licensed under MIT OR Apache-2.0.

This file is the canonical agent contract: workspace boundaries, non-negotiable invariants, platform pitfalls, and verification gates. Deep design specs and build/packaging recipes live in `docs/` -- read them on demand before making structural changes.

## Architecture Map

| Crate / Path | Role & Hard Boundary |
|---|---|
| `crates/outspike-core` | Pure domain models, 4-stage YouTube outlier funnel, Shorts/paid-ad guards, 15-upload median & streak scoring, timedtext/VTT + `yt-dlp` transcript parser, 4 bilingual AI prompt builders, RFC 4180 UTF-8 BOM CSV & JSON exporters, i18n (`PRIMARY_MOD`, `os_credential_vault_name`), 3-tier proxy resolution (`ureq 3` + `rustls`), `configure_hidden_command`. **Zero GPUI dependency. Zero Tokio.** |
| `crates/outspike-storage` | Bundled SQLite (`WAL`), OS credential vault (`keyring`: Keychain / Credential Manager / Secret Service), atomic `settings.json` (`AtomicWriteFile`), DST-aware `America/Los_Angeles` quota ledger, concurrent proxied thumbnail cache, Downloads export writer. **Zero GPUI dependency. Zero Tokio.** |
| `src/` (`outspike` root crate) | Native 120Hz GPU UI (`gpui-kit 1.0.0`): app bootstrap & global action bindings (`lib.rs`, `main.rs`, `actions.rs`), `GlobalStore` / `AppStore` (`states/app_store.rs`), dual-theme design tokens & control sizing (`theme.rs`), Lucide SVG bundle (`assets.rs`), dialogs (`dialogs/`), views (`views/`), cards & pills (`components/`). |
| `tests/headless_ui_suite.rs` | `#[gpui_kit::test]` headless window integration & layout regression suite. |
| `scripts/`, `build.rs` | Static CI gates (`check-static-gates.py`), cross-platform packaging (`package-macos.sh`, `package-windows.ps1`, `windows/outspike.iss`), icon generation (`generate-icons.py`), Windows resource embedding (`build.rs`). |

### Deep Reference Docs (read on demand)

- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) -- Toolchain setup, build/test commands (including Windows PowerShell), packaging, release artifacts.
- [docs/GPUI_ARCHITECTURE_SPEC.md](docs/GPUI_ARCHITECTURE_SPEC.md) -- `BC-01`..`BC-10` `gpui-kit 1.0.0` architecture background.
- [docs/WINDOWS_ADAPTATION_SPEC.md](docs/WINDOWS_ADAPTATION_SPEC.md) -- `WIN-BC-01`..`WIN-BC-08` Windows 10/11 adaptation specs.
- [docs/PRD.md](docs/PRD.md) -- Product requirements and scoring funnel design.
- **Precedence**: `docs/PRD.md`, `GPUI_ARCHITECTURE_SPEC.md`, and `WINDOWS_ADAPTATION_SPEC.md` are historical design blueprints whose code snippets may lag `HEAD`. When a doc conflicts with code or tests, current `HEAD` source and tests are authoritative.

## Evidence, Root-Cause & Single Source of Truth

- Treat every bug report, issue, or review comment as a hypothesis. Verify it against current `HEAD` and direct source/test evidence before editing.
- Scope code searches to `src/`, `crates/`, `tests/`, or `git grep` -- avoid unindexed whole-repo greps over multi-megabyte `target/` and `dist/` artifacts.
- Fix the verified root cause at its owning module and lifecycle boundary. Do not paper over broken invariants with compatibility shims or silent fallbacks.
- Consolidate duplicated policy on the **second** copy, not the third (for example, static gates in `scripts/check-static-gates.py`, control sizing helpers in `src/theme.rs`, hidden subprocess flags in `outspike_core::configure_hidden_command`).
- Prefer compile-time lints, types, or automated tests over prose reminders whenever an invariant is mechanically checkable.

## Non-Negotiable Workspace Invariants

### Zero-Emoji Policy (CI-Enforced)

- Source files, tests, comments, scripts, HTML prototypes, and Markdown docs (including `README.md`, `README.zh-CN.md`, and `AGENTS.md`) must contain **zero Unicode emoji or symbol glyphs** in `U+1F000..U+1FAFF`, `U+2600..U+27BF`, or `U+FE0F` (1:1 with `outspike_core::niche_presets::contains_forbidden_emoji` and `scripts/check-static-gates.py`).
- `U+2600..U+27BF` includes common checkmarks and dingbats such as `U+2713` and `U+26A1`. Use plain ASCII (`Yes`, `Native`, `-`) or Lucide vector SVGs instead. CI's `zero-emoji-and-fmt` job fails on any violation.

### Rust, Lints & Single Async Runtime

- **Toolchain (`BC-02`)**: Rust Edition 2024, `rust-version = "1.100.0"` (pinned in `rust-toolchain.toml` because `gpui-pre-macros = "=0.3.16"` requires `str::trim_prefix`).
- **Workspace Lints under `-D warnings`**: Every crate inherits `[lints] workspace = true` from root `Cargo.toml` (`unsafe_code = "deny"`, `undocumented_unsafe_blocks = "deny"`, `unwrap_used = "deny"`, `dbg_macro = "deny"`, `todo = "deny"`, plus `clippy::pedantic`, `expect_used`, `exit`, `allow_attributes`, and `allow_attributes_without_reason` at `warn`). Because CI runs `clippy --all-targets -- -D warnings`, **never use `.unwrap()`, `.expect()`, `std::process::exit`, or `#[allow(...)]` even in tests** -- use `?` / `.unwrap_or_else(|e| panic!(...))` and `#[expect(lint, reason = "...")]` (plus `// SAFETY:` if targeted OS FFI ever requires `unsafe`).
- **Zero Tokio**: Never add `tokio` to the dependency graph. Run all background HTTP, SQLite, thumbnail, and export work on GPUI's native `smol` `background_executor`, guarded by monotonic tokens (`scan_generation`, `materials_generation`, `packs_mutation_epoch`) so stale async completions are dropped.
- **Error Types & Secret Hygiene**: `outspike-core` and `outspike-storage` return structured `thiserror` errors; the UI root crate may use `anyhow`. Keep the YouTube API key exclusively in `outspike_storage::secrets` (OS credential vault, or `0600` fallback when isolated) -- never persist or log it into `settings.json`, SQLite, exports, or `tracing` output.
- **Single GPUI Identity (`BC-01`)**: Never add `gpui` directly to `Cargo.toml`; keep `extern crate gpui_kit as gpui;` at crate/integration-test roots (`src/lib.rs`, `tests/*.rs`) so GPUI derive/test macros resolve through `gpui-kit`. After `Cargo.toml` or `Cargo.lock` edits, verify `cargo tree -i gpui` resolves to one `gpui = "=0.3.0"` and `cargo tree -i gpui-pre` returns nothing.

## GPUI Kit 1.0.0 UI & State Contracts (`src/`)

- **Async `open_window` & Startup Visibility (`BC-03`)**: `gpui_kit::open_window` returns `Task<Result<...>>` -- always call `.detach_and_log_err(cx)` or `.await` (discarding it cancels window creation). Keep `show: cfg!(not(target_os = "macos"))` in `WindowOptions`: Windows/Linux must stay `show: true` or unmapped windows never receive `WM_PAINT` / first-frame signals.
- **Lucide Icons (`BC-04`, `BC-05`)**: Always import `gpui_kit::assets::IconName` (1,830 icons), never `gpui_kit::component::IconName`. Any icon outside the 107 defaults **must** be registered in `icon_assets!(OutspikeIcons, ...)` in `src/assets.rs` or it renders silently blank. Adding a Niche Pack icon requires updating `CURATED_PACK_ICONS` (`outspike-core`), `try_parse_pack_icon`, and `OutspikeIcons` (`src/assets.rs` unit tests verify all three across `src/`, `crates/`, and `tests/`).
- **Re-Entrant Dialog Closures (`BC-07`)**: `open_dialog` and `open_sheet` closures run on every redraw. Construct all `Entity<InputState>` and stateful children *before* calling `open_dialog` and move them in; guard first-open focus with a `Cell<bool>`.
- **Theme, Zero-Green Palette & Control Sizing (`BC-10`, `src/theme.rs`)**:
  - Always switch themes via `theme::apply_outspike_theme(...)` so `14px` `DESKTOP_BASE_FONT_SIZE`, Outspike's custom palette, and BottomRight toast docking above `STATUSBAR_HEIGHT` are restored after `Theme::change`.
  - **Zero-Green Rule**: `OutspikePalette` bans green/lime hues (enforced by `src/theme.rs` tests; success/active states use Cobalt Blue / Sky Cyan). Prefer `OutspikePalette` tokens over hardcoded `rgb(...)` literals in views, and never hardcode green hues.
  - Anchor every `Select` with `theme::fixed_select_box` / `theme::full_width_select_box` and every single-line `Input` with `theme::fixed_height_input`, using canonical height tokens (`TOPBAR_CONTROL_HEIGHT = 30px`, `FILTER_CONTROL_HEIGHT = 28px`, `FORM_CONTROL_HEIGHT = 32px`, `PRIMARY_CTA_HEIGHT = 34px`, `SIDEBAR_ITEM_HEIGHT = 34px`).
- **Layout & Image Clipping (`BC-08`, `BC-09`)**: Fixed-width `ResizablePanel` panes require `.fixed().flex_none()`; `gpui::img(...)` inside rounded containers must apply `.rounded(...)` / `.rounded_t(...)` on the `img` element itself.
- **Bounded Image Caches (`src/image_cache.rs`)**: Never call bare `gpui::img(path)` for dynamic/scrollable/user-data images (bare `img` falls back to GPUI's unbounded global `App::loading_assets` map and leaks decoded bitmaps & GPU textures until restart). Always bind a scoped `Entity<BoundedImageCache>` directly via `img(...).image_cache(&cache)` (plus `div().image_cache(...)` on virtual-list containers -- avoid `gpui::image_cache(...)` around `v_virtual_list`, since `ImageCacheElement::prepaint` does not push the cache stack), downscale off the UI thread, and flush on `StoreEvent::CachesCleared`. Global asset caching is reserved strictly for tiny, fixed embedded UI icons.
- **Subscriptions, Quota & Test Guards**: Views must store `_subscriptions: Vec<Subscription>` (dropping a `Subscription` silently unregisters it). Clicking an empty Niche Pack must never auto-trigger a YouTube API scan (protects daily 10K quota). Synthetic headless UI tests must call `store.set_auto_network_fetch(false)` so fake IDs never dial YouTube.
- **Window Lease Re-Entry & Native Edit Menu**: Global action handlers in `src/lib.rs` calling `win_handle.update(cx, ...)` must defer via `cx.defer(...)` so updates run after the outer `Window` lease returns. Keep `MenuItem::os_action` (`Copy`/`Cut`/`Paste`/`Undo`/`Redo`/`SelectAll`) in `src/actions.rs` so macOS `Cmd+V` works in dialogs.
- **Stable Test Selectors**: Before renaming or removing any `.id(...)` in `src/`, grep `tests/headless_ui_suite.rs` and `src/lib.rs` unit tests -- 35+ topbar, sidebar, filter, card, inspector, and dialog IDs are asserted.

## Windows & Cross-Platform Contracts

`macOS-green` proves **nothing** about `#[cfg(target_os = "windows")]` or `#[cfg(target_os = "linux")]` branches. Whenever you edit cfg-gated code, manually audit imports, types, and call signatures across all OS branches, and report clearly which OS targets were locally verified vs deferred to CI.

- **No Duplicate Windows Manifest (`WIN-BC-01`)**: `gpui 0.3.0` already embeds `1 RT_MANIFEST`. Never call `set_manifest` or `set_manifest_file` in `build.rs` (causes MSVC `CVT1100` link failure).
- **Windows Icon Resource (`WIN-BC-02`)**: Keep `res.set_icon_with_id("assets/icon.ico", "1")` in `build.rs`. `assets/icon.ico` must stay a valid >= 6-frame PNG-in-ICO file (verified by `scripts/check-static-gates.py`; regenerate via `python3 scripts/generate-icons.py <source.png>` -- omitting `<source.png>` overwrites `assets/icon.*` with the legacy procedural fallback).
- **TitleBar Drag Occlusion (`WIN-BC-03`)**: Every interactive control or input container inside `TitleBar` must call `.occlude()` (and keep left-mouse `prevent_default()`) so Win32 `HTCAPTION` does not swallow clicks or maximize on double-click. Keep `TitlebarOptions.title` set to `Some("Outspike".into())` and minimum window size at `1120x640`.
- **No Console Flash & Smoke Hook (`WIN-BC-04`, `WIN-BC-05`)**:
  - Keep `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in `src/main.rs` and the `OUTSPIKE_SMOKE_TEST=1` / `OUTSPIKE_SMOKE_MARKER_FILE` hook in `src/lib.rs`.
  - Every Windows-reachable `std::process::Command` across the workspace (`yt-dlp`, `reg query`, etc.) must pass through `outspike_core::configure_hidden_command` (`CREATE_NO_WINDOW`).
- **Proxy Semantics (`WIN-BC-06`)**: `proxy_url == ""` means auto-follow OS manual system proxy (macOS `scutil` / Windows WinINET registry / env vars; no PAC); `proxy_url == "none"` forces direct connection (including passing `--proxy ""` to `yt-dlp`). Never coerce empty proxy back to `DEFAULT_LOCAL_PROXY` on save.
- **Static CRT & Cross-Platform Copy/Exports (`WIN-BC-07`, `WIN-BC-08`)**: Keep `RUSTFLAGS="-C target-feature=+crt-static"` in `scripts/package-windows.ps1` (zero `VCRUNTIME140.dll` dependency). Never hardcode `Cmd+` or `macOS Keychain` / `钥匙串` in user-facing UI text -- use `outspike_core::i18n::PRIMARY_MOD` and `os_credential_vault_name(locale)`. Keep UTF-8 BOM (`outspike_core::export::CSV_UTF8_BOM`) on CSV exports for Windows Excel CJK compatibility.

## Build, Run & Tiered Verification

### Always Isolate Local State

When running tests, smoke checks, or throwaway dev launches, always set `OUTSPIKE_CONFIG_DIR` to a temporary directory so you never touch personal SQLite cache, settings, Downloads, or the OS credential vault (`OUTSPIKE_DISABLE_KEYCHAIN=1` also forces `0600` file-backed secrets; see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for Windows PowerShell syntax):

```sh
OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace
```

### Verification While Iterating (Fast Path)

Note that root `Cargo.toml` sets `default-members = ["."]`, so bare `cargo test` / `cargo clippy` skips `outspike-core` and `outspike-storage` -- always pass `-p <crate>` or `--workspace`. Pick the narrowest check that can disprove your change first:

1. **Inner loop**:
   - Domain/storage edits: `cargo check -p outspike-core` / `cargo test -p outspike-core <test_name>` or `-p outspike-storage`
   - UI edits: `cargo check --tests` and focused headless tests: `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --test headless_ui_suite <test_name>`
   - Startup/bootstrap edits (`src/lib.rs`, `src/main.rs`, `WindowOptions`, assets): `#[gpui_kit::test]` bypasses `outspike::run()`; verify real first-frame GPU startup with `OUTSPIKE_SMOKE_TEST=1 OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo run`
   - Locale test locks: in `tests/headless_ui_suite.rs`, `GLOBAL_LOCALE_LOCK` is a `RwLock<()>` -- tests mutating locale away from `"en"` must hold `.write()`, and tests assuming `"en"` must hold `.read()`. In `src/lib.rs` unit tests, acquire `UNIT_LOCALE_LOCK`.
2. **Stabilization**: Run `cargo clippy -p <changed_crate> --all-targets -- -D warnings` once edits settle.
3. **Pre-commit / pre-push local gate** (1:1 mirror of `.github/workflows/ci.yml` -- run on the final tree before committing or pushing):
   - `python3 scripts/check-static-gates.py` (scans tracked **and untracked** non-binary files for Zero-Emoji and verifies the >= 6-frame PNG-in-ICO `assets/icon.ico`)
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace`

## Docs, Git & Maintaining Guidance

- **Bilingual User Docs**: Keep `README.md` and `README.zh-CN.md` synchronized whenever user-visible features, shortcuts, proxy/storage behavior, or installation steps change.
- **Conventional Commits**: `type(scope): imperative lowercase description` (types: `feat fix refactor chore docs ci perf style build test`; scopes such as `core`, `storage`, `ui`, `export`, `windows`, `macos`, `linux`, `readme`, `ci`, `release`, `assets`). Keep commits small and single-purpose.
- **No AI Attribution**: Never add "Generated with ...", AI co-author trailers, or bot signatures to commits, PRs, or issues.
- **Maintaining This File**: `AGENTS.md` is the single canonical file; `.claude/CLAUDE.md` only imports it (`@../AGENTS.md`). Add rules only for non-obvious, recurring, actionable pitfalls. During ordinary feature or bug work, suggest guidance edits in your response rather than modifying `AGENTS.md` as a side effect unless explicitly asked.
