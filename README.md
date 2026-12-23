> [!NOTE]
> **Outspike is under active development** and shipping fast -- features and defaults may continue to evolve. Give the repo a **Star**, **Watch** releases, or follow [CHANGELOG.md](CHANGELOG.md) to stay notified as new builds land.

<p align="center">
  <img src="assets/icon.png" width="128" alt="Outspike" />
</p>

<h1 align="center">Outspike</h1>
<p align="center">
  <strong>Native 120Hz YouTube outlier scout &amp; forensic teardown studio, written in Rust.</strong><br />
  Hunt low-subscriber breakouts (<code>5x--500x</code>) with zero subscriptions (BYOK) and 100% local-first privacy.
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
  <img alt="Pricing BYOK $0/mo" src="https://img.shields.io/badge/pricing-BYOK_$0%2Fmo-D97706?style=flat" />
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
  <a href="#why-outspike">Why Outspike</a> &middot;
  <a href="#features">Features</a> &middot;
  <a href="#themes-scaling--dynamic-app-icons">Themes &amp; Icons</a> &middot;
  <a href="#install">Install</a> &middot;
  <a href="#1-minute-free-byok-setup-youtube-data-api-v3">1-Min Setup</a> &middot;
  <a href="CHANGELOG.md">Changelog</a> &middot;
  <a href="docs/DEVELOPMENT.md">Developing</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/workbench-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/screenshots/workbench-light.png" />
    <img src="docs/assets/screenshots/workbench-dark.png" width="860" alt="Outspike three-pane 120Hz native desktop workbench showing sidebar niche packs, outlier radar grid, and forensic teardown inspector" />
  </picture>
</p>

<p align="center">
  <sub>Native 120Hz GPU rendering on macOS (Metal), Windows (Direct3D 11), and Linux (Vulkan) &mdash; automatically adapts to GitHub Dark / Light mode.</sub>
</p>

---

## Why Outspike

> **Tired of paying $29--$79/month for sluggish web tools just to spot YouTube outliers? Outspike brings the entire discovery-to-teardown loop into a native Rust workstation for $0/month.**

Studying 1,000,000-subscriber channels introduces severe **Subscriber Bias** -- giant creators get 200K views from routine uploads regardless of topic or packaging. The real proof of **validated topic + high-CTR cover/title curiosity gap + opening 45s retention hook** lives on **low-subscriber channels (500 to 30,000 subs)** whose single long-form upload surges **5x to 500x above their own 15-upload median**.

What Outspike gives you out of the box:

- **Native 120Hz desktop speed.** Built with Rust + GPUI (`Metal` / `Direct3D 11` / `Vulkan`), zero Electron, zero Tokio bloat, and static-CRT Windows builds with no VC++ Redistributable required.
- **Anti-noise outlier math.** Automatically drops Shorts (`<180s`) and intercepts Google Ads paid-promotion spikes (`likes / views < 0.15%`, while preserving creators who hide public like counts).
- **End-to-end forensic teardown loop.** Audit the 15-upload baseline chart, test cover typography at real `180px` mobile feed scale, read SQLite-cached Top 20 hot comments, isolate the `00:00 - 00:45` opening hook transcript at `0` API quota, and copy ready-to-paste AI prompts in one click.
- **Pay $0/month forever.** Bring your own free Google Cloud YouTube Data API v3 key (10,000 free units/day). Batching (`1 unit` per 50 items) + 24-hour SQLite WAL caching stretches that quota to 15+ deep scans per day.
- **100% local-first privacy.** Zero cloud servers, zero telemetry, zero plaintext keys on disk -- API keys stay encrypted via machine-bound `AES-256-GCM` (`0600` vault on macOS, zero Keychain password prompts), `Windows Credential Manager` (DPAPI), `Linux Secret Service`, or optional zero-disk `OUTSPIKE_YOUTUBE_API_KEY` env injection.

<details>
<summary>Compare Outspike vs commercial web SaaS and ad-hoc scrapers</summary>

<br />

| Dimension | Commercial Web SaaS (`1of10`, `TubeLab`, `Viewstats Pro`) | Ad-Hoc CLI Scrapers / Extensions | **Outspike (Open-Source Native Studio)** |
| :--- | :--- | :--- | :--- |
| **Monthly Cost** | `$29` to `$79 / month` recurring subscription | Free, brittle, manual CSV wrangling | **$0 / month (BYOK free YouTube Data API v3 quota)** |
| **Baseline Accuracy** | Often skewed by Shorts or paid ad traffic | Rarely computes true per-channel medians | **Excludes Shorts (`<180s`), rejects paid-ad spikes (`<0.15%`), computes true 15-upload long-form median** |
| **Teardown Workflow** | Discovery grid only; copy-pasting links elsewhere | Raw JSON dumps without visual inspection | **Full-Width Focused Video Detail Studio (`1080px` Hero + 4 Wide Tabs): clickable 15-bar chart, cleaned description links, `180px` mobile stage, Top 20 hot comments, `StoryBlueprint` acts + `?t=` jumps, 4 AI prompt templates** |
| **Runtime & Feel** | Heavy browser DOM lag on large cover grids | Terminal text only | **Native Metal / Direct3D 11 / Vulkan 120Hz virtualized grid** |
| **Privacy & Data** | Searches and watchlists tracked on vendor cloud | Plaintext keys in `.env` files | **100% local SQLite (`WAL`) + encrypted secret vault / zero-disk env + zero telemetry** |

</details>

---

## Features

### Outlier Radar & Dual-Track Funnel

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-radar-grid.png" width="440" alt="Outspike outlier radar grid with filter bar, mega-spike badges, MINED sibling badges, and 1-click CSV/JSON export" /></td>
    <td width="48%">
      <b>Four-stage low-quota outlier funnel</b>
      <ul>
        <li><b>Intent-First 7-Item Primary Sidebar &amp; Physically Isolated Dual Pools</b>: navigate directly by creator intent in the fixed 7-item primary sidebar (<b>Outlier Scout</b>, <b>Fresh Breakouts</b>, <b>Watchlist</b> + <b>Saved</b>, <b>Swipe Elements</b>, <b>My Channel</b>, <b>Recent Direct</b>); <b>Outlier Scout</b> (<code>order=relevance</code> + dual-layer packaging hooks &amp; sub-niche seeds, <code>&lt;= 50K</code> subs, <code>&gt;= 3.5x</code> median, default <b>Cover Wall Grid</b>) and <b>Fresh Breakouts</b> (dedicated <code>24h / 5d / 7d / 14d</code> pill toolbar propagated straight to YouTube API <code>publishedAfter</code> with <code>order=viewCount</code> + explicit 1--3 word topic seeds, default <code>Any (0.0)</code> cumulative multiplier, optional <code>&gt;20m</code> deep long-form search toggle, <b>Top-45 High-VPH Channel Quota Guardrail</b> at <code>~650--700</code> units, and default 120Hz <b>Compact Leaderboard Table</b>) maintain physically isolated SQLite (<code>in_outlier_pool</code> / <code>in_fresh_pool</code>) and memory pools with zero cross-contamination; computes both cumulative <code>Outlier Multiplier</code> and relative <b>Velocity Multiplier</b> (<code>VPH</code> vs recent 15-upload median velocity) across cards, Detail Studio, exports, and sorting</li>
        <li><b>Dual-track scoring</b> catches both single-video <code>3.5x--500x+</code> mega-spikes and young <b>STREAK</b> winners maintaining surging views-to-subs ratios across 4+ uploads</li>
        <li><b>Zero-extra-quota deep-mining (<code>MINED</code>)</b> surfaces hidden sibling hits while auditing each channel's last 15 long-form uploads</li>
        <li><b>Creator Lab, Split Master-Detail Watchlist Roster, 80-Channel Curated Seeds, 0-Quota RSS Fast Scan &amp; Batch Dormant Pruning</b>: open any creator's <code>Lab</code> button or paste <code>@handle</code> in <code>Cmd+K</code> to run a 3-unit 50-upload DNA audit (<code>Top 20% vs Bottom 20%</code> contrast, repeatable series clusters, breakout inflection, 20-cover Packaging Wall, and <code>My Channel</code> benchmarking); manage 200--500+ tracked creators in a dedicated <b>Master-Detail Split Watchlist Workbench</b> (standardized <code>30px</code> horizontal group capsule rail + <code>28px</code> segmented filter rail, collapsible left 120Hz virtualized channel roster with instant search &amp; 5 sort modes, click any channel row to focus the right video stream on that creator or click <code>Lab</code> for DNA teardown); seed your Watchlist in 1 click from the built-in <b>5-Group / 80-Channel Curated Vertical Seed Catalog</b> (<code>AI &amp; Agents</code>, <code>CS &amp; Systems</code>, <code>Indie App &amp; SaaS</code>, <code>Startups &amp; Founders</code>, <code>Business &amp; Tech Forensics</code>) or import/export custom TXT / JSON manifests; audit tracked channels with <code>0</code>-quota evidence-backed <b>SNR Health Badges</b> (<code>Dormant &gt;90d</code>, <code>Shorts &gt;=60%</code>, <code>Low Organic</code> -- zero black-box 0..100 scores) and 1-click <code>&gt;90d / &gt;180d / +Low SNR</code> atomic batch pruning to save Deep Refresh quota; filter across <code>Today (24h) / 5d / 7d / 30d / All</code>, sort by <code>VPH Surge / Daily Velocity / Multiplier / Total Views</code>, choose duration mode (<code>&gt;=3m</code> / <code>&gt;=1m</code> / <code>All incl. Shorts</code>), and trigger either <b>RSS Fast Scan</b> (<code>0</code>-quota official channel Atom RSS probe + batched <code>videos.list</code> at <code>1</code> unit per 50 videos) or <b>Deep Refresh</b> (up to <code>50</code> uploads/channel at <code>1</code> unit/channel)</li>
        <li><b>Recent Lookups &amp; 1-Click Pack Promotion</b>: automatic last-20 <code>Cmd+K</code> history for <code>0</code>-quota recall within 24h cache, plus <code>+ Save as Pack</code> to promote winning ad-hoc keyword blitzes directly into custom sidebar Niche Packs</li>
        <li><b>Top Pinned Niche Scope Pill Bar, Pre-Scan Quota Pill &amp; 4 Decoupled Workbenches</b>: scope either discovery pool across <code>All</code> or any pinned Niche Pack in one click (3 core packs pinned out of the box, temporary unpinned pill preview with 1-click <code>Pin</code>, and a <code>+K</code> More dropdown for quick switching/pinning) alongside an inline cache-provenance badge, compact pre-scan quota pill (<code>~660u</code> vs <code>0u cached</code> with remaining-unit breakdown tooltip), and primary scan/rescan CTA; <b>Watchlist</b> and <b>Saved</b> each render clean, dedicated headers (with their own Grid / Compact Table view switcher and 1-click CSV/JSON export) completely free of discovery filter noise, while each discovery workbench remembers its own preferred 16:9 <b>Cover Wall Grid</b> or 120Hz virtualized <b>Compact Leaderboard Table</b> (15--20 videos per screen with <code>BoundedImageCache</code> micro-thumbnails, <code>VPH</code>, <code>Velocity Multiplier</code>, channel multiplier, views, subs, publish hours, clickable sort headers, compare checkboxes, and bookmarks)</li>
        <li><b>24-hour SQLite WAL cache</b> re-filters by subs, multiplier, window, language, per-channel cap, style, or sort in <code>&lt;1 ms</code> at <code>0</code> quota</li>
        <li><b>Multi-Video Topic Compare, Batch Watchlist Grouping &amp; Cross-Source Dossier (2--5 Videos, 0 Extra Quota)</b>: check <code>2--5</code> cards directly on the grid to reveal a floating compare action bar; batch-add all selected videos' channels (auto-deduplicated) into an existing or new Watchlist group, copy a structured Markdown comparison brief or AI Differentiation Topic Prompt, export <code>.md</code> / <code>.json</code>, or copy/export a strictly <b>Tool-Agnostic Cross-Source Dossier</b> (<code>outspike.source_dossier.v1</code>) merging comparative VPH/velocity/multiplier metrics, cleaned description product/repo links, shared audience questions/debates, retention peaks, and full chapter-segmented transcripts</li>
        <li><b>180px Feed Shadow-Boxing (Cover x Title Blind-Test Sandbox)</b>: click <code>Test My Draft</code> in the filter bar to load a local PNG/JPG/WebP cover draft (downscaled via <code>BoundedImageCache</code>, zero GPU leaks), enter 1--2 candidate titles for A/B blind testing, shuffle your draft(s) directly among real niche outliers, toggle <code>180px Feed</code> compact scale, toggle <code>Blind Mask</code> for zero visual giveaway, and flip Dark / Light theme in one click</li>
        <li><b>Atomic Swipe Library</b>: browse, filter by kind (<code>Opening Hook</code> / <code>Title Formula</code> / <code>Thumbnail Frame</code> / <code>Retention Peak Clip</code>), tag, or keyword, preview cached cover frames, jump back to source videos at <code>0</code> quota, and export one-way clean <code>.md</code> / <code>.json</code> synced with <code>outspike-cli atoms search</code></li>
        <li><b>1-click clean export</b> to Downloads as UTF-8 JSON (<code>Cmd+Shift+E</code> / <code>Ctrl+Shift+E</code>) or Excel-ready UTF-8 BOM CSV (<code>Cmd+E</code> / <code>Ctrl+E</code>)</li>
      </ul>
    </td>
  </tr>
</table>

### Full-Width Focused Video Detail Studio (Hero Stage + 4 Wide Tabs)

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-math-180px.png" width="440" alt="Outspike Focused Video Detail Studio showing the 180px mobile feed legibility stage, 15-upload channel baseline chart, cleaned description links, and SQLite-cached Top 20 hot comments" /></td>
    <td width="48%">
      <b>Full-Width Hero Stage &amp; Tabs 1--2 &mdash; Outlier Math, Cleaned Links &amp; Hot Comments</b>
      <ul>
        <li><b>Dedicated Full-Width Detail Studio &amp; Lossless Return</b>: clicking any card, table row, or Creator Lab cover opens a distraction-free <code>1080px</code> centered teardown studio (giving the discovery grid 4--5 full columns in list mode) with 100% preserved scroll position and filters on <code>Esc</code> / <code>Cmd+[</code>, batch <code>Prev [K] / Next [J]</code> stepping, and 1-click <code>+ Compare (N/5)</code></li>
        <li><b>2-Column Hero Stage &amp; 180px Mobile Feed Audit</b>: pairs a <code>356x200</code> cover audit stage (1-click toggle between <code>Full HD</code> and exact <code>180x101</code> mobile feed scale) with full unclipped title, channel link, 4 hard KPI cards (<code>Median Outlier Mult</code>, <code>Views vs Baseline</code>, <code>VPH + Velocity Mult</code>, <code>Organic Like/View</code>), and quick actions</li>
        <li><b>Multi-Line Study Notes, Custom <code>#Tags</code> &amp; Live <code>Clipped (N)</code> Drawer</b>: mark videos as <code>To Study / Adaptable / Produced</code>, write multi-line takeaways, attach custom <code>#tags</code> (persisted in SQLite, filterable by <code>#tag</code> in Saved Bookmarks, and auto-injected into AI prompts), and inspect/edit/remove atoms already clipped from this video inline</li>
        <li><b>Clickable 15-Upload Chart &amp; Cleaned Description References</b>: click any <code>#1..#15</code> historical bar to inspect that sibling upload directly; Tab 1 also mines cleaned, UTM-stripped, deduplicated external repo/tool/app links from the description alongside a collapsible raw description viewer</li>
        <li><b>Top 20 Hot Comments &amp; 2-Column Signal Mine</b>: fetched on demand for <code>1</code> quota unit and cached offline in SQLite (<code>0</code> repeat quota), clustering 10-second timestamp hotspots and mining audience questions, debates, and follow-up requests</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-hook-prompt.png" width="440" alt="Outspike Focused Video Detail Studio showing StoryBlueprint multi-act narrative arc, 00:00 to 00:45 Opening Hook Zone transcript, ?t= jumps, and 2-column AI Prompt Studio" /></td>
    <td width="48%">
      <b>Tabs 3--4 &mdash; StoryBlueprint Narrative Arc, <code>?t=</code> Jumps &amp; 2-Column AI Prompt Studio</b>
      <ul>
        <li><b>StoryBlueprint Multi-Act Sidebar &amp; Zero-Quota Transcript</b>: Tab 3 pairs a <code>316px</code> <b>StoryBlueprint</b> narrative arc column (fusing official chapters or auto-derived retention acts with psychological <code>ActIntentKind</code>, duration share <code>%</code>, peak badges, recommended <code>VisualCarrierKind</code>s, and 1-click <code>Copy StoryBlueprint (.md)</code>) with the full timeline transcript and isolated <code>00:00 - 00:45</code> Golden Hook Zone</li>
        <li><b>Exact-Second <code>?t=</code> YouTube Jumps &amp; Per-Line <code>+ Clip</code></b>: jump straight to the exact second on YouTube (<code>?t=MM:SS</code>) from the <code>208x117</code> Storyboard preview bar, Top 3 <code>Most Replayed</code> peak trio cards, Golden Hook header, or any individual transcript line -- or click <code>+ Clip</code> on any spoken line to save it straight into your Atomic Swipe Library</li>
        <li><b>Progressive Retention Curve &amp; Storyboard Hover Strip (0 Quota)</b>: dual-path <code>Most Replayed</code> heatmap (40-bin scrubber aligned with chapters and comment hotspots), lazy local Storyboard frame cropping via <code>BoundedImageCache</code>, optional <code>SponsorBlock</code> ratios, and offline <code>PacingTelemetry</code></li>
        <li><b>2-Column AI Prompt Studio, Source Dossier &amp; StoryBlueprint Export</b>: left controls + evidence status pills (<code>StoryBlueprint</code>, <code>Desc Links</code>, <code>Retention Peaks</code>, <code>Full / Compact 12K</code>) paired with a live wide Markdown preview and 1-click copy/export for all 4 5-locale AI templates, tool-agnostic <code>SourceDossier</code> (<code>.md</code> / <code>.json</code>), and <code>StoryBlueprint</code> (<code>.md</code>)</li>
      </ul>
    </td>
  </tr>
</table>

### Themes, Scaling & Dynamic App Icons

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-appearance-studio.png" width="440" alt="Outspike Preferences Appearance and Icon workbench showing Light, Dark, and Follow System previews, 4 dynamic macOS app icons, corner radius, and interface scale" /></td>
    <td width="48%">
      <b>Dual-Page Appearance Workbench &amp; Dynamic Icons</b>
      <ul>
        <li><b>Live Preview + Atomic Rollback</b>: switch Light, Dark, or Follow System (native macOS <code>NSAppearance</code> sync) with instant live preview and guaranteed rollback on Cancel / Esc</li>
        <li><b>Corner Radius &amp; Interface Scale</b>: tune geometry between <code>Sharp (0px) / Default (6px) / Round (12px)</code> and scale typography from <code>90%</code> to <code>125%</code></li>
        <li><b>4 Dynamic macOS App Icons</b>: preview Dock icons in 1 frame on click and persist your pick to Finder, Launchpad, and Spotlight on save</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-theme-picker.png" width="440" alt="Outspike 48-theme searchable 4-column color theme swatch grid in Preferences" /></td>
    <td width="48%">
      <b>48 Built-in Themes + Custom <code>themes/*.json</code></b>
      <ul>
        <li>Ships with <b>5 official Zero-Green Outspike brand pairs</b> (Cobalt, Amber Ice, Indigo, Flame, Monochrome), <b>OpenLogi Dark/Light</b>, and <b>21 upstream packs</b> (Catppuccin, Tokyo Night, Gruvbox, Flexoki, Ayu, Everforest, Solarized, macOS Classic, and more)</li>
        <li><b>WCAG Contrast Self-Healing</b> automatically normalizes third-party palettes so badges, charts, and dark photo overlays stay crisp in both light and dark modes</li>
        <li>Drop custom theme JSON files into <code>&lt;ConfigDir&gt;/themes/</code> to load your own palettes automatically</li>
      </ul>
    </td>
  </tr>
</table>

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
  <img src="docs/assets/screenshots/theme-gallery.png" width="860" alt="Outspike live multi-theme workbench gallery showing Outspike Amber Ice Dark, Flexoki Light, Gruvbox Dark, and Tokyo Night" />
</p>
<p align="center">
  <sub>Live 2x2 workbench gallery: <b>Outspike Amber Ice Dark</b> &middot; <b>Flexoki Light</b> &middot; <b>Gruvbox Dark</b> &middot; <b>Tokyo Night</b></sub>
</p>

### Niche Packs & Visual Pack Builder

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-pack-builder.png" width="440" alt="Outspike Custom Niche Pack Builder dialog with 24-icon pure Lucide vector picker, bilingual titles, seed phrases, and language defaults" /></td>
    <td width="48%">
      <b>9 Built-in Verticals + Custom Pack Builder</b>
      <ul>
        <li>Ships with 9 ready-to-scout creator verticals plus <code>Cmd+K</code> / <code>Ctrl+K</code> universal keyword blitz for any topic worldwide</li>
        <li>Create, edit, or clone custom packs -- or customize any built-in pack's dual-track seeds in place with 1-click single-pack factory restore -- via the <b>Dual-Track Niche Pack Builder</b> (<code>Cmd+N</code> / <code>Ctrl+N</code>): features side-by-side <b>Outlier</b> (<code>order=relevance</code> hook phrases) and <b>Fresh</b> (<code>order=viewCount</code> 1--3 word topic anchors) seed columns, <b>per-seed enable/pause toggles with live dual-mode scan quota preview</b>, top-bar <code>Pin</code> toggle, a <b>24-icon pure Lucide vector picker</b> (strict Zero-Emoji UI), 5 one-click high-SNR starter templates (AI Agents, CS &amp; Systems, Mobile &amp; Indie Apps, Startups &amp; Solo Founders, Business Models), default language, and subscriber cap</li>
        <li>Native 5-language UI, CLI &amp; Prompt Studio localization (<b>English / 简体中文 / 繁體中文 / 日本語 / 한국어</b> + OS Follow System, with instant <code>Cmd+L</code> / <code>Ctrl+L</code> MRU two-language quick toggle)</li>
      </ul>
    </td>
  </tr>
</table>

<details>
<summary>View all 9 built-in creator Niche Packs and sample seed phrases</summary>

<br />

| Pack ID | Lucide Icon | Niche Pack | Creator Scenarios | Sample High-Intent Seed Phrases |
| :--- | :--- | :--- | :--- | :--- |
| `indie_saas` | `Rocket` | **Indie SaaS & Apps** | Solo founders, Micro-SaaS, mobile apps | `how this simple app makes month`, `micro saas revenue breakdown`, `indie app paywall onboarding` |
| `tech_ai` | `Cpu` | **Tech, AI & Coding** | AI tool reviews, open-source repos, engineering | `why developers are switching to`, `ai coding agent workflow`, `open source github repo breakdown` |
| `biz_finance` | `Briefcase` | **Business & Forensics** | Company teardowns, unit economics, finance | `the hidden business model of`, `startup unit economics breakdown`, `pricing psychology case study` |
| `english_lang` | `Languages` | **English & Languages** | Spoken fluency, shadowing, language acquisition | `how to actually become fluent in english`, `shadowing english pronunciation method` |
| `travel_vlog` | `Compass` | **Travel & Cinematic** | Destination guides, solo travel budgets, filmmaking | `things to know before visiting`, `solo travel budget breakdown`, `digital nomad cost of living` |
| `cycling_gear` | `Bike` | **Cycling & Outdoors** | Road/gravel cycling, bikepacking, ultralight gear | `cycling gear i wish i bought sooner`, `bikepacking setup gear list`, `gravel bike wheelset tire review` |
| `pets_animals` | `PawPrint` | **Pets & Animals** | Feline/canine behavior, vet nutrition, aquascaping | `things dog owners do wrong`, `cat behavior body language science`, `planted aquascape build guide` |
| `gaming_dev` | `Gamepad2` | **Gaming & Indie Dev** | Game design essays, Steam postmortems, devlogs | `million wishlists then the crash`, `indie game steam launch postmortem`, `roguelike game design breakdown` |
| `productivity` | `Layers` | **Productivity & Life** | Second-brain workflows (Obsidian/Notion), habits | `productivity system that actually works`, `obsidian second brain workflow`, `deep work focus routine` |

</details>

<details>
<summary>View all global keyboard shortcuts (macOS / Windows &amp; Linux)</summary>

<br />

| Shortcut (macOS / Win & Linux) | Action |
| :--- | :--- |
| `Cmd+K` / `Ctrl+K` | Focus Topbar Quick Search (type to filter locally; `Enter` for keyword blitz with 1-click `+ Save as Pack`, paste any YouTube video URL/ID for direct teardown, or paste `@handle` / `UC...` to launch Creator Lab; last 20 lookups saved in Recent Lookups) |
| `Cmd+N` / `Ctrl+N` | Open Custom Niche Pack Builder |
| `Cmd+R` / `Ctrl+R` | Force-refresh active Niche Pack, Watchlist Weekly Radar, Creator Lab 50-upload profile, or custom search |
| `Cmd+E` / `Ctrl+E` | Export currently filtered outlier list as Excel-ready UTF-8 BOM CSV to Downloads |
| `Cmd+Shift+E` / `Ctrl+Shift+E` | Export currently filtered outlier list as UTF-8 JSON to Downloads |
| `Cmd+,` / `Ctrl+,` | Open Preferences (General &amp; Network + Appearance &amp; Icon with live preview and atomic Cancel rollback) |
| `Cmd+B` / `Ctrl+B` | Toggle Left Navigation Sidebar |
| `Cmd+I` / `Ctrl+I` | Open or close Full-Width Focused Video Detail Studio for the selected video |
| `Esc` or `Cmd+[` / `Ctrl+[` | Return from Focused Video Detail Studio to originating list (100% scroll &amp; filter preserved) |
| `1` / `2` / `3` / `4` | Switch detail tabs (`Outlier Math & Links`, `Hot Comments`, `Retention & Script`, `AI Prompt Studio`) when not typing in an input |
| `J` / `K` | Step to `Next` / `Prev` video in the active batch inside Focused Video Detail Studio |
| `Cmd+L` / `Ctrl+L` | Instant zero-reload toggle between your two most recently used UI &amp; Prompt Studio languages (`English / 简体中文 / 繁體中文 / 日本語 / 한국어`) |
| `Cmd+Shift+L` / `Ctrl+Shift+L` | Toggle effective Dark / Light theme |

</details>

### Headless CLI (`outspike-cli`)

Outspike also ships a **zero-GPUI, zero-Tokio headless CLI binary** (`crates/outspike-cli`) that shares the exact same local SQLite WAL database (`OUTSPIKE_CONFIG_DIR` aware), `settings.json` proxy config, and encrypted API key vault as the desktop workbench. Clean JSON or Markdown goes strictly to `stdout` (diagnostics and errors go to `stderr`, returning deterministic `ExitCode`s) so you can pipe Outspike straight into scripts, editors, or any downstream AI / video workflow:

```bash
# Discovery layer: grouped Watchlist hot feed (0-quota RSS fast scan / deep refresh / offline) & Niche Pack / query scan
cargo run -p outspike-cli -- watchlist hot --days 1 --group "AI & Dev" --duration long --sort vph --rss-fast --md
cargo run -p outspike-cli -- watchlist hot --days 7 --duration short --sort vel_mult --offline --json
cargo run -p outspike-cli -- scan tech_ai --days 7 --mode fresh --include-long --json
cargo run -p outspike-cli -- scan "indie saas pricing" --days 30 --mode outlier --md

# Tool-agnostic Source Dossier (single video or 2..5 cross-source merged facts, MD or JSON)
cargo run -p outspike-cli -- dossier "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- dossier VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --json

# Forensic inspection, Creator Lab DNA, Topic Compare, StoryBlueprint & local Swipe Library search
cargo run -p outspike-cli -- inspect "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- channel @handle --json
cargo run -p outspike-cli -- compare VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --prompt --niche "Indie Dev"
cargo run -p outspike-cli -- blueprint VIDEO_ID --json
cargo run -p outspike-cli -- atoms search --status adaptable --tag pricing --md
```

- **End-to-end discovery-to-dossier pipeline**: combine `watchlist hot` (`--days 1|5|7|30`, `--group`, `--duration long|short|all`, `--sort vph|vel_mult|velocity|mult|views`, `--rss-fast | --refresh | --offline`) and `scan <query-or-pack>` (`--days 1|5|7|14|30`, `--mode outlier|fresh`, `--include-long`, sharing desktop SQLite cache keys, short-window `order=viewCount`, Top-45 channel quota guardrail, and `velocity_multiplier` in JSON/Markdown) with `dossier <video-id-or-url...>` for zero-GUI automation.
- **Tool-agnostic `SourceDossier` contract (`outspike.source_dossier.v1`)**: `dossier` exports pure, objective evidence for `1` video or `2--5` merged videos -- hard metrics (`VPH`, daily velocity, channel multiplier, duration, publish time), cleaned & deduplicated product/tool/repo links extracted from video descriptions, official chapters, full chapter-segmented transcripts, `Most Replayed` Top 3 quotes, and viewer questions/debates (plus shared links and pain points across multi-video cohorts) without locking into any specific storytelling template, agent, or video renderer.
- **Cache-first & offline-ready**: hits local SQLite cache by default; pass `--offline` for guaranteed zero-network runs, `--refresh` to bypass the 24h cache, or `--lang en|zh-CN|zh-TW|ja|ko` to localize Markdown reports and AI briefs.
- **`StoryBlueprint` & local knowledge search**: `blueprint <video-url-or-id>` outputs an act-by-act psychological intent blueprint (pre-tagged with `"platform": "youtube"`), and `atoms search` queries both `video_study_notes` and `swipe_atoms` by `--kind`, `--tag`, `--status`, and `--query`.

### Platform Support

| Capability | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| GPU Rendering (120Hz) | Metal | Direct3D 11 | Vulkan / X11 / Wayland |
| Native Titlebar & Window Controls | Immersive traffic lights | Win11 Snap Layouts + Min/Max/Close | Native window chrome |
| Encrypted Credential Storage | Machine-bound AES-256-GCM `0600` vault (zero prompts) | Windows Credential Manager (DPAPI) | Linux Secret Service (AES-256-GCM `0600` fallback) |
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
   - Click **Scout Active Pack** or press `Cmd+K` (`Ctrl+K`) to start hunting outliers.

> [!TIP]
> **Daily Free Quota Math**: Google grants **10,000 free units every day** (resetting at Midnight Pacific Time, tracked live in Outspike's DST-aware `America/Los_Angeles` ledger). Because Outspike batches `videos.list` and `channels.list` in chunks of 50 (`1 unit` per 50 items) and caches results in SQLite for 24 hours, a full 6-seed deep scan typically costs `~620 units` -- letting you run **15+ deep scans per day for $0**.

---

## Privacy & Security

- **Zero Telemetry, Zero Cloud Servers**: Outspike talks exclusively to `googleapis.com` and `youtube.com` / `i.ytimg.com` directly from your machine (or via your configured local proxy).
- **Encrypted Secret Storage & Zero-Disk Env Mode**: Your API key is never written to `settings.json`, SQLite, exports, or logs. On Windows it uses `Windows Credential Manager` (DPAPI); on Linux it uses `Linux Secret Service` (with automatic `AES-256-GCM` `0600` fallback on headless systems); on macOS it uses a machine-bound `AES-256-GCM` (`HKDF-SHA256` from `IOPlatformUUID` + local user) `0600` vault file (`~/Library/Application Support/com.outspike.app/.youtube_api_key`) so ad-hoc signed open-source builds never trigger repetitive Keychain login password prompts. Set `OUTSPIKE_YOUTUBE_API_KEY` (e.g. via `op run`) to inject the key strictly in memory without touching disk.
- **Sandbox Override**: Set `OUTSPIKE_CONFIG_DIR=/path/to/dir` to run completely isolated from your personal database, cache, and credential vault.

## Changelog & Releases

All notable changes are documented in [CHANGELOG.md](CHANGELOG.md) following [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/). Prebuilt installers and portable archives are published on [GitHub Releases](https://github.com/wuyexiong/outspike/releases).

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
