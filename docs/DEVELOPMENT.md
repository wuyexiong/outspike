# Developing Outspike

This guide covers toolchain setup, workspace architecture, local verification, cross-platform packaging, and release pipelines for Outspike. For AI-agent invariants and strict code contracts, see [AGENTS.md](../AGENTS.md).

## Architecture Overview

Outspike splits pure domain logic and persistence cleanly from the native GPUI presentation layer:

```text
outspike/
├── crates/
│   ├── outspike-core/      # Pure domain & math engine (zero GPUI / zero Tokio)
│   │                       # 4-stage API funnel, median/VPH/streak scoring, Watchlist RSS & SNR health,
│   │                       # Creator Lab DNA, Most Replayed/storyboard forensics, timedtext/VTT parser,
│   │                       # 4 bilingual prompt builders, SourceDossier, CSV & JSON exporters, i18n
│   ├── outspike-storage/   # Local persistence & security layer (zero GPUI / zero Tokio)
│   │                       # Bundled SQLite (WAL), encrypted secret storage, atomic settings,
│   │                       # Pacific Time DST quota ledger, proxied concurrent thumbnail/storyboard cache
│   └── outspike-cli/       # Headless CLI engine sharing SQLite, settings & encrypted vault (zero GPUI / zero Tokio)
├── src/                    # Native 120Hz GPU UI (GPUI Kit 1.0.0 / official gpui =0.3.0)
│                           # Virtualized cover grid & compact leaderboard table, 15-bar baseline chart,
│                           # 40-bin film study strip, BC-07 modal dialogs, compile-time SVG icon verification
├── tests/                  # Single-binary #[gpui_kit::test] headless window & layout regression suite
├── scripts/                # Static Zero-Emoji/ICO CI gate, icon generation & macOS / Windows packaging scripts
└── docs/                   # Active product roadmap (PRODUCT_EVOLUTION_ROADMAP.md), development guide & README assets
```

### Engineering Highlights

- **Rust `1.100.0` (Edition 2024) + `gpui-kit 1.0.0`**: Single unified `gpui = "=0.3.0"` dependency tree rendering directly via Apple Metal (macOS), Direct3D 11 (Windows, static CRT with zero VC++ Redistributable dependency and embedded 6-resolution `assets/icon.ico`), and Vulkan/X11/Wayland (Linux) at 120Hz.
- **Zero-Tokio Single Async Runtime**: Every HTTP call, SQLite WAL transaction, thumbnail write, and file export runs on GPUI's native `smol` `background_executor` with monotonic generation tokens to discard stale results during rapid pack switching.
- **Pure-Rust TLS & Three-Tier Proxy Resolution**: Powered by `ureq 3` + `rustls` + `platform-verifier` (zero OpenSSL C dependency), supporting explicit HTTP/SOCKS5 proxies, environment variables, and automatic OS manual system proxy fallback (`scutil --proxy` on macOS, WinINET registry `Internet Settings` on Windows; PAC scripts are not executed).
- **Compile-Time Crash Prevention & Zero-Emoji Gate**: Enforces `unsafe_code = "deny"` and `unwrap_used = "deny"` workspace-wide, backed by full-source Lucide SVG asset verification, `#[gpui_kit::test]` headless window regression tests, and CI Zero-Emoji static scanning.

## Prerequisites

- **Rust `1.100.0`** (automatically pinned via [`rust-toolchain.toml`](../rust-toolchain.toml))
- **macOS**: Xcode Command Line Tools (`xcode-select --install`), macOS 12.0+
- **Windows 10 (1903+) / Windows 11**:
  - **`x86_64-pc-windows-msvc`** (primary release target): Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++** + **Windows 10/11 SDK**, plus `rustup`. (`ureq`/`rustls` uses `prebuilt-nasm`, so neither CMake nor NASM is required.)
  - **`aarch64-pc-windows-msvc`** (optional native ARM64): Additionally select **C++ Clang Compiler for Windows** (`clang-cl`) in Visual Studio Build Tools (required to compile `aws-lc-sys`).
  - *(Optional for installer)* Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`choco install innosetup -y`) to build the per-user `Setup.exe`.
- **Linux (Ubuntu/Debian)**:
  ```bash
  sudo apt-get install -y libdbus-1-dev libfontconfig1-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libxkbcommon-x11-dev libssl-dev pkg-config
  ```

## Build, Run & Test Locally

Always isolate local tests with `OUTSPIKE_CONFIG_DIR` so test runs never touch your personal SQLite database, Downloads folder, or OS credential vault:

```bash
# Clone the repository
git clone https://github.com/wuyexiong/outspike.git
cd outspike

# Launch optimized release binary
cargo run --release

# Run full unit + storage + SVG icon guard + headless GPUI window test suite
OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace

# Run strict workspace lints (matches CI)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check

# Run first-frame GPU startup smoke check in an isolated directory
OUTSPIKE_SMOKE_TEST=1 OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo run --release
```

On Windows PowerShell:

```powershell
$tmp = Join-Path $env:TEMP "outspike-dev-test"
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$env:OUTSPIKE_CONFIG_DIR = $tmp
cargo test --workspace
```

### Regenerating Icons

To update icons from a 1024px master PNG (or rebuild `assets/icon.icns` and the CI-verified 6-frame PNG-in-ICO `assets/icon.ico` from `assets/icon.png`), always pass the source PNG path (running with no arguments overwrites `assets/icon.*` with the legacy procedural fallback):

```bash
python3 scripts/generate-icons.py path/to/master-1024.png
# Or rebuild platform bundles from the current assets/icon.png:
python3 scripts/generate-icons.py assets/icon.png
```

## Packaging

### macOS (`Outspike.app` & `.dmg`)

```bash
./scripts/package-macos.sh
# Outputs:
#   target/aarch64-apple-darwin/release/bundle/osx/Outspike.app
#   dist/Outspike-aarch64-apple-darwin.dmg (+ .sha256)

# Skip the first-frame Metal GPU smoke check on headless CI runners
./scripts/package-macos.sh aarch64-apple-darwin --skip-smoke
```

Pass an explicit target triple (such as `x86_64-apple-darwin`) as the first argument to package an Intel build, and optional `--skip-smoke` (or `OUTSPIKE_SKIP_SMOKE=1`) on headless CI runners. Set `MACOS_CERT_NAME` to sign with a Developer ID certificate; otherwise the script ad-hoc signs locally.

### Windows (Portable `.zip` & Per-User `Setup.exe`)

```powershell
# Build static-CRT outspike.exe, run 30s first-frame D3D11 smoke test, and package portable ZIP + SHA256
pwsh -File scripts/package-windows.ps1

# Also build the per-user Inno Setup installer (requires Inno Setup 6 / ISCC.exe)
pwsh -File scripts/package-windows.ps1 -BuildInstaller

# Skip the GUI smoke check in headless CI environments
pwsh -File scripts/package-windows.ps1 -BuildInstaller -SkipSmoke

# Outputs:
#   target\x86_64-pc-windows-msvc\release\outspike.exe
#   dist\Outspike-x86_64-pc-windows-msvc.zip (+ .sha256)
#   dist\Outspike-x86_64-pc-windows-msvc-Setup.exe (+ .sha256)
```

### Linux (`.deb` & `.tar.gz`)

```bash
cargo install --locked cargo-deb@3.7.0
cargo build --release
mkdir -p dist
cargo deb --no-build -o dist/outspike-linux-x86_64.deb
tar -czvf dist/outspike-linux-x86_64.tar.gz -C target/release outspike
```

## CI & Release Pipelines

- **CI ([`.github/workflows/ci.yml`](../.github/workflows/ci.yml))**:
  1. `zero-emoji-and-fmt`: Runs `python3 scripts/check-static-gates.py` to enforce the repository-wide Zero-Emoji policy (`U+1F000..U+1FAFF`, `U+2600..U+27BF`, `U+FE0F`) and validate the 6-frame PNG-in-ICO header of `assets/icon.ico`, then checks `cargo fmt --all -- --check`.
  2. `lint-and-test`: Runs `cargo clippy --workspace --all-targets -- -D warnings` and isolated `cargo test --workspace` on `macos-15-intel`, `ubuntu-22.04`, and `windows-latest` (also manually triggerable via `workflow_dispatch`; `release.yml` still builds both `arm64` and `x64` macOS artifacts).
- **Release ([`.github/workflows/release.yml`](../.github/workflows/release.yml))**: Triggered on `v*` tags (or manual dispatch) to extract matching release notes from [`CHANGELOG.md`](../CHANGELOG.md) via `scripts/extract-changelog.py`, create/update the GitHub Release, and build/upload macOS (`arm64` cross-compiled via Xcode Universal SDK + native `x64` on `macos-15-intel`), Windows (`Setup.exe`, portable `.zip`), and Linux (`.deb`, `.tar.gz`) artifacts alongside `.sha256` checksums.

### Cutting a Release & Maintaining `CHANGELOG.md`

Outspike follows [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning 2.0.0](https://semver.org/), with an optional [`cliff.toml`](../cliff.toml) config for [`git-cliff`](https://git-cliff.org/):

1. Add user-facing entries under `## [Unreleased]` in [`CHANGELOG.md`](../CHANGELOG.md) as features or fixes land (or preview Conventional Commits with `git cliff --unreleased`).
2. When ready to cut `vX.Y.Z`:
   - Optionally generate a draft with `git cliff --tag vX.Y.Z -o CHANGELOG.md`, then lead the release section with a plain-language **`### Highlights`** block (2--4 user-benefit upgrade takeaways that Watch/Star subscribers can understand and share at a glance) before curating `Added` / `Changed` / `Fixed` / `Security` bullets (strictly Zero-Emoji), keeping an empty `## [Unreleased]` section on top.
   - Update `[workspace.package] version` and workspace dependency versions in root [`Cargo.toml`](../Cargo.toml), then run `cargo check --workspace` to refresh `Cargo.lock`.
   - Preview the exact GitHub Release body locally (including the automatic download, Discussions, and Star/Watch footer): `python3 scripts/extract-changelog.py vX.Y.Z`.
   - Run all local gates (`python3 scripts/check-static-gates.py`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace`).
   - Commit `chore(release): prepare vX.Y.Z`, create an annotated tag `git tag -a vX.Y.Z -m "Release vX.Y.Z"`, and push both `main` and the tag.

## Local Storage Paths

| Platform | Database & Preferences | Thumbnail Cache & Rolling Logs |
| :--- | :--- | :--- |
| **macOS** | `~/Library/Application Support/com.outspike.app/` | `~/Library/Caches/com.outspike.app/` |
| **Windows** | `%APPDATA%\outspike\outspike\config\` | `%LOCALAPPDATA%\outspike\outspike\cache\` |
| **Linux** | `$XDG_CONFIG_HOME/outspike/` (default `~/.config/outspike/`) | `$XDG_CACHE_HOME/outspike/` (default `~/.cache/outspike/`) |
| **Isolated Override** | `OUTSPIKE_CONFIG_DIR=/path/to/dir` | `$OUTSPIKE_CONFIG_DIR/cache/` |

> [!TIP]
> **Zero-Disk API Key Override**: Set `OUTSPIKE_YOUTUBE_API_KEY="AIzaSy..."` (for example via 1Password CLI `op run`) on any platform to supply the YouTube Data API v3 key strictly in memory without writing to disk or OS credential storage.

## Roadmap & Agent Contracts

- [`../AGENTS.md`](../AGENTS.md) -- Canonical workspace boundaries, submodule directory index, `BC-01`..`BC-10` GPUI invariants, and `WIN-BC-01`..`WIN-BC-08` cross-platform rules
- [`PRODUCT_EVOLUTION_ROADMAP.md`](PRODUCT_EVOLUTION_ROADMAP.md) -- Active product guardrails, anti-pitfall decisions, Stage 1--5 module overview, and Deferred Backlog
