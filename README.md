<div align="center">
  <img src="assets/icon.png" width="104" height="104" alt="Outspike Icon" />
  <h1>Outspike</h1>
  <p><strong>Native GPU-accelerated YouTube outlier video scout and forensic teardown studio.</strong></p>
  <p>Built with <code>Rust 1.100</code> + <code>GPUI Kit 1.0</code> + <code>Metal / Direct3D 11 120Hz</code> · Zero subscriptions (BYOK) · 100% Local-First</p>
  <p>
    <strong>English</strong> · <a href="./README.zh-CN.md">简体中文</a>
  </p>
  <p>
    <img src="https://img.shields.io/badge/Rust-1.100.0-0D1117?style=flat-square&logo=rust" alt="Rust 1.100.0" />
    <img src="https://img.shields.io/badge/Platforms-macOS_%7C_Windows_%7C_Linux-0EA5E9?style=flat-square" alt="macOS | Windows | Linux" />
    <img src="https://img.shields.io/badge/UI-GPUI_Kit_1.0_(120Hz_GPU)-06B6D4?style=flat-square" alt="GPUI Kit 1.0" />
    <img src="https://img.shields.io/badge/Pricing-BYOK_$0%2Fmo-10B981?style=flat-square" alt="BYOK $0/mo" />
    <img src="https://img.shields.io/badge/License-MIT_%2F_Apache--2.0-3B82F6?style=flat-square" alt="License MIT OR Apache-2.0" />
  </p>
</div>

---

## Why Outspike?

Studying 1,000,000-subscriber YouTube creators introduces severe **Subscriber Bias**: massive channels can get 200,000 views from routine uploads regardless of topic or packaging.

The strongest proof of **validated topic selection + high-CTR cover/title curiosity gap + first-45-second retention hook** comes from **low-subscriber channels (500 to 30,000 subscribers)** whose single long-form upload reaches **5x to 500x their own recent 15-upload median**.

| Dimension | Commercial Web SaaS (`1of10`, `TubeLab`, `Viewstats Pro`) | Ad-Hoc CLI Scrapers / Browser Extensions | **Outspike (Open-Source Native Studio)** |
| :--- | :--- | :--- | :--- |
| **Monthly Cost** | `$29` to `$79 / month` recurring subscription | Free, brittle, manual CSV wrangling | **$0 / month (BYOK free YouTube Data API v3 quota)** |
| **Baseline Accuracy** | Often skewed by YouTube Shorts or paid ad traffic | Rarely computes per-channel long-form medians | **Excludes Shorts (`<180s`), rejects paid-ad spikes (`<0.15%` like/view), mines true 15-upload median** |
| **Teardown Workflow** | Discovery grid only; copy-pasting links elsewhere | Raw JSON dumps without visual inspection | **Integrated 4-Tab Forensic Inspector: 15-bar baseline chart, `180px` mobile feed legibility stage, Top 20 hot comments, `00:00-00:45` hook transcript, 4 AI prompt templates** |
| **Runtime & Feel** | Heavy browser DOM lag on large thumbnail grids | Terminal text only | **Native Metal / Direct3D 11 / Vulkan 120Hz virtualized grid (zero Electron/Tokio bloat; standalone static-CRT Windows binary)** |
| **Privacy & Data** | Searches and watchlists tracked on vendor cloud | Plaintext API keys in `.env` files | **100% local SQLite (`WAL`) + OS credential vault (`macOS Keychain` / `Windows Credential Manager` / `Secret Service`) + zero telemetry** |

---

## Core Capabilities

### 1. Four-Stage Low-Quota Outlier Funnel & Dual-Track Scoring
- **Shorts & Paid-Ad Guards**: Automatically drops videos shorter than `180s` and filters out Google Ads paid-promotion spikes where `likes / views < 0.15%` (while safely preserving creators who hide public like counts).
- **True Long-Form Median**: Audits each qualifying low-subscriber channel's last 15 uploads to compute an unskewed long-form view median.
- **Dual-Track Detection**: Captures both **Outlier Spikes** (single upload surging `3.5x` to `500x+` above channel median) and **Streak Winners** (breakout young channels consistently hitting high views-to-subscribers ratios across 4+ consecutive long-form uploads).
- **Zero-Extra-Quota Sibling Deep-Mining**: While inspecting a qualifying channel's recent 15 uploads in Stage 4, Outspike automatically surfaces any sibling monster hits on the same channel at **0 extra search quota**.
- **24-Hour SQLite WAL Cache**: Re-filtering by subscriber cap, multiplier, time window, style, or sort mode runs in memory in under `1 ms` at **0 API quota**.

### 2. Three-Pane 120Hz Native Desktop Workbench
```text
+------------------------------------------------------------------------------------------------------+
| o o o  OUTSPIKE  [GPUI 120Hz]    [ Quick scout any keyword... (Cmd+K) ]   Quota 612/10K :7897  EN/中 |
+--------------------+---------------------------------------------------+-----------------------------+
| DISCOVER           | [Subs <=50K] [Mult >=3.5x] [Lang: EN] [180d]      | TEARDOWN INSPECTOR       X  |
|  - All Outliers    | [Max/Ch: 2]  [Style: All]  [Sort: Score] [Export] | +-------------------------+ |
|  - Saved Bookmarks +---------------------------------------------------+ | Thumbnail Stage         | |
|  - Watchlist       | +----------------------+ +----------------------+ | | [Full HD] [180px Feed]  | |
|                    | | 246.7x      180x Sub | | STREAK     18.7x Sub | | +-------------------------+ |
| NICHE PACKS  [+New]| |   [ 16:9 Cover ]     | |   [ 16:9 Cover ]     | | [YouTube] [Save] [+Watch]   |
|  - Indie & SaaS    | |                16:09 | |                12:40 | +-----------------------------+
|  - Tech, AI & Code | +----------------------+ +----------------------+ | [Math] [Hot(20)] [Script]   |
|  - Biz & Forensics | | Title & Channel      | | Title & Channel      | | [Prompt Studio]             |
|  - English & Lang  | | 1.89M | 7.7K | 28K/d | | 97.2K | 34K | 6.4K/d | |                             |
|  - Travel & Vlog   | +----------------------+ +----------------------+ | Channel Last 15 Uploads     |
|  - Cycling & Gear  |                                                   |  _ _ _ # _ _ _ _ _ _ _ _    |
|  - Pets & Animals  |                                                   | 1.89M vs 7.66K Median       |
|  - Gaming & Dev    |                                                   |                             |
|  - Productivity    |                                                   | [Copy Forensic Prompt]      |
| [Scout Active Pack]|                                                   |                             |
+--------------------+---------------------------------------------------+-----------------------------+
| Ready · Showing 112 outliers across 44 channels (Cache hit: 24h)                   Quota resets in 6h|
+------------------------------------------------------------------------------------------------------+
```

### 3. Four-Tab Forensic Teardown Inspector
1. **Math (`Outlier Math & Mobile Feed Stage`)**: Renders a native `gpui-kit` 15-upload chronological bar chart highlighting the target outlier against its channel baseline, paired with a 1-click **`Full HD / 180px Feed`** thumbnail preview to audit mobile typography legibility at real YouTube feed scale.
2. **Hot (20) (`Audience Resonance`)**: On-demand `1-unit` fetch of the Top 20 most-liked viewer comments to uncover exact timestamps, emotional triggers, and unmet audience questions.
3. **Script (`Zero-Quota Timeline Transcript`)**: Extracts timed captions without spending YouTube API quota, automatically isolating and highlighting the **`00:00 - 00:45 Opening Hook Zone`** (with automatic local `yt-dlp` fallback when available).
4. **Prompt (`Forensic AI Prompt Studio`)**: Packages verified outlier math, channel baseline, top audience comments, and timestamped hook transcript into **4 structured Markdown prompts** ready for 1-click clipboard copy into Claude, ChatGPT, Gemini, Cursor, or Antigravity:
   - *Full Forensic Outlier Teardown*
   - *Cover x Title CTR Curiosity-Gap Diagnosis*
   - *First 45s Retention Hook Sentence-by-Sentence Reverse*
   - *Cross-Niche Structural Adaptation Blueprint*

### 4. Custom Niche Pack Builder & 1-Click JSON / CSV Export
- **Custom Niche Pack Editor (`Cmd+N` / `Ctrl+N`)**: Create, edit, clone, or delete custom Niche Packs with a **24-icon pure Lucide vector picker** (strict Zero-Emoji design language), bilingual titles, multi-line seed phrases, default search language (`EN`, `ZH`, `JA`, `ES`, `KO`, `Any`), and default subscriber cap (`<= 5K` to `<= 100K`), persisted in SQLite `niche_packs`. Includes 1-click factory reset for built-in packs.
- **Clean Data Export (`Cmd+E` / `Ctrl+E` for CSV, `Cmd+Shift+E` / `Ctrl+Shift+E` for JSON, or Filter Bar `Export`)**: Export any filtered and sorted outlier view directly to your system Downloads folder (`~/Downloads` / `%USERPROFILE%\Downloads`) as clean, host-path-free **UTF-8 JSON** or **RFC 4180 UTF-8 BOM CSV** (opens directly in Windows Excel & Apple Numbers without CJK mojibake).
- **Instant Bilingual & Theme Hot-Switch**: Toggle `EN / 简体中文` (`Cmd+L` / `Ctrl+L`) and `Dark / Light` mode on the fly with zero window reload.
- **Native Desktop Integration (macOS, Windows 10/11 & Linux)**: Native titlebar with Windows 11 Snap Layouts (`Min / Max / Restore / Close`), high-DPI `PerMonitorV2` scaling (`1120x640` minimum viewport for 1080p@150% laptops), zero-console-window GUI launch and silent `yt-dlp` fallback on Windows, and 1-click **Logs** folder access inside Preferences.

---

## Nine Built-in Creator Niche Packs

Outspike ships ready for creators across technical, educational, lifestyle, and entertainment verticals—plus `Cmd+K` / `Ctrl+K` ad-hoc keyword blitz across any topic worldwide:

| Pack ID | Vector Icon | Niche Pack | Creator Scenarios | Sample High-Intent Seed Phrases |
| :--- | :--- | :--- | :--- | :--- |
| `indie_saas` | `Rocket` | **Indie SaaS & Apps** | Solo founders, Micro-SaaS, mobile apps | `how this simple app makes month`, `boring app makes month`, `solo developer app million` |
| `tech_ai` | `Cpu` | **Tech, AI & Coding** | AI tool reviews, open-source repos, engineering | `why developers are switching to`, `github repos blowing up`, `open source makes millions` |
| `biz_finance` | `Briefcase` | **Business & Forensics** | Company teardowns, unit economics, finance | `the hidden business model of`, `why actually loses money`, `quietly owns billion company` |
| `english_lang` | `Languages` | **English & Languages** | Spoken fluency, shadowing, language acquisition | `how to actually become fluent in english`, `shadowing english method results` |
| `travel_vlog` | `Compass` | **Travel & Cinematic** | Destination guides, solo travel budgets, filmmaking | `things to know before visiting`, `most underrated city in`, `solo travel budget breakdown` |
| `cycling_gear` | `Bike` | **Cycling & Outdoors** | Road/gravel cycling, bikepacking, ultralight gear | `cycling gear i wish i bought sooner`, `cheap vs expensive road bike`, `bikepacking setup mistakes` |
| `pets_animals` | `PawPrint` | **Pets & Animals** | Feline/canine behavior, vet nutrition, aquascaping | `cat behavior explained`, `things dog owners do wrong`, `vet explains pet food`, `aquascape build` |
| `gaming_dev` | `Gamepad2` | **Gaming & Indie Dev** | Game design essays, Steam postmortems, devlogs | `million wishlists then the crash`, `why game failed after hype`, `months of solo game dev` |
| `productivity` | `Layers` | **Productivity & Life** | Second-brain workflows (Obsidian/Notion), habits | `productivity system that actually works`, `boring habits changed my life`, `obsidian workflow` |

---

## 1-Minute Free BYOK Setup (YouTube Data API v3)

Outspike requires **zero paid subscriptions** and **zero backend accounts**. You use your own free Google Cloud API key:

1. Open the [Google Cloud Console](https://console.cloud.google.com/) and create or select a project.
2. Navigate to **APIs & Services -> Library**, search for **YouTube Data API v3**, and click **Enable**.
3. Navigate to **APIs & Services -> Credentials**, click **Create Credentials -> API key**, and copy the generated key (`AIzaSy...`).
4. *(Recommended)* Under **API restrictions**, restrict the key to **YouTube Data API v3**.
5. Launch **Outspike**, press `Cmd+,` (`Ctrl+,` on Windows/Linux) to open **Preferences**:
   - Paste your API key (encrypted directly in **macOS Keychain**, **Windows Credential Manager**, or **Linux Secret Service**).
   - Configure your HTTP or SOCKS5 proxy if needed: enter an explicit URI (e.g. `http://127.0.0.1:7897` or `socks5://...`), **leave empty** to auto-follow your OS manual system proxy (macOS `scutil` / Windows WinINET registry / env vars; PAC scripts unsupported), or enter `none` to force direct connection—then click **Test Ping** to verify latency.
   - Click **Scout Active Pack** or press `Cmd+K` (`Ctrl+K` on Windows/Linux) to start hunting outliers.

> **Daily Free Quota Math**: Google grants **10,000 free units every day** (resetting automatically at Midnight Pacific Time, tracked live in Outspike's DST-aware `America/Los_Angeles` quota ledger). Because Outspike batches `videos.list` and `channels.list` in chunks of 50 IDs (`1 unit` per 50 items) and caches responses in SQLite for 24 hours, a full 6-seed Niche Pack deep scan typically costs only `~620 units`, letting you run **15+ deep scans (thousands of audited videos) per day for $0**.

---

## Architecture Highlights

Outspike is engineered to the same native desktop rigor as **Zed**, **Linear**, and **TablePlus**:

```text
outspike/
├── crates/
│   ├── outspike-core/      # Pure domain & math engine (zero GPUI dependency)
│   │                       # 4-stage API funnel, median/streak scoring, timedtext/VTT parser,
│   │                       # 4 bilingual prompt builders, RFC 4180 CSV & JSON exporters
│   └── outspike-storage/   # Local persistence & security layer (zero GPUI dependency)
│                           # Bundled SQLite (WAL), OS credential vault secrets, atomic settings,
│                           # Pacific Time DST quota ledger, proxied concurrent thumbnail cache
└── src/                    # Native 120Hz GPU UI (GPUI Kit 1.0.0 / official gpui =0.3.0)
                            # Virtualized cover grid, 15-bar baseline chart, native TitleBar,
                            # external-entity modal dialogs (BC-07), compile-time SVG icon verification
```

- **Rust `1.100.0` (Edition 2024) + `gpui-kit 1.0.0`**: Single unified `gpui = "=0.3.0"` dependency tree rendering directly via Apple Metal (macOS), Direct3D 11 (Windows, static CRT with zero VC++ Redistributable dependency and embedded 6-resolution `assets/icon.ico`), and Vulkan/X11/Wayland (Linux) at 120Hz.
- **Zero-Tokio Single Async Runtime**: Every HTTP call, SQLite WAL transaction, thumbnail write, and file export executes on GPUI's native `smol` `background_executor` with monotonic generation tokens to discard stale results during rapid pack switching.
- **Pure-Rust TLS & Three-Tier Proxy Resolution**: Powered by `ureq 3` + `rustls` + `platform-verifier` (zero OpenSSL C dependency), supporting explicit HTTP/SOCKS5 proxies, environment variables, and automatic OS manual system proxy fallback (`scutil --proxy` on macOS, WinINET registry `Internet Settings` on Windows; PAC scripts are not executed).
- **Compile-Time Crash Prevention & Zero-Emoji Gate**: Enforces `unsafe_code = "deny"` and `unwrap_used = "deny"` workspace-wide, backed by full-source Lucide SVG asset verification, `#[gpui_kit::test]` headless window regression tests, and CI Zero-Emoji static scanning.

---

## Keyboard Shortcuts

| Shortcut (macOS / Win & Linux) | Action |
| :--- | :--- |
| `Cmd+K` / `Ctrl+K` | Focus Topbar Quick Search (type to filter locally, `Enter` for universal keyword blitz) |
| `Cmd+N` / `Ctrl+N` | Open Custom Niche Pack Builder |
| `Cmd+R` / `Ctrl+R` | Force-refresh active Niche Pack or custom search |
| `Cmd+E` / `Ctrl+E` | Export currently filtered outlier list as UTF-8 BOM CSV (Windows Excel ready) to Downloads |
| `Cmd+Shift+E` / `Ctrl+Shift+E` | Export currently filtered outlier list as UTF-8 JSON to Downloads |
| `Cmd+,` / `Ctrl+,` | Open Preferences (OS Credential Vault, Proxy Ping, 24h Cache & Open Logs Folder) |
| `Cmd+B` / `Ctrl+B` | Toggle Left Navigation Sidebar |
| `Cmd+I` / `Ctrl+I` | Toggle Right Forensic Teardown Inspector |
| `Cmd+L` / `Ctrl+L` | Instant `EN / 简体中文` UI & Prompt Studio language switch |

---

## Building & Packaging From Source

### Prerequisites
- **Rust `1.100.0`** (automatically pinned via [`rust-toolchain.toml`](./rust-toolchain.toml))
- **macOS**: Xcode Command Line Tools (`xcode-select --install`), macOS 12.0+
- **Windows 10 (1903+) / Windows 11**:
  - **`x86_64-pc-windows-msvc`** (primary): Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++** + **Windows 10/11 SDK**, plus `rustup`. (`ureq`/`rustls` uses `prebuilt-nasm`, so neither CMake nor NASM is required.)
  - **`aarch64-pc-windows-msvc`** (optional native ARM64): Additionally check **C++ Clang Compiler for Windows** (`clang-cl`) in Visual Studio Build Tools (required to compile `aws-lc-sys`).
  - *(Optional for installer)* Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`choco install innosetup -y`) to build the per-user `Setup.exe`.
- **Linux (Ubuntu/Debian)**:
  ```bash
  sudo apt-get install -y libfontconfig1-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libxkbcommon-x11-dev libssl-dev pkg-config
  ```

### Run & Test Locally
```bash
# Clone the repository
git clone https://github.com/hahaxiong/outspike.git
cd outspike

# Run in optimized release mode
cargo run --release

# Run full unit + storage + SVG icon guard + headless GPUI window test suite
cargo test --workspace
```

### Build Native `Outspike.app` & `.dmg` on macOS
```bash
./scripts/package-macos.sh
# Outputs:
#   target/aarch64-apple-darwin/release/bundle/osx/Outspike.app
#   dist/Outspike-aarch64-apple-darwin.dmg
```

### Build Standalone `.zip` & `Setup.exe` on Windows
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

---

## Privacy & Security

- **Zero Telemetry, Zero Cloud Servers**: Outspike communicates exclusively with `googleapis.com` and `youtube.com` / `i.ytimg.com` directly from your machine (or through your configured local proxy).
- **OS Credential Vault Isolation**: Your YouTube Data API v3 Key is stored in your operating system's native credential vault (`macOS Keychain` / `Windows Credential Manager` -> Generic Credential `youtube_api_key.com.outspike.app`, username `youtube_api_key` / Linux `Secret Service`) and is never written to `settings.json` or logs.
- **Transparent Local Storage**:
  - macOS Database & Preferences: `~/Library/Application Support/com.outspike.app/`
  - macOS Thumbnail Cache & Rolling Logs: `~/Library/Caches/com.outspike.app/`
  - Windows Database & Preferences: `%APPDATA%\outspike\outspike\config\`
  - Windows Thumbnail Cache & Rolling Logs: `%LOCALAPPDATA%\outspike\outspike\cache\`
  - Isolated Testing Override: Set `OUTSPIKE_CONFIG_DIR=/path/to/dir` to run completely isolated from your personal database and OS credential store.

---

## License

Dual-licensed under either of:

- **Apache License, Version 2.0** ([LICENSE-APACHE](./LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- **MIT License** ([LICENSE-MIT](./LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.
