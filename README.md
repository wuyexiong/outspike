> [!NOTE]
> **Outspike is under active development** and shipping fast -- features and defaults may continue to evolve. Give the repo a **Star** and **Watch** releases to stay notified as new builds land.

<p align="center">
  <img src="assets/icon.png" width="132" alt="Outspike" />
</p>

<h1 align="center">Outspike</h1>
<p align="center"><strong>A native, GPU-accelerated YouTube outlier scout and forensic teardown studio, written in Rust.<br />Hunt breakout low-subscriber hits at 120Hz with zero subscriptions (BYOK) and 100% local-first privacy.</strong></p>

<div align="center">
  <a href="https://github.com/hahaxiong/outspike/releases/latest">
    <img alt="GitHub Release" src="https://img.shields.io/github/v/release/hahaxiong/outspike?style=flat&amp;label=release" />
  </a>
  <a href="https://github.com/hahaxiong/outspike/actions/workflows/ci.yml">
    <img alt="CI" src="https://img.shields.io/github/actions/workflow/status/hahaxiong/outspike/ci.yml?style=flat&amp;label=CI" />
  </a>
  <img alt="Rust 1.100" src="https://img.shields.io/badge/Rust-1.100-0D1117?style=flat&amp;logo=rust" />
  <img alt="GPUI Kit 1.0" src="https://img.shields.io/badge/UI-GPUI_Kit_1.0_(120Hz)-06B6D4?style=flat" />
  <img alt="Pricing BYOK $0/mo" src="https://img.shields.io/badge/pricing-BYOK_$0%2Fmo-10B981?style=flat" />
  <a href="#license">
    <img alt="License MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%2FApache--2.0-3B82F6?style=flat" />
  </a>
</div>

<div align="center">
  <a href="README.md">
    <img alt="English" src="https://img.shields.io/badge/English-2563EB?style=flat" />
  </a>
  <a href="README.zh-CN.md">
    <img alt="简体中文" src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-lightgrey?style=flat" />
  </a>
</div>

<br />

> **Tired of paying $29--$79/month for sluggish web tools just to find YouTube outliers? Try Outspike.**

Runs natively on macOS, Windows, and Linux.

---

## Why Outspike

Studying 1,000,000-subscriber channels introduces severe **Subscriber Bias** -- huge creators get 200K views from routine uploads regardless of topic or packaging. The real proof of **validated topic + high-CTR cover/title gap + first-45s retention hook** lives on **low-subscriber channels (500 to 30,000 subs)** whose single long-form upload surges **5x to 500x above their own 15-upload median**.

Things Outspike does out of the box:

- **Stay native and 120Hz.** Built with Rust + GPUI (`Metal` / `Direct3D 11` / `Vulkan`), zero Electron, zero Tokio bloat, and static-CRT Windows builds with no VC++ Redistributable required.
- **Filter out fake spikes.** Drops Shorts (`<180s`) and intercepts Google Ads paid-promotion spikes (`likes / views < 0.15%`, while preserving creators who hide public like counts).
- **Close the teardown loop.** Inspect the 15-upload baseline chart, test thumbnail legibility at real `180px` mobile feed scale, read Top 20 hot comments, isolate the `00:00 - 00:45` hook transcript at zero API quota, and copy ready-made AI teardown prompts in one click.
- **Pay $0/month forever.** Bring your own free Google Cloud YouTube Data API v3 key (10,000 free units/day). Batching + 24h SQLite WAL caching stretches that quota to 15+ deep scans per day.
- **Stay 100% local-first.** No vendor cloud, no telemetry, no plaintext keys -- credentials live in your OS vault (`macOS Keychain` / `Windows Credential Manager` / `Linux Secret Service`).

<details>
<summary>Compare Outspike vs commercial web SaaS and ad-hoc scrapers</summary>

<br />

| Dimension | Commercial Web SaaS (`1of10`, `TubeLab`, `Viewstats Pro`) | Ad-Hoc CLI Scrapers / Extensions | **Outspike (Open-Source Native Studio)** |
| :--- | :--- | :--- | :--- |
| **Monthly Cost** | `$29` to `$79 / month` recurring subscription | Free, brittle, manual CSV wrangling | **$0 / month (BYOK free YouTube Data API v3 quota)** |
| **Baseline Accuracy** | Often skewed by Shorts or paid ad traffic | Rarely computes true per-channel medians | **Excludes Shorts (`<180s`), rejects paid-ad spikes (`<0.15%`), computes true 15-upload long-form median** |
| **Teardown Workflow** | Discovery grid only; copy-pasting links elsewhere | Raw JSON dumps without visual inspection | **4-Tab Forensic Inspector: 15-bar chart, `180px` mobile stage, Top 20 hot comments, `00:00-00:45` hook script, 4 AI prompt templates** |
| **Runtime & Feel** | Heavy browser DOM lag on large cover grids | Terminal text only | **Native Metal / Direct3D 11 / Vulkan 120Hz virtualized grid** |
| **Privacy & Data** | Searches and watchlists tracked on vendor cloud | Plaintext keys in `.env` files | **100% local SQLite (`WAL`) + OS credential vault + zero telemetry** |

</details>

---

## Features

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/workbench-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/screenshots/workbench-light.png" />
    <img src="docs/assets/screenshots/workbench-dark.png" width="860" alt="Outspike three-pane 120Hz native desktop workbench showing sidebar niche packs, outlier radar grid, and forensic teardown inspector" />
  </picture>
</p>

### Outlier Radar & Dual-Track Funnel

<table>
  <tr>
    <td width="50%"><img src="docs/assets/screenshots/card-radar-grid.png" width="400" alt="Outspike outlier radar grid with filter bar, mega-spike badges, streak badges, and 1-click CSV/JSON export" /></td>
    <td width="50%"><b>Four-stage low-quota outlier funnel</b><ul><li><b>Dual-track scoring</b> catches both single-video <code>3.5x--500x+</code> outlier spikes and young <b>STREAK</b> winners with surging views-to-subs ratios across 4+ uploads</li><li><b>Zero-extra-quota deep-mining</b> surfaces sibling hits found while auditing a channel's last 15 uploads</li><li><b>24-hour SQLite WAL cache</b> re-filters by subs, multiplier, window, language, per-channel cap, style, or sort in <code>&lt;1 ms</code> at 0 quota</li><li><b>1-click clean export</b> to Downloads as UTF-8 JSON or Excel-ready UTF-8 BOM CSV (<code>Cmd+E</code> / <code>Ctrl+E</code>)</li></ul></td>
  </tr>
</table>

### Forensic Teardown Inspector

<table>
  <tr>
    <td width="50%"><img src="docs/assets/screenshots/card-math-180px.png" width="400" alt="Outspike Forensic Inspector showing the 180px mobile feed thumbnail legibility preview alongside the 15-upload channel baseline bar chart" /></td>
    <td width="50%"><b>Outlier Math &amp; 180px Mobile Feed Stage</b><ul><li>Native <code>gpui-kit</code> 15-upload chronological bar chart isolating the outlier against its true long-form baseline median</li><li>1-click <b>Full HD / 180px Feed</b> thumbnail preview to audit mobile cover typography contrast and readability</li><li>On-demand <b>Top 20 hot comments</b> (1 quota unit, cached in SQLite) to spot viewer emotional triggers and unmet questions</li></ul></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/assets/screenshots/card-hook-prompt.png" width="400" alt="Outspike Forensic Inspector showing SQLite-cached Top 20 hot viewer comments alongside the 4-template Forensic AI Prompt Studio" /></td>
    <td width="50%"><b>Hot Comments, Hook Script &amp; AI Prompt Studio</b><ul><li>On-demand <b>Top 20 hot comments</b> (1 quota unit, cached in SQLite) to spot exact viewer emotional triggers and unmet questions</li><li>Extracts timed captions at <b>0 API quota</b> (with silent local <code>yt-dlp</code> fallback) and isolates the <b><code>00:00 - 00:45</code> Opening Hook Zone</b></li><li>Packages verified math, baseline, hot comments, and hook transcript into <b>4 bilingual Markdown prompts</b> ready to paste into Claude, ChatGPT, Gemini, Cursor, or Antigravity</li></ul></td>
  </tr>
</table>

### Niche Packs & Customization

<table>
  <tr>
    <td width="50%"><img src="docs/assets/screenshots/card-pack-builder.png" width="400" alt="Outspike Custom Niche Pack Builder dialog with 24-icon pure Lucide vector picker, bilingual titles, seed phrases, and language defaults" /></td>
    <td width="50%"><b>9 Built-in Verticals + Custom Pack Builder</b><ul><li>Ships with 9 ready-to-scout Niche Packs plus <code>Cmd+K</code> / <code>Ctrl+K</code> universal keyword blitz for any topic worldwide</li><li>Create, edit, or clone custom packs (<code>Cmd+N</code> / <code>Ctrl+N</code>) with a <b>24-icon pure Lucide vector picker</b> (strict Zero-Emoji UI), bilingual names, seed phrases, default language, and subscriber cap</li><li>Built-in <b>48+ themes</b> (5 official zero-green Outspike Dark/Light brand themes, OpenLogi, 21 upstream theme packs, plus user <code>themes/*.json</code>) with WCAG contrast self-healing, Light/Dark/Follow System (<code>Cmd+Shift+L</code> / <code>Ctrl+Shift+L</code>), Corner Radius (<code>0px / 6px / 12px</code>), Interface Scale (<code>90%--125%</code>), instant <b>EN / 简体中文</b> (<code>Cmd+L</code> / <code>Ctrl+L</code>), and <b>4 dynamic macOS App Icons</b></li></ul></td>
  </tr>
</table>

<details>
<summary>View all 9 built-in creator Niche Packs and sample seed phrases</summary>

<br />

| Pack ID | Lucide Icon | Niche Pack | Creator Scenarios | Sample High-Intent Seed Phrases |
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

</details>

<details>
<summary>View all global keyboard shortcuts (macOS / Windows &amp; Linux)</summary>

<br />

| Shortcut (macOS / Win & Linux) | Action |
| :--- | :--- |
| `Cmd+K` / `Ctrl+K` | Focus Topbar Quick Search (type to filter locally, `Enter` for universal keyword blitz) |
| `Cmd+N` / `Ctrl+N` | Open Custom Niche Pack Builder |
| `Cmd+R` / `Ctrl+R` | Force-refresh active Niche Pack or custom search |
| `Cmd+E` / `Ctrl+E` | Export currently filtered outlier list as Excel-ready UTF-8 BOM CSV to Downloads |
| `Cmd+Shift+E` / `Ctrl+Shift+E` | Export currently filtered outlier list as UTF-8 JSON to Downloads |
| `Cmd+,` / `Ctrl+,` | Open Preferences (General &amp; Network + Appearance &amp; Icon with live preview and atomic Cancel rollback) |
| `Cmd+B` / `Ctrl+B` | Toggle Left Navigation Sidebar |
| `Cmd+I` / `Ctrl+I` | Toggle Right Forensic Teardown Inspector |
| `Cmd+L` / `Ctrl+L` | Instant `EN / 简体中文` UI &amp; Prompt Studio language switch |
| `Cmd+Shift+L` / `Ctrl+Shift+L` | Toggle effective Dark / Light theme |

</details>

### Platform Support

| Capability | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| GPU Rendering (120Hz) | Metal | Direct3D 11 | Vulkan / X11 / Wayland |
| Native Titlebar & Window Controls | Immersive traffic lights | Win11 Snap Layouts + Min/Max/Close | Native window chrome |
| OS Credential Vault | macOS Keychain | Windows Credential Manager | Linux Secret Service |
| Automatic System Proxy Fallback | `scutil --proxy` + env | WinINET Registry + env | Environment variables |
| High-DPI & Compact Laptops | Retina native | `PerMonitorV2` (`1120x640` min) | X11 / Wayland HiDPI |
| Appearance &amp; Themes | 48+ themes, `NSAppearance` sync, 4 dynamic Dock/Finder icons | 48+ themes, Light/Dark/System, `90%--125%` scale | 48+ themes, Light/Dark/System, `90%--125%` scale |
| Export (UTF-8 JSON & Excel BOM CSV) | Yes | Yes | Yes |
| Release Packages | `.dmg` (`arm64`, `x64`) | `Setup.exe`, portable `.zip` (static CRT) | `.deb`, `.tar.gz` (`x86_64`) |

---

## Install

| Platform | Minimum System | Architecture |
| :--- | :--- | :--- |
| macOS | macOS 12.0 or later | Apple Silicon (`arm64`), Intel (`x86_64`) |
| Windows | Windows 10 (1903+) / Windows 11 | `x86_64` (no VC++ Redistributable needed) |
| Linux | Ubuntu 22.04+ / Debian-compatible | `x86_64` |

To build or package from source, see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

### macOS

<p>
  <a href="https://github.com/hahaxiong/outspike/releases/latest">
    <img src="docs/assets/buttons/download-macos-arm64.svg" width="260" alt="Download for macOS: Apple Silicon (.dmg)" />
  </a>
  &nbsp;
  <a href="https://github.com/hahaxiong/outspike/releases/latest">
    <img src="docs/assets/buttons/download-macos-x64.svg" width="260" alt="Download for macOS: Intel x86_64 (.dmg)" />
  </a>
</p>

### Windows

<p>
  <a href="https://github.com/hahaxiong/outspike/releases/latest">
    <img src="docs/assets/buttons/download-windows-setup.svg" width="260" alt="Download for Windows: Installer (Setup.exe)" />
  </a>
  &nbsp;
  <a href="https://github.com/hahaxiong/outspike/releases/latest">
    <img src="docs/assets/buttons/download-windows-zip.svg" width="260" alt="Download for Windows: Portable (.zip)" />
  </a>
</p>

### Linux

<p>
  <a href="https://github.com/hahaxiong/outspike/releases/latest">
    <img src="docs/assets/buttons/download-linux-deb.svg" width="260" alt="Download for Linux: Debian / Ubuntu (.deb)" />
  </a>
  &nbsp;
  <a href="https://github.com/hahaxiong/outspike/releases/latest">
    <img src="docs/assets/buttons/download-linux-tar.svg" width="260" alt="Download for Linux: Portable (.tar.gz)" />
  </a>
</p>

---

## 1-Minute Free BYOK Setup (YouTube Data API v3)

Outspike requires **zero paid subscriptions** and **zero accounts**. Connect your own free Google Cloud API key once:

1. Open the [Google Cloud Console](https://console.cloud.google.com/) and create or select a project.
2. Go to **APIs & Services -> Library**, search for **YouTube Data API v3**, and click **Enable**.
3. Go to **APIs & Services -> Credentials**, click **Create Credentials -> API key**, and copy your key (`AIzaSy...`). *(Recommended: restrict the key to YouTube Data API v3.)*
4. Launch **Outspike**, press `Cmd+,` (`Ctrl+,` on Windows/Linux) to open **Preferences**:
   - Paste your API key (encrypted directly in your OS credential vault, never written to plaintext config or logs).
   - Configure proxy mode if needed: enter an explicit HTTP/SOCKS5 URI (e.g. `http://127.0.0.1:7897`), **leave empty** to auto-follow your OS manual system proxy (PAC scripts unsupported), or enter `none` to force direct connection -- then click **Test Ping**.
   - Click **Scout Active Pack** or press `Cmd+K` (`Ctrl+K`) to start hunting outliers.

> [!TIP]
> **Daily Free Quota Math**: Google grants **10,000 free units every day** (resetting at Midnight Pacific Time, tracked live in Outspike's DST-aware `America/Los_Angeles` ledger). Because Outspike batches `videos.list` and `channels.list` in chunks of 50 (`1 unit` per 50 items) and caches results in SQLite for 24 hours, a full 6-seed deep scan typically costs `~620 units` -- letting you run **15+ deep scans per day for $0**.

---

## Privacy & Security

- **Zero Telemetry, Zero Cloud Servers**: Outspike talks exclusively to `googleapis.com` and `youtube.com` / `i.ytimg.com` directly from your machine (or via your configured local proxy).
- **OS Credential Vault Isolation**: Your API key is stored in `macOS Keychain`, `Windows Credential Manager` (`youtube_api_key.com.outspike.app`), or `Linux Secret Service` -- never in `settings.json` or logs.
- **Sandbox Override**: Set `OUTSPIKE_CONFIG_DIR=/path/to/dir` to run completely isolated from your personal database, cache, and credential vault.

## Developing

See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for build prerequisites, local testing, and macOS/Windows/Linux packaging, and [AGENTS.md](AGENTS.md) for architecture boundaries and contributor/agent guardrails.

## Acknowledgments

- [gpui-kit](https://github.com/longbridge/gpui-kit) & [GPUI](https://www.gpui.rs/) for powering native 120Hz GPU rendering and desktop UI primitives in Rust.
- [Zedis](https://github.com/vicanso/zedis) and [OpenLogi](https://github.com/AprilNEA/OpenLogi) for open-source Rust + GPUI desktop architecture, workspace lint guardrails, and packaging inspiration.
- [Lucide](https://lucide.dev/) for the clean vector icon set behind Outspike's Zero-Emoji UI.

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option.

---

**Not affiliated with YouTube or Google LLC.** "YouTube" and "YouTube Data API" are trademarks of Google LLC.
