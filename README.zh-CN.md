<p align="center">
  <img src="assets/icon.png" width="128" alt="Outspike" />
</p>

<h1 align="center">Outspike</h1>
<p align="center">
  <strong>原生 120Hz GPU 加速的 YouTube 黑马雷达、对标频道追踪与法医级视频拆解工作站，使用 Rust 构建。</strong><br />
  捕获 <code>3.5x--500x+</code> 低粉黑马与 <code>24h--14d</code> 飙升趋势 &middot; BYOK 永久零月费 &middot; 100% 本地优先（桌面端 + 无头 CLI）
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
  <img alt="五语种支持" src="https://img.shields.io/badge/i18n-EN_%7C_%E7%AE%80_%7C_%E7%B9%81_%7C_%E6%97%A5_%7C_%ED%95%9C-1D4ED8?style=flat" />
  <img alt="BYOK 零月费" src="https://img.shields.io/badge/pricing-BYOK_%E9%9B%B6%E6%9C%88%E8%B4%B9-D97706?style=flat" />
  <a href="https://github.com/wuyexiong/outspike/discussions">
    <img alt="GitHub Discussions" src="https://img.shields.io/github/discussions/wuyexiong/outspike?style=flat&amp;label=%E7%A4%BE%E5%8C%BA%E8%AE%A8%E8%AE%BA&amp;color=0284C7" />
  </a>
  <a href="#开源许可">
    <img alt="License MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%2FApache--2.0-3B82F6?style=flat" />
  </a>
</div>

<div align="center">
  <a href="README.md">
    <img alt="English" src="https://img.shields.io/badge/English-lightgrey?style=flat" />
  </a>
  <a href="README.zh-CN.md">
    <img alt="简体中文" src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-2563EB?style=flat" />
  </a>
</div>

<p align="center">
  <a href="#28-秒实机演示">实机演示</a> &middot;
  <a href="#为什么选择-outspike">为什么选择</a> &middot;
  <a href="#四步创作者研究与拆解闭环">四大工作流</a> &middot;
  <a href="#无头命令行引擎outspike-cli">无头 CLI</a> &middot;
  <a href="#主题缩放与动态应用图标">主题与图标</a> &middot;
  <a href="#下载与安装">下载安装</a> &middot;
  <a href="#1-分钟免费配置-byokyoutube-data-api-v3">1 分钟配置</a> &middot;
  <a href="#社区与交流">社区交流</a> &middot;
  <a href="CHANGELOG.md">更新日志</a> &middot;
  <a href="docs/DEVELOPMENT.md">参与开发</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/workbench-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/screenshots/workbench-light.webp" />
    <img src="docs/assets/screenshots/workbench-dark.webp" width="860" alt="Outspike v0.2.0 原生 120Hz 桌面工作台：左侧 7 项意图主导航、顶部置顶赛道胶囊栏、4 列黑马爆款封面墙与多片对比及 SourceDossier 行动条" />
  </picture>
</p>

<p align="center">
  <sub>原生支持 macOS (Metal)、Windows (Direct3D 11) 与 Linux (Vulkan) 120Hz 渲染 &mdash; 随 GitHub 深色 / 浅色外观自动切换预览图。</sub>
</p>

### 28 秒实机演示

https://github.com/user-attachments/assets/79110792-90d3-4d84-b3af-385d588139b3

<p align="center">
  <sub>60fps 无剪辑原生实机录制（macOS 安装包仅 <code>8.3 MB</code> / Windows 仅 <code>8.5 MB</code>）：120Hz 爆款封面墙 &middot; VPH 热榜紧凑表 &middot; <code>180px</code> 手机验字与 15 期柱状图 &middot; <code>Most Replayed</code> 分帧热点 &middot; 一键复制 AI 拆解指令 &middot; 4 款 3D 动态图标与 48 套实时主题。</sub>
</p>

---

## 为什么选择 Outspike

> **厌倦了每月花 $29--$79 订阅卡顿的网页版爆款工具？Outspike 用纯原生 Rust 工作站把「找黑马 / 追热榜 -> 盯对标频道 -> 扒留存与分幕蓝图 -> 导出 AI 原始素材包」全部装进本地，永久 `$0/月`。**

盲目模仿百万粉大号存在严重的**粉丝滤镜偏差（Subscriber Bias）**——头部大 V 即使选题平庸、包装随意，靠粉丝基数也能拿到数十万播放。真正验证了**高需求选题 + 高点击封面标题好奇缺口 + 前 45 秒留存钩子**的信号，藏在**低粉小号（`500--50,000` 订）单条长视频飙升至自身近 15 期中位数 `3.5x--500x+` 的异常黑马**，以及发布数日内**小时增速（`VPH`）陡峭爆发的新鲜热片**之中。

- **原生 120Hz 丝滑质感。** 基于 Rust + GPUI（`Metal` / `Direct3D 11` / `Vulkan`）与有界 LRU 显存预算构建，零 Electron、零 Tokio 冗余，Windows 静态链接 CRT 免装 VC++ 运行库。
- **剔除虚假爆款噪声。** 自动过滤 `<180s` Shorts 短视频，精准拦截 Google Ads 买量投流假高播（赞播比 `<0.15%`，同时智能豁免隐藏点赞的视频）。
- **四步完整创作者闭环。** 从**双擎发现雷达**（低粉爆款 + 最新 VPH 热榜）与**双栏关注频道 / Creator Lab**，无缝进入 **`1080px` 全宽视频精拆台**、**原子元件库**与 **`outspike-cli` 无头命令行管线**。
- **BYOK 永久 `$0/月`。** 自带免费 Google Cloud YouTube Data API v3 Key（每天免费 `10,000` 点配额），配合 50 条批量合并查询（50 条详情仅耗 `1 点`）、24 小时 SQLite WAL 缓存与 `0` 配额官方 RSS 快扫，每天免费额度可深度穿透 15+ 赛道。
- **100% 本地优先与五语种瞬切。** 无云端服务器、无遥测上报、本机加密密钥库（并支持 `OUTSPIKE_YOUTUBE_API_KEY` 环境变量零落盘模式），原生内置 **English / 简体中文 / 繁體中文 / 日本語 / 한국어** 五语种界面与 AI 指令母版（`Cmd+L` / `Ctrl+L` 零刷新瞬切）。

<details>
<summary>查看 Outspike 与海外商业 SaaS / 爬虫脚本的详细对比</summary>

<br />

| 对比维度 | 海外商业网页 SaaS (`1of10` / `TubeLab` / `Viewstats Pro`) | 零散 CLI 爬虫脚本 / 浏览器插件 | **Outspike（开源原生桌面工作站 + CLI）** |
| :--- | :--- | :--- | :--- |
| **使用成本** | `$29 -- $79 / 月` 持续订阅费 | 免费，但依赖手工跑脚本与拼表 | **`$0 / 月`（BYOK 自带免费 YouTube 官方 API Key）** |
| **发现与追踪** | 单一发现网格，缺乏频道停更与信噪比治理 | 只有原始搜索列表，无基线穿透 | **物理隔离「低粉爆款」+「最新热门」VPH 紧凑榜、内置 80 种子双栏关注频道（0 配额 RSS + 停更批量清理）与 50 期 `Creator Lab`** |
| **基线纯净度** | 常被 Shorts 拉偏均值，或混入买量广告视频 | 缺乏频道近 15 期长片中位数核算 | **剔除 Shorts (`<180s`)、拦截买量假爆款（`<0.15%`）、同步核算近 15 期真实中位数倍数与相对流速倍数** |
| **拆解闭环度** | 仅停留在看卡片，验字、热评、字幕需跨工具搬运 | 只有冰冷 JSON/CSV，无法视觉验真 | **`1080px` 全宽沉浸式详情台：`180px` 手机盲测、可点击 15 期柱状图、简介清洗外链、`Most Replayed` 留存曲线 + Storyboard、`StoryBlueprint` 分幕蓝图与 4 套 AI 指令** |
| **自动化与隐私** | 搜索词与关注列表上传第三方云端 | API Key 明文散落在 `.env` 文件 | **100% 本地 SQLite (`WAL`) + 本机加密密钥库 + `outspike-cli` 与工具无关 `SourceDossier` 素材管线** |

</details>

---

## 四步创作者研究与拆解闭环

### 1. 双擎爆款发现雷达（「低粉爆款」+「最新热门」）

<p align="center">
  <img src="docs/assets/screenshots/fresh-leaderboard.webp" width="860" alt="Outspike 最新热门工作台：展示 24h 至 14d 短窗胶囊栏、扫描前配额透明预估与按小时 VPH 增速排序的 120Hz 紧凑热榜列表" />
</p>

- **双池物理隔离，按创作意图直达**：
  - **低粉爆款（Outlier Scout）**（见顶部首图）：默认在 16:9 **封面墙 Grid** 中锁定 `<= 50K` 订阅小号里单条长视频飙升 `3.5x--500x+` 的异常黑马，同步捕获连续多期高播粉比的 **STREAK** 连爆新号与 `0` 额外搜索配额顺藤摸瓜挖出的 `MINED` 同期爆款。
  - **最新热门（Fresh Breakouts）**（见上图）：专属 `24h / 5d / 7d / 14d` 短时间窗直通 YouTube API，默认以 120Hz **紧凑热榜 Table** 单屏高密度对比 15+ 条热片的 **`VPH` 小时增速**与**相对流速倍数**（对比频道近 15 期中位流速），并通过 **Top-45 高流速频道配额护栏**将单次深扫稳定控制在 `~660 点`。
- **顶部置顶赛道胶囊栏与配额透明预估**：一键在 `全部` 与置顶核心赛道间切换，扫描前实时显示缓存新鲜度与精确配额预估胶囊（24 小时缓存内复查 `0 点`），订阅上限、倍数、语种、时间窗与排序切换均在 `<1 ms` 内纯内存重算。
- **`Cmd+K` 全能直达与一键转正赛道包**：输入即时本地过滤；按 `Enter` 发起全网关键词突击扫描（优质词可点 `+ 存为赛道包` 一键固化），粘贴任意 YouTube 视频链接 / ID 直达精拆详情页，或粘贴 `@handle` 直开 Creator Lab。

<table>
  <tr>
    <td width="52%">
      <img src="docs/assets/screenshots/card-pack-builder.webp" width="440" alt="Outspike 双轨赛道包可视化编辑器：左右并排配置低粉钩子句式与热门主题种子词，支持单条开关与双模式实时配额预估" />
    </td>
    <td width="48%">
      <b>9 大内置赛道 &amp; 双轨种子词编辑器（<code>Cmd+N</code>）</b>
      <ul>
        <li>开箱内置 <b>9 大创作者赛道</b>与 8 套高信噪比一键模板（AI Agents、计算机系统、独立 App、创业实战、商业变局、影像与电影感、科普深度长片、科学健身挑战）。</li>
        <li>左右双列独立配置<b>低粉爆款钩子句式</b>（<code>order=relevance</code>）与<b>最新热门 1--3 词主题锚点</b>（<code>order=viewCount</code>）。</li>
        <li>支持单条种子词一键启用/暂停并实时联动双模式配额预估；可直接就地定制内置赛道种子并一键恢复单包出厂设置，内置 24 枚纯 Lucide 矢量图标选择器。</li>
      </ul>
    </td>
  </tr>
</table>

<details>
<summary>展开查看内置 9 大创作者赛道包与核心种子句式</summary>

<br />

| Pack ID | Lucide 图标 | 赛道包名称 | 典型适用创作者群体 | 核心爆款检索种子句式示例（节选） |
| :--- | :--- | :--- | :--- | :--- |
| `indie_saas` | `Rocket` | **独立开发与赚钱应用**<br>Indie SaaS & Apps | 独立开发者、出海工具、Micro-SaaS | `solo developer app million`, `micro saas OR ai wrapper makes month`, `built profitable app with cursor OR claude` |
| `tech_ai` | `Cpu` | **科技 AI 与开源工程**<br>Tech, AI & Coding | AI 工具实测、GitHub 开源项目、本地大模型 | `local llm ollama OR mac mini`, `github repos blowing up`, `claude OR cursor OR mcp real workflow` |
| `biz_finance` | `Briefcase` | **商业法医与财经纪录**<br>Business & Forensics | 商业欺诈与垄断拆解、行业经济、公司兴衰纪录 | `billion dollar fraud OR scam`, `insane economics of how makes money`, `quietly owns billion company` |
| `english_lang` | `Languages` | **英语学习与语言习得**<br>English & Languages | 口语流利度训练、影子跟读、多语种可理解输入 | `how i learned a language fluent months`, `how to actually become fluent in english` |
| `travel_vlog` | `Compass` | **旅行探索与旅拍攻略**<br>Travel & Cinematic | 电影感独行旅拍、卧铺火车穿越、海外生活成本 | `solo travel cinematic vlog`, `most dangerous OR underrated country visited`, `overnight train OR sleeper train travel` |
| `cycling_gear` | `Bike` | **骑行摩旅与户外装备**<br>Cycling & Outdoors | 公路车/砾石车、摩旅露营、轻量化徒步装备 | `gravel bike setup honest review`, `bikepacking OR motorcycle camping gear setup`, `camping gear i wish i bought sooner` |
| `pets_animals` | `PawPrint` | **宠物科普与萌宠生活**<br>Pets & Animals | 养宠避坑真相、猫狗行为学、无过滤生态缸 | `before you get a dog OR cat honest`, `no filter aquarium OR ecosystem tank`, `things cat owners do wrong` |
| `gaming_dev` | `Gamepad2` | **游戏深度解析与独游**<br>Gaming & Indie Dev | 游戏设计深度评论、Steam 营收复盘、独游开发日志 | `months of solo game dev in minutes`, `indie game steam revenue OR wishlists`, `the genius game design of` |
| `productivity` | `Layers` | **效率系统与极简自律**<br>Productivity & Life | 笔记工作流（Obsidian/Notion/Apple Notes）、习惯养成 | `obsidian OR notion setup changed my life`, `apple notes OR notion workflow setup`, `note taking system that actually works` |

</details>

---

### 2. 双栏主从关注频道工作台 & Creator Lab 作者基因拆解

<p align="center">
  <img src="docs/assets/screenshots/watchlist-split-roster.webp" width="860" alt="Outspike 关注频道双栏主从名录工作台：30px 分组胶囊轨、28px 筛选分段轨、左侧 120Hz 虚拟滚动频道名录与停更健康诊断、右侧作者新片视频流" />
</p>

- **双栏主从名录工作台**：专为追踪 200--500+ 对标频道打造——顶栏采用标准化 `30px` 横向分组胶囊轨 + `28px` 时间窗/时长/排序分段轨；下方左栏为可折叠持久化的 120Hz 虚拟滚动频道名录（支持即时搜索与 5 种排序），右栏为自适应视频流。**单击左栏任意频道即可在右栏单独聚焦该作者的新片流**。
- **内置 80 精选频道种子库 & `0` 配额 RSS 今日快扫**：一键导入经人工核验的 **5 大垂直分组 / 80 个高信噪比创作者频道**（`AI & Agents`、`CS & Systems`、`Indie App & SaaS`、`Startups & Founders`、`Business & Tech Forensics`），支持 TXT / JSON 清单导入导出；日常巡检走官方 Atom **RSS 快扫**（`0` 搜索配额 + 批量详情 50 条仅 `1 点`），深度补全可走 **深度强刷**（单频道 50 期仅 `1 点`）。
- **`0` 配额停更健康诊断与原子批量清理**：基于本地缓存客观识别 `停更 (>90天)`、`Shorts 占比 >=60%` 与 `低有机互动` 频道（拒绝 0--100 黑盒打分），支持一键勾选 `>90天 / >180天 / +低信噪` 批量剔除，长期省下深度刷新配额。

<p align="center">
  <img src="docs/assets/screenshots/creator-lab-dna.webp" width="860" alt="Outspike Creator Lab 作者实验室：展示近 50 期长片 Top 20% vs Bottom 20% 控制变量对照、固定栏目聚类与我的频道对标" />
</p>

- **Creator Lab 作者实验室（50 期基因拆解 &「我的频道」对标）**：点击任意频道行的 `Lab` 按钮或在 `Cmd+K` 粘贴 `@handle`（仅耗 `3 点` 配额），穿透该作者近 50 期长片——量化对比 `Top 20% vs Bottom 20%` 甜点时长、更新间隔与标题特征，聚类高倍常青栏目公式，浏览近 20 期封面视觉墙，并与绑定的**「我的频道」**同屏对照差距。

---

### 3. 全宽沉浸式视频详情台 & `180px` 封面盲测沙盒

<p align="center">
  <img src="docs/assets/screenshots/detail-studio-math.webp" width="860" alt="Outspike 全宽独立视频详情台：双栏 Hero 验真舞台、180px 手机封面微缩验字开关、带自定义标签的复盘笔记与可点击近 15 期播放量基线柱状图" />
</p>

- **`1080px` 全宽沉浸式精拆台与无损秒回**：点击任意视频即进入无干扰全宽四标签工作台（`Cmd+I`）；按 `Esc` 或 `Cmd+[`（`Ctrl+[`）秒回原列表且 **100% 保留滚动位置、筛选条件与勾选对比状态**，支持 `J` / `K` 切换上下条与数字键 `1--4` 瞬切标签页。
- **Hero `180px` 手机验字、复盘 `#标签` 与简介清洗外链库**：一键在 `Full HD` 与真实 `180x101` 手机信息流尺寸间切换验看封面大字；记录 `待拆解 / 可改编 / 已制作` 状态、多行心得与 `#标签`（自动同步至收藏库检索并注入 AI 指令）；点击近 15 期基线柱状图任意历史柱位即可直拆兄弟视频；自动剥离 UTM 参数并去重提炼简介中的 GitHub 代码库、产品工具与参考外链。
- **`180px` 信息流封面 × 标题盲测沙盒（Feed Shadow-Boxing）**：在发现网格筛选栏点击**「盲测草稿」**，载入本地 PNG/JPG/WebP 封面草图与 1--2 个候选标题，一键随机洗牌混排进同赛道真实爆款网格，支持 `180px` 小图缩放、「盲测伪装」隐藏草稿标记及一键明暗主题对照。

<p align="center">
  <img src="docs/assets/screenshots/detail-studio-blueprint.webp" width="860" alt="Outspike 视频详情台留存与逐字稿标签页：40 槽 Most Replayed 留存曲线、Top 3 波峰原话卡片与 ?t= 秒级跳转、语速参考面板与 StoryBlueprint 分幕蓝图" />
</p>

- **`Most Replayed` 留存曲线、Storyboard 帧预览与 `StoryBlueprint` 分幕蓝图**：通过 40 槽交互式 `Most Replayed` 留存热力条定位完播波峰，联动本地懒裁切 Storyboard 画面帧、Top 3 波峰原话卡片、中立语速/论据密度参考（`WPM`），以及左栏 **`StoryBlueprint` 多幕心理意图蓝图** + 右栏高亮隔离的 `00:00 - 00:45` 黄金开场钩子逐字稿，全链路支持 `?t=MM:SS` 秒级跳原片与单句 `+ 剪藏`。
- **SQLite 离线缓存 Top 20 热评 & 五语种双栏 AI 指令台**：按需 `1 点` 配额拉取观众高赞热评（二次查看 `0` 配额）并提炼痛点追问、争议与时间戳热点；一键复制或导出 4 套五语种 AI 拆解指令（全量法医拆解、封面标题点击率缺口、前 45 秒留存钩子反推、跨赛道本土化改编）、`StoryBlueprint`（`.md`）与 `SourceDossier`（`.md` / `.json`）。

---

### 4. 原子爆款元件库、多片横评 & 跨源原始素材档案

<p align="center">
  <img src="docs/assets/screenshots/swipe-library.webp" width="860" alt="Outspike 原子级爆款元件库：按开场钩子、标题母版、带缩略图的封面视觉骨架与高留存波峰片段分类沉淀并支持标签检索与导出" />
</p>

- **原子级爆款元件库（Atomic Swipe Library）**：拆片过程中随时把**黄金开场钩子**、**标题填空母版**、**封面视觉骨架**（附本地封面缩略图）与**高留存波峰片段**剪藏入库；支持按分类、`#标签` 或关键词秒搜，一键 `0` 配额跳回原片，并单向导出干净的 `.md` / `.json`。
- **多片横向对比简报 & 工具无关 `SourceDossier`（勾选 `2--5` 条 · `0` 额外配额）**：在任意封面墙或紧凑榜勾选 `2--5` 条视频（见顶部首图），浮现底部对比行动条——支持将所属频道自动去重批量归入关注分组，一键生成横向对比简报或 **AI 差异化定题指令**，或导出纯客观**跨源原始素材档案（`outspike.source_dossier.v1`）**，聚合对比指标、简介共享产品/代码库外链、共同观众痛点、留存波峰原话与分章完整逐字稿。
- **一键干净表格导出**：随时按 `Cmd+E` / `Ctrl+E` 导出 Windows Excel 零乱码 UTF-8 BOM CSV，或 `Cmd+Shift+E` / `Ctrl+Shift+E` 导出 UTF-8 JSON 至下载目录。

---

## 无头命令行引擎（`outspike-cli`）

Outspike 同时提供一个**零 GPUI、零 Tokio 的独立无头 CLI 工具**（`crates/outspike-cli`），与桌面端共享同一份本地 SQLite WAL 数据库（支持 `OUTSPIKE_CONFIG_DIR` 隔离）、`settings.json` 代理配置与本机加密 API Key 密钥库。`stdout` 仅输出干净 JSON 或 Markdown（诊断与错误走 `stderr` 并返回确定性 `ExitCode`），可直接接入自动化脚本、编辑器、AI Agent 或下游视频制作管线：

```bash
# 1. 发现层：分组关注频道热榜（0 配额 RSS 快扫 / 离线缓存）与赛道包/关键词扫描
cargo run -p outspike-cli -- watchlist hot --days 1 --group "AI & Agents" --duration long --sort vph --rss-fast --md
cargo run -p outspike-cli -- watchlist hot --days 7 --duration short --sort vel_mult --offline --json
cargo run -p outspike-cli -- scan tech_ai --days 7 --mode fresh --include-long --json
cargo run -p outspike-cli -- scan "indie saas pricing" --days 30 --mode outlier --md

# 2. 工具无关原始素材档案（支持单片或 2--5 条跨源合并事实包，MD / JSON）
cargo run -p outspike-cli -- dossier "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- dossier VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --json

# 3. 法医精拆、Creator Lab 作者档案、多片对比、StoryBlueprint 与本地元件库检索
cargo run -p outspike-cli -- inspect "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- channel @handle --json
cargo run -p outspike-cli -- compare VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --prompt --niche "独立开发"
cargo run -p outspike-cli -- blueprint VIDEO_ID --json
cargo run -p outspike-cli -- atoms search --status adaptable --tag solo-founder --md
```

- **本地缓存优先与离线模式**：默认优先命中 SQLite 缓存；支持 `--offline`（严格零联网）、`--refresh`（强制穿透刷新 24h 缓存）与 `--lang en|zh-CN|zh-TW|ja|ko`（五语种 Markdown 报告与 AI 简报输出）。
- **工具无关 `SourceDossier` 契约（`outspike.source_dossier.v1`）**：纯客观输出硬指标、简介清洗外链、官方章节、分章逐字稿、`Most Replayed` Top 3 波峰原话与评论区争议痛点，不锁死任何特定叙事模板或渲染工具。

---

## 主题、缩放与动态应用图标

<table>
  <tr>
    <td width="50%">
      <img src="docs/assets/screenshots/card-appearance-studio.webp" width="430" alt="Outspike 双页偏好设置外观与图标工作台，展示浅色深色跟随系统微缩预览、4 款 macOS 3D 应用图标、圆角档位与界面缩放" />
    </td>
    <td width="50%">
      <img src="docs/assets/screenshots/card-theme-picker.webp" width="430" alt="Outspike 偏好设置中支持实时搜索与分类筛选的 48 款内置主题 4 列色卡网格" />
    </td>
  </tr>
</table>

- **48+ 无绿内置主题 & 用户 `themes/*.json` 扩展**：内置 **5 套 Outspike 官方无绿双模品牌主题**（Cobalt / Amber Ice / Indigo / Flame / Monochrome）、**OpenLogi 明暗双模**及 **21 套精选上游主题包**（Catppuccin、Tokyo Night、Gruvbox、Flexoki、Ayu、Everforest、Solarized、macOS Classic 等），配备 WCAG 对比度自愈校准，并支持将自定义主题 JSON 放入 `<ConfigDir>/themes/` 自动加载。
- **全量实时预览、全局缩放与原子回滚**：支持浅色 / 深色 / 跟随系统（macOS 原生同步 `NSAppearance`）、圆角档位（`0px / 6px / 12px`）、`90%--125%` 四档界面字号与密度缩放，以及 **4 款 3D macOS 动态应用图标**（点击 1 帧预览 Dock 图标，取消或按 `Esc` 原子级无损回滚）。

<div align="center">
  <table>
    <tr>
      <td align="center" width="25%">
        <img src="assets/icons/previews/amber_ice.png" width="68" alt="琥珀冰晶应用图标" /><br />
        <sub><b>Amber Ice 琥珀冰晶</b>（默认）</sub>
      </td>
      <td align="center" width="25%">
        <img src="assets/icons/previews/obsidian.png" width="68" alt="暗黑曜石应用图标" /><br />
        <sub><b>Obsidian 暗黑曜石</b></sub>
      </td>
      <td align="center" width="25%">
        <img src="assets/icons/previews/quartz.png" width="68" alt="银白石英应用图标" /><br />
        <sub><b>Quartz 银白石英</b></sub>
      </td>
      <td align="center" width="25%">
        <img src="assets/icons/previews/prism.png" width="68" alt="赛博棱镜应用图标" /><br />
        <sub><b>Cyber Prism 赛博棱镜</b></sub>
      </td>
    </tr>
  </table>
</div>

<p align="center">
  <img src="docs/assets/screenshots/theme-gallery.webp" width="860" alt="Outspike v0.2.0 多主题实机工作台 2x2 展示：Outspike Cobalt Dark、Outspike Cobalt Light、Outspike Indigo Dark 与 Tokyo Night" />
</p>
<p align="center">
  <sub>2x2 多主题实机工作台：<b>Outspike Cobalt Dark</b> &middot; <b>Outspike Cobalt Light</b> &middot; <b>Outspike Indigo Dark</b> &middot; <b>Tokyo Night</b></sub>
</p>

<details>
<summary>展开查看全局快捷键速查表（macOS / Windows &amp; Linux）</summary>

<br />

| 快捷键 (macOS / Win & Linux) | 功能说明 |
| :--- | :--- |
| `Cmd+K` / `Ctrl+K` | 聚焦顶栏快速搜索框（输入即时本地过滤；按 `Enter` 发起关键词突击扫描并支持 `+ 存为赛道包`，粘贴视频链接 / ID 直达拆解，或粘贴 `@handle` / `UC...` 直达 Creator Lab） |
| `Cmd+N` / `Ctrl+N` | 打开双轨赛道包可视化编辑器 |
| `Cmd+R` / `Ctrl+R` | 强制刷新当前赛道包、关注频道列表、Creator Lab 近 50 期档案或突击关键词 |
| `Cmd+E` / `Ctrl+E` | 一键导出当前筛选结果为 Windows Excel 友好 UTF-8 BOM CSV 至下载目录 |
| `Cmd+Shift+E` / `Ctrl+Shift+E` | 一键导出当前筛选结果为 UTF-8 JSON 至下载目录 |
| `Cmd+,` / `Ctrl+,` | 打开双页偏好设置工作台（通用与网络 + 外观与图标，支持全量实时预览与取消一键回滚） |
| `Cmd+B` / `Ctrl+B` | 折叠 / 展开左侧主导航栏 |
| `Cmd+I` / `Ctrl+I` | 打开 / 关闭当前选中视频的全宽沉浸式独立详情台 |
| `Esc` 或 `Cmd+[` / `Ctrl+[` | 从独立视频详情台无损返回原列表（100% 保留滚动位置、筛选与勾选对比状态） |
| `1` / `2` / `3` / `4` | 详情台非输入框焦点下瞬切 4 个宽幅标签页（`异常数据与简介外链` / `高赞热评矿脉` / `留存蓝图与逐字稿` / `AI 拆解指令工作台`） |
| `J` / `K` | 在独立视频详情台内切换当前批次 `下一条` / `上一条` 视频 |
| `Cmd+L` / `Ctrl+L` | 在最近使用的两种界面与 Prompt 语言（`English / 简体中文 / 繁體中文 / 日本語 / 한국어`）之间零刷新瞬切 |
| `Cmd+Shift+L` / `Ctrl+Shift+L` | 一键反转当前生效的深色 / 浅色外观主题 |

</details>

### 跨平台支持矩阵

| 能力 | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| GPU 120Hz 渲染引擎 | Metal | Direct3D 11 | Vulkan / X11 / Wayland |
| 原生标题栏与窗口控制 | 沉浸式交通灯标题栏 | Win11 Snap Layouts + 最小化/最大化/关闭 | 原生窗口框架 |
| 加密密钥存储 | 本机绑定 AES-256-GCM `0600` 加密文件（零弹窗） | Windows 凭据管理器（DPAPI） | Linux Secret Service（无头自动回退 AES-256-GCM `0600`） |
| 系统手动代理自动跟随 | `scutil --proxy` + 环境变量 | WinINET 注册表 + 环境变量 | 环境变量 |
| 高分屏与小屏笔记本适配 | 原生 Retina | `PerMonitorV2`（最小 `1120x640`） | X11 / Wayland HiDPI |
| 主题与外观定制 | 48+ 主题、原生 `NSAppearance` 同步、4 款 Dock/访达动态图标 | 48+ 主题、深浅/跟随系统、`90%--125%` 缩放 | 48+ 主题、深浅/跟随系统、`90%--125%` 缩放 |
| JSON / Excel BOM CSV / Dossier 导出 | 支持 | 支持 | 支持 |
| 发布安装包 | `.dmg` (`arm64`, `x64`) | `Setup.exe`、绿色便携 `.zip`（静态 CRT） | `.deb`、`.tar.gz` (`x86_64`) |

---

## 下载与安装

| 平台 | 最低系统要求 | 架构支持 |
| :--- | :--- | :--- |
| macOS | macOS 12.0 及以上 | Apple Silicon (`arm64`)、Intel (`x86_64`) |
| Windows | Windows 10 (1903+) / Windows 11 | `x86_64`（静态 CRT，免装 VC++ 运行库） |
| Linux | Ubuntu 22.04+ / Debian 系发行版 | `x86_64` |

所有平台预编译安装包及 `.sha256` 校验文件均发布于 [GitHub Releases](https://github.com/wuyexiong/outspike/releases/latest)。如需从源码编译或本地打包，请参阅开发者文档 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)。

### macOS

<p>
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-aarch64-apple-darwin.dmg">
    <img src="docs/assets/buttons/download-macos-arm64.svg" width="260" alt="下载 macOS Apple Silicon (.dmg)" />
  </a>
  &nbsp;
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-x86_64-apple-darwin.dmg">
    <img src="docs/assets/buttons/download-macos-x64.svg" width="260" alt="下载 macOS Intel x86_64 (.dmg)" />
  </a>
</p>

> [!NOTE]
> **macOS 首次打开提示（Gatekeeper）**：开源预编译 `.dmg` 目前采用本地 ad-hoc 签名，尚未付费接入 Apple 公证。将 `Outspike.app` 拖入 `/Applications` 后，若系统提示「已损坏，无法打开」或「无法验证开发者」，在终端执行一次以下命令移除下载隔离标记即可：
> ```bash
> xattr -cr /Applications/Outspike.app
> ```

### Windows

<p>
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-x86_64-pc-windows-msvc-Setup.exe">
    <img src="docs/assets/buttons/download-windows-setup.svg" width="260" alt="下载 Windows 安装版 (Setup.exe)" />
  </a>
  &nbsp;
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/Outspike-x86_64-pc-windows-msvc.zip">
    <img src="docs/assets/buttons/download-windows-zip.svg" width="260" alt="下载 Windows 绿色便携版 (.zip)" />
  </a>
</p>

> [!NOTE]
> **Windows 首次运行提示（SmartScreen）**：由于开源安装包未购买商业 EV 代码签名证书，首次运行可能弹出 Windows Defender SmartScreen 拦截提示。点击 **更多信息 -> 仍要运行** 即可（也可配合同目录 `.sha256` 校验文件核验完整性或自行从源码编译）。

### Linux

<p>
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/outspike-linux-x86_64.deb">
    <img src="docs/assets/buttons/download-linux-deb.svg" width="260" alt="下载 Linux Debian/Ubuntu (.deb)" />
  </a>
  &nbsp;
  <a href="https://github.com/wuyexiong/outspike/releases/latest/download/outspike-linux-x86_64.tar.gz">
    <img src="docs/assets/buttons/download-linux-tar.svg" width="260" alt="下载 Linux 便携归档 (.tar.gz)" />
  </a>
</p>

---

## 1 分钟免费配置 BYOK（YouTube Data API v3）

Outspike **没有任何中转收费服务器**，只需一次性填入你免费申请的官方 API Key：

1. 打开 [Google Cloud Console](https://console.cloud.google.com/)，新建或选择一个项目。
2. 进入 **APIs & Services -> Library**，搜索 **YouTube Data API v3** 并点击 **Enable**。
3. 进入 **APIs & Services -> Credentials**，点击 **Create Credentials -> API key**，复制生成的密钥（`AIzaSy...`）。*（建议在 API restrictions 中仅限定允许 YouTube Data API v3。）*
4. 启动 **Outspike**，按 `Cmd+,`（Windows/Linux 按 `Ctrl+,`）打开偏好设置：
   - 粘贴 API Key（全程加密存储，绝不明文写入配置文件或日志；极客用户亦可通过终端环境变量 `OUTSPIKE_YOUTUBE_API_KEY` 或 1Password CLI `op run` 实现纯内存零落盘注入）。
   - 按需配置代理模式：填写显式 HTTP/SOCKS5 代理（如 `http://127.0.0.1:7897`）、**留空保存**以自动跟随系统手动代理（不含 PAC 脚本），或填入 `none` 强制直连（`yt-dlp` 同步直连），点击 **Test Ping** 验证连通性。
   - 在顶部赛道胶囊栏选择任一赛道点击右侧**主扫描按钮**，或在「关注频道」一键导入**内置 80 个精选种子频道**体验 `0` 配额 RSS 巡检，亦可用 `Cmd+K`（`Ctrl+K`）直接输入任意关键词、YouTube 视频链接或 `@handle`。

> [!TIP]
> **每日免费配额账本**：Google 官方每天免费赠送 **10,000 点配额**（美西太平洋时间午夜重置，顶栏内置精准感知夏令时的 `America/Los_Angeles` 实时配额表）。依靠 50 条批量合并查询（50 个视频详情仅耗 `1 点`）、24 小时 SQLite 缓存以及关注频道 `0` 配额 RSS 快扫，**每天 10,000 点免费额度足以深度穿透 15 个以上赛道并完成日常对标频道追踪**。

---

## 隐私与安全

- **零遥测、零云端**：Outspike 仅直接（或经由你配置的本地代理）连接 `googleapis.com` 与 `youtube.com` / `i.ytimg.com`（及按需查询社区 `sponsor.ajay.app` 赞助段落），无任何第三方中转服务器与行为上报。
- **加密密钥存储与零落盘环境变量模式**：API Key 绝不写入 `settings.json`、SQLite、导出文件或日志。Windows 使用 `Windows 凭据管理器`（DPAPI）；Linux 使用 `Secret Service`（无桌面密钥环时自动回退至 `AES-256-GCM` `0600` 加密文件）；macOS 采用绑定本机硬件 `IOPlatformUUID` 与当前用户的 `AES-256-GCM`（`HKDF-SHA256`）`0600` 加密文件（`~/Library/Application Support/com.outspike.app/.youtube_api_key`），彻底杜绝开源 ad-hoc 签名在 macOS 启动或升级时反复弹出钥匙串密码框。设置环境变量 `OUTSPIKE_YOUTUBE_API_KEY` 即可纯内存注入密钥、硬盘零落盘。
- **独立沙箱目录**：设置环境变量 `OUTSPIKE_CONFIG_DIR=/path/to/dir` 即可与个人数据库、缓存和凭据库完全隔离运行（目录明细见 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)）。

## 社区与交流

Outspike 面向 YouTube 创作者、内容研究者与独立开发者开源共建，欢迎通过以下入口参与讨论：

- **使用答疑与配置求助**：关于免费 BYOK API 申请、代理配置或拆解工作流的问题，欢迎前往 [GitHub Discussions (Q&A)](https://github.com/wuyexiong/outspike/discussions/categories/q-a)。
- **分享赛道包、频道池与主题**：欢迎在 [Show & Tell](https://github.com/wuyexiong/outspike/discussions/categories/show-and-tell) 分享你的垂直赛道种子词、关注频道清单或 `themes/*.json` 配色，或在 [Ideas](https://github.com/wuyexiong/outspike/discussions/categories/ideas) 提交功能建议。
- **问题反馈**：可复现的 Bug 或跨平台兼容问题请提交至 [GitHub Issues](https://github.com/wuyexiong/outspike/issues)。
- **创作者交流群（微信 / QQ / Discord）**：随着社区规模增长，官方实时交流群入口将直接补充在此处；欢迎订阅 [Announcements](https://github.com/wuyexiong/outspike/discussions/categories/announcements) 第一时间获取通知。

> [!TIP]
> **觉得 Outspike 顺手？** 如果它帮你省下了每月 `$29--$79` 的 YouTube 选题分析订阅费，欢迎顺手点一个 **Star**、点击 **Watch -> Custom -> Releases** 订阅新版本发布，或分享给同在做视频与出海创作的朋友。

## 更新日志与版本发布

所有面向用户的版本演进均遵循 [Keep a Changelog 1.1.0](https://keepachangelog.com/zh-CN/1.1.0/) 与 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/) 规范记录于 [CHANGELOG.md](CHANGELOG.md)，各平台预编译安装包发布于 [GitHub Releases](https://github.com/wuyexiong/outspike/releases)。

> [!NOTE]
> **持续演进提示**：Outspike 仍在高频迭代中，部分默认配置与交互可能继续优化。欢迎 **Star** 仓库或 **Watch** Release 动态，第一时间获取新版本。

## 参与开发

环境准备、三端本地构建、无头测试、发版与打包流程请查阅 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)；项目架构边界与 AI 协作契约请查阅 [AGENTS.md](AGENTS.md)。

## 致谢

- [gpui-kit](https://github.com/longbridge/gpui-kit) 与 [GPUI](https://www.gpui.rs/) 提供高性能 Rust 原生 120Hz GPU 渲染内核与桌面组件体系。
- [Zedis](https://github.com/vicanso/zedis) 与 [OpenLogi](https://github.com/AprilNEA/OpenLogi) 在 Rust + GPUI 桌面架构、工作区防闪退 Lint 护栏、主题工作台设计与打包发布方面带来的开源启发。
- [Lucide](https://lucide.dev/) 提供支撑 Outspike Zero-Emoji 极简界面的纯线性矢量图标集。

## 开源许可

本项目采用双许可证授权，你可任选其一使用：

- Apache License, Version 2.0（详见 [LICENSE-APACHE](LICENSE-APACHE)）
- MIT License（详见 [LICENSE-MIT](LICENSE-MIT)）

---

**本项目与 YouTube 及 Google LLC 无任何隶属或合作关系。** "YouTube" 与 "YouTube Data API" 均为 Google LLC 的注册商标。
