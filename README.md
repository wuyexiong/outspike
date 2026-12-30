<p align="center">
  <img src="assets/icon.png" width="128" alt="Outspike" />
</p>

<h1 align="center">Outspike</h1>
<p align="center">
  <strong>Native 120Hz YouTube outlier radar, channel watchlist &amp; forensic teardown studio, written in Rust.</strong><br />
  Spot <code>3.5x--500x+</code> low-subscriber breakouts and <code>24h--14d</code> surging trends &middot; BYOK <code>$0/mo</code> &middot; 100% local-first Desktop + CLI.
</p>

<div align="center">
  <a href="https://github.com/wuyexiong/outspike/releases/latest">
    <img alt="GitHub Release" src="https://img.shields.io/github/v/release/wuyexiong/outspike?style=flat&amp;label=release&amp;color=2563EB" />
  </a>
  <a href="https://github.com/wuyexiong/outspike/actions/workflows/ci.yml">
    <img alt="CI" src="https://img.shields.io/github/actions/workflow/status/wuyexiong/outspike/ci.yml?style=flat&amp;label=CI" />
  </a>
  <img alt="Rust 1.100" src="https://img.shields.io/badge/Rust-1.100-0D1117?style=flat&amp;logo=rust" />
  <img alt="GPUI Kit 1.0" src="https://img.shields.io/badge/UI-GPUI_Kit_1.0_(120Hz)-06B6D4?style=flat" />
  <img alt="5 Languages" src="https://img.shields.io/badge/i18n-EN_%7C_%E7%AE%80_%7C_%E7%B9%81_%7C_%E6%97%A5_%7C_%ED%95%9C-1D4ED8?style=flat" />
  <img alt="Pricing BYOK $0/mo" src="https://img.shields.io/badge/pricing-BYOK_$0%2Fmo-D97706?style=flat" />
  <a href="https://github.com/wuyexiong/outspike/discussions">
    <img alt="GitHub Discussions" src="https://img.shields.io/github/discussions/wuyexiong/outspike?style=flat&amp;label=discussions&amp;color=0284C7" />
  </a>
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

<p align="center">
  <a href="#28-second-live-walkthrough">Demo</a> &middot;
  <a href="#why-outspike">Why Outspike</a> &middot;
  <a href="#four-workflow-creator-studio">4-Step Workflow</a> &middot;
  <a href="#headless-cli-outspike-cli">Headless CLI</a> &middot;
  <a href="#themes-scaling--dynamic-app-icons">Themes &amp; Icons</a> &middot;
  <a href="#install">Install</a> &middot;
  <a href="#1-minute-free-byok-setup-youtube-data-api-v3">1-Min Setup</a> &middot;
  <a href="#community--feedback">Community</a> &middot;
  <a href="CHANGELOG.md">Changelog</a> &middot;
  <a href="docs/DEVELOPMENT.md">Developing</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/workbench-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/screenshots/workbench-light.webp" />
    <img src="docs/assets/screenshots/workbench-dark.webp" width="860" alt="Outspike v0.2.0 native 120Hz desktop workbench showing 7-item intent sidebar, pinned niche scope bar, 4-column outlier cover grid, and multi-video topic compare & SourceDossier action bar" />
  </picture>
</p>

<p align="center">
  <sub>Native 120Hz GPU rendering on macOS (Metal), Windows (Direct3D 11), and Linux (Vulkan) &mdash; automatically adapts to GitHub Dark / Light mode.</sub>
</p>

### 28-Second Live Walkthrough

https://github.com/user-attachments/assets/79110792-90d3-4d84-b3af-385d588139b3

<p align="center">
  <sub>Unedited 60fps native capture (<code>8.3 MB</code> macOS DMG / <code>8.5 MB</code> Windows Setup): 120Hz Cover Wall &middot; Fresh Breakouts VPH Table &middot; <code>180px</code> Feed Test &amp; 15-Bar Chart &middot; <code>Most Replayed</code> Storyboard &middot; 1-Click AI Prompt &middot; 4 Dynamic 3D Icons &amp; 48 Live Themes.</sub>
</p>

---

## Why Outspike

> **Tired of paying $29--$79/month for sluggish web dashboards just to research YouTube topics? Outspike puts the entire discovery -> channel tracking -> retention teardown -> AI dossier loop into a native Rust workstation for $0/month.**

Studying 1,000,000-subscriber channels introduces severe **Subscriber Bias** -- giant creators get 200K views from routine uploads regardless of packaging. True topic demand, cover/title curiosity gap, and opening-45s retention proof show up when **a small channel (`500--50,000` subs) surges `3.5x--500x+` above its own 15-upload median**, or when a fresh upload rockets in **hourly `VPH` velocity** within days of publishing.

- **Native 120Hz desktop speed.** Built with Rust + GPUI (`Metal` / `Direct3D 11` / `Vulkan`), bounded LRU GPU texture budgets, zero Electron, zero Tokio overhead, and static-CRT Windows binaries (no VC++ Redistributable needed).
- **Anti-noise outlier math.** Automatically drops Shorts (`<180s`) and intercepts Google Ads paid-promotion spikes (`likes / views < 0.15%`, while preserving creators who hide public like counts).
- **Complete 4-step creator workflow.** Move seamlessly from **Dual-Engine Discovery** (`Outlier Scout` + `Fresh Breakouts`) and **Split Channel Watchlist / Creator Lab** into a **`1080px` Focused Video Detail Studio**, **Atomic Swipe Library**, and **Headless CLI (`outspike-cli`)**.
- **Pay $0/month forever.** Connect your own free Google Cloud YouTube Data API v3 key (`10,000` free units/day). 50-item API batching (`1 unit` per 50 videos), 24-hour SQLite WAL caching, and `0`-quota RSS fast scans stretch free quota to 15+ deep scans every day.
- **100% local-first privacy & 5 languages.** Zero cloud servers, zero telemetry, encrypted local secret vault (or zero-disk `OUTSPIKE_YOUTUBE_API_KEY` env mode), and instant zero-reload UI + AI prompt switching across **English, 简体中文, 繁體中文, 日本語, and 한국어** (`Cmd+L` / `Ctrl+L`).

<details>
<summary>Compare Outspike vs commercial web SaaS and ad-hoc scrapers</summary>

<br />

| Dimension | Commercial Web SaaS (`1of10`, `TubeLab`, `Viewstats Pro`) | Ad-Hoc CLI Scrapers / Extensions | **Outspike (Open-Source Native Studio + CLI)** |
| :--- | :--- | :--- | :--- |
| **Monthly Cost** | `$29` to `$79 / month` recurring subscription | Free, brittle, manual CSV wrangling | **`$0 / month` (BYOK free YouTube Data API v3 quota)** |
| **Discovery & Tracking** | Single discovery grid; limited channel health hygiene | Raw search dumps without baselines | **Isolated `Outlier Scout` + `Fresh Breakouts` VPH table, 80-seed Split Watchlist (`0`-quota RSS + dormant pruning), and 50-upload `Creator Lab`** |
| **Baseline Purity** | Skewed by Shorts or Google Ads paid traffic | Rarely computes per-channel medians | **Excludes Shorts (`<180s`), rejects paid-ad spikes (`<0.15%`), computes true 15-upload long-form median & Velocity Multiplier** |
| **Teardown Depth** | Card browsing only; copy-pasting links elsewhere | Terminal text without visual inspection | **Full-Width `1080px` Video Detail Studio: `180px` feed blind test, clickable 15-bar chart, cleaned links, `Most Replayed` curve + Storyboard, `StoryBlueprint`, 4 AI prompts** |
| **Automation & Privacy** | Searches and watchlists tracked on vendor cloud | Plaintext keys in `.env` files | **100% local SQLite (`WAL`) + encrypted vault + `outspike-cli` & tool-agnostic `SourceDossier` JSON/Markdown pipeline** |

</details>

---

## Four-Workflow Creator Studio

### 1. Dual-Engine Breakout Discovery (`Outlier Scout` + `Fresh Breakouts`)

<p align="center">
  <img src="docs/assets/screenshots/fresh-leaderboard.webp" width="860" alt="Outspike Fresh Breakouts workbench showing 24h to 14d short-window pills, pre-scan quota estimator, and 120Hz Compact Leaderboard Table sorted by hourly VPH velocity" />
</p>

- **Two Physically Isolated Discovery Pools**:
  - **Outlier Scout** (shown in the top hero) targets small channels (`<= 50K` subs) breaking out `3.5x--500x+` above their 15-upload long-form median in a 16:9 **Cover Wall Grid** -- catching single mega-spikes, multi-hit **STREAK** newcomers, and zero-extra-quota `MINED` sibling hits.
  - **Fresh Breakouts** (above) surfaces what is surging *right now* across `24h / 5d / 7d / 14d` windows in a 120Hz **Compact Leaderboard Table**, ranking 15+ videos per screen by hourly **`VPH`** and **Velocity Multiplier** (`VPH` vs channel median velocity) with a **Top-45 Channel Quota Guardrail** (`~660` units/scan).
- **Pinned Niche Scope Bar & Transparent Quota Pill**: Switch across `All` or your pinned Niche Packs in one click, inspect cache freshness and exact pre-scan API unit estimates before spending a single unit, and re-filter cached pools by subs, multiplier, window, language, or style in `<1 ms` at `0` quota.
- **Universal `Cmd+K` Routing & 1-Click Pack Promotion**: Type to filter locally, press `Enter` to run an ad-hoc keyword blitz (and promote winning queries via `+ Save as Pack`), paste any YouTube video URL/ID for direct teardown, or paste `@handle` to open Creator Lab.

<table>
  <tr>
    <td width="52%">
      <img src="docs/assets/screenshots/card-pack-builder.webp" width="440" alt="Outspike Dual-Track Niche Pack Builder showing side-by-side Outlier Scout hook seeds and Fresh Breakouts topic anchors with per-seed switches and live quota preview" />
    </td>
    <td width="48%">
      <b>9 Built-in Verticals &amp; Dual-Track Pack Builder (<code>Cmd+N</code>)</b>
      <ul>
        <li>Ships with <b>9 ready-to-scout creator verticals</b> plus 8 one-click high-SNR starter templates (AI Agents, CS &amp; Systems, Indie Apps, Startups, Business Models, Camera &amp; Filmmaking, Science &amp; Video Essays, Fitness &amp; 30-Day Experiments).</li>
        <li>Configure separate <b>Outlier Scout</b> packaging hook phrases (<code>order=relevance</code>) and <b>Fresh Breakouts</b> 1--3 word topic anchors (<code>order=viewCount</code>) side by side.</li>
        <li>Toggle individual seed queries on/off with live dual-mode API quota estimates, customize any built-in pack in place with 1-click factory seed restore, and pick from 24 pure Lucide vector icons.</li>
      </ul>
    </td>
  </tr>
</table>

<details>
<summary>View all 9 built-in creator Niche Packs and sample seed phrases</summary>

<br />

| Pack ID | Lucide Icon | Niche Pack | Creator Scenarios | Sample High-Intent Seed Phrases |
| :--- | :--- | :--- | :--- | :--- |
| `indie_saas` | `Rocket` | **Indie SaaS & Apps** | Solo founders, Micro-SaaS, mobile apps | `solo developer app million`, `micro saas OR ai wrapper makes month`, `built profitable app with cursor OR claude` |
| `tech_ai` | `Cpu` | **Tech, AI & Coding** | AI tool reviews, open-source repos, engineering | `local llm ollama OR mac mini`, `github repos blowing up`, `claude OR cursor OR mcp real workflow` |
| `biz_finance` | `Briefcase` | **Business & Forensics** | Company teardowns, fraud/monopolies, economics | `billion dollar fraud OR scam`, `insane economics of how makes money`, `quietly owns billion company` |
| `english_lang` | `Languages` | **English & Languages** | Spoken fluency, shadowing, language acquisition | `how i learned a language fluent months`, `how to actually become fluent in english` |
| `travel_vlog` | `Compass` | **Travel & Cinematic** | Cinematic travel, sleeper trains, cost of living | `solo travel cinematic vlog`, `most dangerous OR underrated country visited`, `overnight train OR sleeper train travel` |
| `cycling_gear` | `Bike` | **Cycling & Outdoors** | Road/gravel cycling, moto-camping, ultralight gear | `gravel bike setup honest review`, `bikepacking OR motorcycle camping gear setup`, `camping gear i wish i bought sooner` |
| `pets_animals` | `PawPrint` | **Pets & Animals** | Breed reality, feline/canine behavior, ecosystem tanks | `before you get a dog OR cat honest`, `no filter aquarium OR ecosystem tank`, `things cat owners do wrong` |
| `gaming_dev` | `Gamepad2` | **Gaming & Indie Dev** | Game design essays, Steam revenue, solo devlogs | `months of solo game dev in minutes`, `indie game steam revenue OR wishlists`, `the genius game design of` |
| `productivity` | `Layers` | **Productivity & Life** | Note workflows (Obsidian/Notion/Apple Notes), habits | `obsidian OR notion setup changed my life`, `apple notes OR notion workflow setup`, `note taking system that actually works` |

</details>

---

### 2. Split Master-Detail Channel Watchlist & Creator Lab

<p align="center">
  <img src="docs/assets/screenshots/watchlist-split-roster.webp" width="860" alt="Outspike Split Master-Detail Channel Watchlist workbench showing 30px group capsules, 28px filter track, left 120Hz virtualized channel roster with dormant health diagnostics, and right creator video feed" />
</p>

- **Master-Detail Split Watchlist Workbench**: Built to manage 200--500+ benchmark channels cleanly -- featuring a `30px` horizontal group capsule rail, a `28px` segmented filter rail (`Today 24h / 5d / 7d / 30d / All`, duration policy, and sort), a collapsible 120Hz left channel roster (search + 5 sort modes), and an adaptive right video feed. Click any channel row once to focus the right feed exclusively on that creator.
- **80 Curated Vertical Seeds & `0`-Quota RSS Fast Scan**: Cold-start your watchlist in one click from the audited **5-Group / 80-Channel Seed Catalog** (`AI & Agents`, `CS & Systems`, `Indie App & SaaS`, `Startups & Founders`, `Business & Tech Forensics`) or import/export TXT & JSON lists. Probe daily uploads via official channel Atom RSS (`0` search quota + `1` unit per 50 video details) or run a 50-upload **Deep Refresh** (`1` unit/channel).
- **Evidence-Backed SNR Health & Batch Dormant Pruning**: Diagnoses `Dormant (>90d)`, `Shorts-Heavy (>=60%)`, and `Low Organic` channels at `0` quota from local cache (zero black-box 0..100 scores) and lets you batch-prune `>90d / >180d / +Low SNR` channels in one atomic transaction.

<p align="center">
  <img src="docs/assets/screenshots/creator-lab-dna.webp" width="860" alt="Outspike Creator Lab channel DNA workbench comparing Top 20% vs Bottom 20% uploads, repeatable series formulas, and side-by-side My Channel benchmark" />
</p>

- **Creator Lab (50-Upload DNA Audit & `My Channel` Benchmark)**: Click `Lab` on any Watchlist row or paste `@handle` into `Cmd+K` (`3` quota units) to audit a creator's last 50 uploads -- contrasting `Top 20% vs Bottom 20%` duration sweet spots, upload cadence, and title patterns, clustering repeatable series formulas, inspecting their 20-cover Packaging Wall, and benchmarking side by side against **My Channel**.

---

### 3. Full-Width Focused Video Detail Studio & `180px` Blind Testing

<p align="center">
  <img src="docs/assets/screenshots/detail-studio-math.webp" width="860" alt="Outspike Full-Width Focused Video Detail Studio showing 2-column Hero Stage, 180px mobile feed legibility toggle, study notes with custom tags, and clickable 15-upload baseline bar chart" />
</p>

- **Distraction-Free `1080px` Detail Studio & Lossless Return**: Clicking any video opens a centered full-width teardown workspace (`Cmd+I`). Press `Esc` or `Cmd+[` (`Ctrl+[`) to return to your list with **100% of scroll position, active filters, and compare selections preserved**, or step through the batch with `J` / `K` and `1--4` tab hotkeys.
- **Hero `180px` Legibility Audit, Study Notes & Cleaned Description Links**: Toggle the cover stage between `Full HD` and real `180x101` mobile feed size; mark status (`To Study / Adaptable / Produced`) with multi-line notes and `#tags` (searchable in Saved Bookmarks and auto-injected into AI prompts); click any `#1..#15` historical bar to inspect sibling uploads; and extract UTM-cleaned, deduplicated external GitHub/product/tool URLs from the video description.
- **`180px` Feed Shadow-Boxing Sandbox**: Back on any discovery grid, click **Test My Draft** to inject your own local PNG/JPG/WebP cover draft and 1--2 candidate titles directly among real niche outliers -- complete with 1-click shuffle, `180px` mobile scale, blind-mask mode, and Dark/Light theme flip.

<p align="center">
  <img src="docs/assets/screenshots/detail-studio-blueprint.webp" width="860" alt="Outspike Video Detail Studio Retention and Script tab showing 40-bin Most Replayed curve, Top 3 peak quote cards with ?t= deep links, speaking-pace telemetry, and StoryBlueprint transcript integration" />
</p>

- **`Most Replayed` Curve, Storyboard Strip & `StoryBlueprint`**: Inspect the 40-bin `Most Replayed` heatmap scrubber aligned with chapters and comment hotspots, lazy Storyboard frame previews, Top 3 retention peak quote cards, neutral speaking-pace telemetry (`WPM`), and a multi-act **StoryBlueprint** paired with the highlighted `00:00 - 00:45` Golden Opening Hook transcript, exact-second `?t=MM:SS` YouTube jumps, and per-line `+ Clip`.
- **SQLite-Cached Top 20 Hot Comments & 5-Language AI Prompt Studio**: Fetch and cache Top 20 audience comments (`1` unit once, `0` repeat quota) to cluster viewer questions, objections, and follow-up requests, then copy or export 4 structured AI prompts (Full Forensic Teardown, Cover/Title CTR Gap, Opening 45s Hook Reverse, Cross-Niche Adaptation), **StoryBlueprint** (`.md`), or **SourceDossier** (`.md` / `.json`).

---

### 4. Atomic Swipe Library, Multi-Video Compare & Source Dossier

<p align="center">
  <img src="docs/assets/screenshots/swipe-library.webp" width="860" alt="Outspike Atomic Swipe Library showing reusable Opening Hooks, Title Formulas, Thumbnail Frames with cached cover previews, and Retention Peak Clips filtered by tags" />
</p>

- **Atomic Swipe Library**: Clip reusable **Opening Hooks**, **Title Formulas**, **Thumbnail Frames** (with local cover thumbnails), and **Retention Peak Clips** while tearing down videos; filter instantly by category, `#tag`, or keyword, jump back to source videos at `0` quota, and export clean `.md` / `.json`.
- **Multi-Video Topic Compare & Tool-Agnostic `SourceDossier` (`2--5` Videos, `0` Extra Quota)**: Check `2--5` videos on any grid or leaderboard table (shown in the top hero) to batch-assign their channels into a Watchlist group, copy a horizontal Markdown comparison brief or AI differentiation prompt, or export an objective **Cross-Source `SourceDossier`** (`outspike.source_dossier.v1`) merging comparative `VPH`/velocity/multiplier metrics, cleaned description links, shared viewer pain points, `Most Replayed` peak quotes, and chapter-segmented transcripts.
- **1-Click Clean Table Exports**: Export any filtered view to Downloads as Excel-ready UTF-8 BOM CSV (`Cmd+E` / `Ctrl+E`) or UTF-8 JSON (`Cmd+Shift+E` / `Ctrl+Shift+E`).

---

## Headless CLI (`outspike-cli`)

Outspike ships a **zero-GPUI, zero-Tokio headless CLI binary** (`crates/outspike-cli`) sharing the exact same local SQLite WAL database (`OUTSPIKE_CONFIG_DIR` aware), `settings.json` proxy config, and encrypted API key vault as the desktop app. Clean JSON or Markdown goes strictly to `stdout` (diagnostics and errors go to `stderr` with deterministic `ExitCode`s) so you can pipe Outspike straight into scripts, editors, or downstream AI and video production agents:

```bash
# 1. Discovery: grouped Watchlist hot feed (0-quota RSS fast scan / offline) & Niche Pack / query scan
cargo run -p outspike-cli -- watchlist hot --days 1 --group "AI & Agents" --duration long --sort vph --rss-fast --md
cargo run -p outspike-cli -- watchlist hot --days 7 --duration short --sort vel_mult --offline --json
cargo run -p outspike-cli -- scan tech_ai --days 7 --mode fresh --include-long --json
cargo run -p outspike-cli -- scan "indie saas pricing" --days 30 --mode outlier --md

# 2. Tool-agnostic Source Dossier (single video or 2..5 cross-source merged facts, MD or JSON)
cargo run -p outspike-cli -- dossier "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- dossier VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --json

# 3. Forensic inspection, Creator Lab DNA, Topic Compare, StoryBlueprint & local Swipe Library search
cargo run -p outspike-cli -- inspect "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- channel @handle --json
cargo run -p outspike-cli -- compare VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --prompt --niche "Indie Dev"
cargo run -p outspike-cli -- blueprint VIDEO_ID --json
cargo run -p outspike-cli -- atoms search --status adaptable --tag solo-founder --md
```

- **Cache-first & offline-ready**: hits local SQLite cache by default; pass `--offline` for guaranteed zero-network runs, `--refresh` to bypass the 24h cache, or `--lang en|zh-CN|zh-TW|ja|ko` to localize Markdown reports and AI briefs.
- **Tool-agnostic `SourceDossier` contract (`outspike.source_dossier.v1`)**: exports pure, verifiable facts (hard metrics, cleaned description product/repo links, chapters, full transcripts, Top 3 `Most Replayed` quotes, and viewer debates) without locking into any single prompt framework or renderer.

---

## Themes, Scaling & Dynamic App Icons

<table>
  <tr>
    <td width="50%">
      <img src="docs/assets/screenshots/card-appearance-studio.webp" width="430" alt="Outspike Preferences Appearance and Icon workbench showing Light, Dark, and Follow System previews, 4 dynamic macOS app icons, corner radius, and interface scale" />
    </td>
    <td width="50%">
      <img src="docs/assets/screenshots/card-theme-picker.webp" width="430" alt="Outspike 48-theme searchable 4-column color theme swatch grid in Preferences" />
    </td>
  </tr>
</table>

- **48+ Zero-Green Themes & Custom `themes/*.json`**: Ships with **5 official Zero-Green Outspike brand pairs** (Cobalt, Amber Ice, Indigo, Flame, Monochrome), **OpenLogi Dark/Light**, and **21 curated upstream packs** (Catppuccin, Tokyo Night, Gruvbox, Flexoki, Ayu, Everforest, Solarized, macOS Classic, and more) with automatic WCAG contrast self-healing, plus automatic loading of user `<ConfigDir>/themes/*.json` files.
- **Live Preview, Scaling & Atomic Rollback**: Tune Light / Dark / Follow System (`NSAppearance` sync on macOS), Corner Radius (`0px / 6px / 12px`), Interface Scale (`90%--125%`), and **4 dynamic 3D macOS App Icons** with 1-frame live preview and guaranteed rollback on Cancel.

<div align="center">
  <table>
    <tr>
      <td align="center" width="25%">
        <img src="assets/icons/previews/amber_ice.png" width="68" alt="Amber Ice App Icon" /><br />
        <sub><b>Amber Ice</b> (Default)</sub>
      </td>
      <td align="center" width="25%">
        <img src="assets/icons/previews/obsidian.png" width="68" alt="Obsidian App Icon" /><br />
        <sub><b>Obsidian</b></sub>
      </td>
      <td align="center" width="25%">
        <img src="assets/icons/previews/quartz.png" width="68" alt="Quartz App Icon" /><br />
        <sub><b>Quartz</b></sub>
      </td>
      <td align="center" width="25%">
        <img src="assets/icons/previews/prism.png" width="68" alt="Cyber Prism App Icon" /><br />
        <sub><b>Cyber Prism</b></sub>
      </td>
    </tr>
  </table>
</div>

<p align="center">
  <img src="docs/assets/screenshots/theme-gallery.webp" width="860" alt="Outspike v0.2.0 live 2x2 multi-theme workbench gallery showing Outspike Cobalt Dark, Outspike Cobalt Light, Outspike Indigo Dark, and Tokyo Night" />
</p>
<p align="center">
  <sub>Live 2x2 workbench gallery: <b>Outspike Cobalt Dark</b> &middot; <b>Outspike Cobalt Light</b> &middot; <b>Outspike Indigo Dark</b> &middot; <b>Tokyo Night</b></sub>
</p>

<details>
<summary>View all global keyboard shortcuts (macOS / Windows &amp; Linux)</summary>

<br />

| Shortcut (macOS / Win & Linux) | Action |
| :--- | :--- |
| `Cmd+K` / `Ctrl+K` | Focus Topbar Quick Search (type to filter locally; `Enter` for keyword blitz with `+ Save as Pack`, paste any YouTube video URL/ID for direct teardown, or paste `@handle` / `UC...` to launch Creator Lab) |
| `Cmd+N` / `Ctrl+N` | Open Dual-Track Niche Pack Builder |
| `Cmd+R` / `Ctrl+R` | Force-refresh active Niche Pack, Watchlist radar, Creator Lab 50-upload profile, or custom search |
| `Cmd+E` / `Ctrl+E` | Export currently filtered outlier list as Excel-ready UTF-8 BOM CSV to Downloads |
| `Cmd+Shift+E` / `Ctrl+Shift+E` | Export currently filtered outlier list as UTF-8 JSON to Downloads |
| `Cmd+,` / `Ctrl+,` | Open Preferences (General &amp; Network + Appearance &amp; Icon with live preview and atomic Cancel rollback) |
| `Cmd+B` / `Ctrl+B` | Toggle Left Navigation Sidebar |
| `Cmd+I` / `Ctrl+I` | Open or close Full-Width Focused Video Detail Studio for the selected video |
| `Esc` or `Cmd+[` / `Ctrl+[` | Return from Focused Video Detail Studio to originating list (100% scroll, filter &amp; compare state preserved) |
| `1` / `2` / `3` / `4` | Switch detail tabs (`Outlier Math & Links`, `Hot Comments`, `Retention & Script`, `AI Prompt Studio`) when not typing in an input |
| `J` / `K` | Step to `Next` / `Prev` video in the active batch inside Focused Video Detail Studio |
| `Cmd+L` / `Ctrl+L` | Instant zero-reload toggle between your two most recently used UI &amp; Prompt Studio languages (`English / 简体中文 / 繁體中文 / 日本語 / 한국어`) |
| `Cmd+Shift+L` / `Ctrl+Shift+L` | Toggle effective Dark / Light theme |

</details>

### Platform Support

| Capability | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| GPU Rendering (120Hz) | Metal | Direct3D 11 | Vulkan / X11 / Wayland |
| Native Titlebar &amp; Window Controls | Immersive traffic lights | Win11 Snap Layouts + Min/Max/Close | Native window chrome |
| Encrypted Credential Storage | Machine-bound AES-256-GCM `0600` vault (zero prompts) | Windows Credential Manager (DPAPI) | Linux Secret Service (AES-256-GCM `0600` fallback) |
| Automatic System Proxy Fallback | `scutil --proxy` + env | WinINET Registry + env | Environment variables |
| High-DPI &amp; Compact Laptops | Retina native | `PerMonitorV2` (`1120x640` min) | X11 / Wayland HiDPI |
| Appearance &amp; Themes | 48+ themes, `NSAppearance` sync, 4 dynamic Dock/Finder icons | 48+ themes, Light/Dark/System, `90%--125%` scale | 48+ themes, Light/Dark/System, `90%--125%` scale |
| Export (UTF-8 JSON, Excel BOM CSV &amp; Dossier) | Yes | Yes | Yes |
| Release Packages | `.dmg` (`arm64`, `x64`) | `Setup.exe`, portable `.zip` (static CRT) | `.deb`, `.tar.gz` (`x86_64`) |

---

## Install

| Platform | Minimum System | Architecture |
| :--- | :--- | :--- |
| macOS | macOS 12.0 or later | Apple Silicon (`arm64`), Intel (`x86_64`) |
| Windows | Windows 10 (1903+) / Windows 11 | `x86_64` (no VC++ Redistributable needed) |
| Linux | Ubuntu 22.04+ / Debian-compatible | `x86_64` |

All release archives and `.sha256` checksums are published on [GitHub Releases](https://github.com/wuyexiong/outspike/releases/latest). To build or package from source, see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

### macOS

<p>
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-aarch64-apple-darwin.dmg">
    <img src="docs/assets/buttons/download-macos-arm64.svg" width="260" alt="Download for macOS: Apple Silicon (.dmg)" />
  </a>
  &nbsp;
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-x86_64-apple-darwin.dmg">
    <img src="docs/assets/buttons/download-macos-x64.svg" width="260" alt="Download for macOS: Intel x86_64 (.dmg)" />
  </a>
</p>

> [!NOTE]
> **First launch on macOS (Gatekeeper)**: Prebuilt `.dmg` releases are currently ad-hoc signed without paid Apple notarization. After dragging `Outspike.app` into `/Applications`, if macOS says the app is damaged or from an unidentified developer, clear the quarantine attribute once in Terminal:
> ```bash
> xattr -cr /Applications/Outspike.app
> ```

### Windows

<p>
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-x86_64-pc-windows-msvc-Setup.exe">
    <img src="docs/assets/buttons/download-windows-setup.svg" width="260" alt="Download for Windows: Installer (Setup.exe)" />
  </a>
  &nbsp;
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-x86_64-pc-windows-msvc.zip">
    <img src="docs/assets/buttons/download-windows-zip.svg" width="260" alt="Download for Windows: Portable (.zip)" />
  </a>
</p>

> [!NOTE]
> **First launch on Windows (SmartScreen)**: Because prebuilt binaries are not signed with a commercial EV certificate, Windows Defender SmartScreen may display an unrecognized-app prompt on first run. Click **More info -> Run anyway** (or verify the `.sha256` checksum / build from source).

### Linux

<p>
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/outspike-linux-x86_64.deb">
    <img src="docs/assets/buttons/download-linux-deb.svg" width="260" alt="Download for Linux: Debian / Ubuntu (.deb)" />
  </a>
  &nbsp;
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/outspike-linux-x86_64.tar.gz">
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
   - Paste your API key (encrypted locally without plaintext config or log leakage; power users can also inject `OUTSPIKE_YOUTUBE_API_KEY` via shell or 1Password CLI `op run` for zero-disk mode).
   - Configure proxy mode if needed: enter an explicit HTTP/SOCKS5 URI (e.g. `http://127.0.0.1:7897`), **leave empty** to auto-follow your OS manual system proxy (PAC scripts unsupported), or enter `none` to force direct connection -- then click **Test Ping**.
   - Pick a pinned Niche Pack on the top scope bar and click **Scan**, import the **80-channel Watchlist seeds** for `0`-quota RSS tracking, or press `Cmd+K` (`Ctrl+K`) to paste any keyword, YouTube URL, or `@handle`.

> [!TIP]
> **Daily Free Quota Math**: Google grants **10,000 free units every day** (resetting at Midnight Pacific Time, tracked live in Outspike's DST-aware `America/Los_Angeles` ledger). Because Outspike batches `videos.list` and `channels.list` in chunks of 50 (`1 unit` per 50 items), caches scans in SQLite for 24 hours, and probes Watchlist uploads via `0`-quota RSS, **10,000 free daily units easily cover 15+ deep niche scans plus daily watchlist tracking for `$0`**.

---

## Privacy & Security

- **Zero Telemetry, Zero Cloud Servers**: Outspike talks exclusively to `googleapis.com` and `youtube.com` / `i.ytimg.com` (plus optional community `sponsor.ajay.app` when SponsorBlock lookup is triggered) directly from your machine or configured local proxy.
- **Encrypted Secret Storage & Zero-Disk Env Mode**: Your API key is never written to `settings.json`, SQLite, exports, or logs. Windows uses `Windows Credential Manager` (DPAPI); Linux uses `Linux Secret Service` (with automatic `AES-256-GCM` `0600` fallback on headless systems); macOS uses a machine-bound `AES-256-GCM` (`HKDF-SHA256` from `IOPlatformUUID` + local user) `0600` vault file (`~/Library/Application Support/com.outspike.app/.youtube_api_key`) so ad-hoc signed open-source builds never trigger repetitive Keychain password prompts. Set `OUTSPIKE_YOUTUBE_API_KEY` to supply the key strictly in memory without touching disk.
- **Sandbox Override**: Set `OUTSPIKE_CONFIG_DIR=/path/to/dir` to run completely isolated from your personal database, cache, and credential vault.

## Community & Feedback

Outspike is built in the open for YouTube creators, researchers, and indie developers. Join the conversation:

- **Q&A & Setup Help**: Ask questions, troubleshoot BYOK API / proxy setup, or compare workflows in [GitHub Discussions (Q&A)](https://github.com/wuyexiong/outspike/discussions/categories/q-a).
- **Share Niche Packs, Watchlists & Themes**: Post custom Niche Pack seeds, Watchlist channel lists, or `themes/*.json` palettes in [Show & Tell](https://github.com/wuyexiong/outspike/discussions/categories/show-and-tell), or propose new features in [Ideas](https://github.com/wuyexiong/outspike/discussions/categories/ideas).
- **Bug Reports**: Report reproducible issues or platform edge cases in [GitHub Issues](https://github.com/wuyexiong/outspike/issues).
- **Creator Chat Groups (Discord / QQ / WeChat)**: Dedicated real-time chat channels will be linked here as the community grows -- follow [Announcements](https://github.com/wuyexiong/outspike/discussions/categories/announcements) to hear first.

> [!TIP]
> **Enjoying Outspike?** If it saves you `$29--$79/month` on YouTube topic research, consider giving the repo a **Star**, clicking **Watch -> Custom -> Releases** to get notified when new builds ship, or sharing it with fellow creators and indie builders.

## Changelog & Releases

All notable changes are documented in [CHANGELOG.md](CHANGELOG.md) following [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/). Prebuilt installers and portable archives are published on [GitHub Releases](https://github.com/wuyexiong/outspike/releases).

> [!NOTE]
> **Active Development**: Outspike is shipping rapidly and defaults may continue to evolve. **Star** the repo or **Watch** releases to stay notified as new builds land.

## Developing

See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for build prerequisites, local testing, and macOS/Windows/Linux packaging, and [AGENTS.md](AGENTS.md) for architecture boundaries and contributor/agent guardrails.

## Acknowledgments

- [gpui-kit](https://github.com/longbridge/gpui-kit) & [GPUI](https://www.gpui.rs/) for powering native 120Hz GPU rendering and desktop UI primitives in Rust.
- [Zedis](https://github.com/vicanso/zedis) and [OpenLogi](https://github.com/AprilNEA/OpenLogi) for open-source Rust + GPUI desktop architecture, workspace lint guardrails, theme workbench design, and packaging inspiration.
- [Lucide](https://lucide.dev/) for the clean vector icon set behind Outspike's Zero-Emoji UI.

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option.

---

**Not affiliated with YouTube or Google LLC.** "YouTube" and "YouTube Data API" are trademarks of Google LLC.
