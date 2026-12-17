<div align="center">
  <img src="assets/icon.png" width="104" height="104" alt="Outspike Icon" />
  <h1>Outspike</h1>
  <p><strong>原生 GPU 硬件加速（Metal / Direct3D 11 120Hz）的 YouTube 低粉黑马爆款雷达与法医级拆解工作站</strong></p>
  <p>基于 <code>Rust 1.100</code> + <code>GPUI Kit 1.0</code> 构建 · BYOK 零月费 · 100% 本地隐私优先</p>
  <p>
    <a href="./README.md">English</a> · <strong>简体中文</strong>
  </p>
  <p>
    <img src="https://img.shields.io/badge/Rust-1.100.0-0D1117?style=flat-square&logo=rust" alt="Rust 1.100.0" />
    <img src="https://img.shields.io/badge/Platforms-macOS_%7C_Windows_%7C_Linux-0EA5E9?style=flat-square" alt="macOS | Windows | Linux" />
    <img src="https://img.shields.io/badge/UI-GPUI_Kit_1.0_(120Hz_GPU)-06B6D4?style=flat-square" alt="GPUI Kit 1.0" />
    <img src="https://img.shields.io/badge/Pricing-BYOK_零月费-10B981?style=flat-square" alt="BYOK 零月费" />
    <img src="https://img.shields.io/badge/License-MIT_%2F_Apache--2.0-3B82F6?style=flat-square" alt="License MIT OR Apache-2.0" />
  </p>
</div>

---

## 为什么需要 Outspike？

在 YouTube 推荐算法下，盲目模仿百万粉大 V 存在严重的**粉丝滤镜偏差（Subscriber Bias）**——头部大号即便选题平庸、封面随意，依靠粉丝基数也能轻松获得数十万播放。

真正用真金白银验证了 **【高需求选题 + 高点击封面标题好奇缺口 + 前 45 秒高留存钩子】** 的，是**订阅量极低（如 500 ～ 30,000 订）、但单条长视频播放量飙升至该频道平时近 15 期中位数 5x ～ 500x 的异常黑马爆款（Outliers）**。

| 对比维度 | 海外商业网页 SaaS (`1of10` / `TubeLab` / `Viewstats Pro`) | 零散 CLI 爬虫脚本 / 简易浏览器插件 | **Outspike（开源原生桌面工作站）** |
| :--- | :--- | :--- | :--- |
| **使用成本** | `$29 ～ $79 / 月` 持续订阅费 | 免费，但依赖手工跑脚本与拼表 | **$0 / 月（BYOK 自带免费 YouTube 官方 API Key）** |
| **基线纯净度** | 常被 Shorts 短视频拉偏均值，或混入买量广告视频 | 缺乏频道历史作品穿透与中位数基线核算 | **自动剔除 Shorts (`<180s`)、精准拦截买量投流假爆款（赞播比 `<0.15%`）、穿透核算近 15 期真实长片中位数** |
| **拆解闭环度** | 仅停留在“看卡片”，封面验字、热评、字幕需跨工具搬运 | 只有冰冷 JSON/CSV，无法直观验看封面层级 | **内置四合一法医拆解台：15 期对比柱状图、`180px` 手机信息流微缩验字、Top 20 高赞热评、`00:00-00:45` 黄金钩子逐字稿、4 套 AI 拆解指令一键复制** |
| **性能与质感** | 百张高清封面滚动掉帧、网页内存占用高 | 无图形界面 | **Rust + GPUI 原生 Metal / Direct3D 11 / Vulkan 120Hz 虚拟化网格（零 Electron / 零 Tokio 冗余，Windows 静态链接 CRT 开箱即用）** |
| **数据与隐私** | 搜索词与关注列表上传第三方云端服务器 | API Key 明文散落在 `.env` 文件 | **100% 本地 SQLite (`WAL`) 存储 + 系统原生凭据库加密（macOS 钥匙串 / Windows 凭据管理器 / Linux 密钥环）+ 零遥测上报** |

---

## 核心特性

### 1. 四步省配额黑马漏斗与双轨评分引擎
- **短视频与买量假爆款双重守卫**：自动剔除 `< 180 秒` 的 Shorts 短视频；自动识破并拦截 Google Ads 买量投流刷出的虚假高播视频（`点赞 / 播放 < 0.15%`，同时智能豁免作者主动隐藏点赞数的正常视频）。
- **真实长视频中位数穿透**：对初筛命中的低粉频道，批量拉取其近期 15 条上传记录，剔除短视频干扰后计算**真实长视频平时播放中位数**。
- **双轨黑马捕获（Outlier Spike + Streak Winner）**：既能抓出单条爆发 `3.5x ～ 500x+` 的单点异常王炸，也不会漏掉刚起号就连爆 4 期以上、中位数已被拉高但**播粉比（Views / Subs）极高**的连爆黑马新号（`STREAK`）。
- **0 额外搜索配额顺藤摸瓜（Deep-Mining）**：在第四步核验黑马小号近 15 期作品列表时，顺带将该频道同期其他未被关键词直接搜到的隐藏王炸一并收入雷达库（标注 `MINED`）。
- **24 小时 SQLite WAL 本地缓存**：同一赛道 24 小时内切换订阅上限、均值倍数、发布时间窗口、同频道限流或排序方式均为纯内存 `< 1ms` 重算，**0 API 配额消耗**。

### 2. 三栏式 120Hz 原生工作台与一键导出
- **左侧导航栏（Discover + Niche Packs）**：集中管理全部命中黑马、已收藏样板库（`Saved Bookmarks`）、追踪中的黑马小号（`Channel Watchlist`）、9 大内置全品类赛道包与无限自定义赛道包。
- **中栏虚拟化高清封面墙**：经由本地代理并发原子缓存高清缩略图，支持订阅上限、均值倍数、检索语种、时间窗口、同频道最多展示 1～2 条（防单一连爆号霸屏）、内容形态（案例拆解 / 个人 Vlog）及 7 种维度实时排序，并支持**一键导出 UTF-8 `JSON` 或自带 UTF-8 BOM 的 `CSV` 文件至系统下载目录（`~/Downloads` / `%USERPROFILE%\Downloads`，Windows Excel 双击直开中文零乱码）**。
- **顶栏全局突击检索（`Cmd+K` / `Ctrl+K`）**：输入时毫秒级过滤当前标题与频道；按 `Enter` 即刻解锁全领域限制，按任意灵感关键词突击扫描全网低粉黑马。
- **中英双语、深浅色主题与原生跨平台桌面体验**：顶栏一键瞬切 `EN / 简体中文`（`Cmd+L` / `Ctrl+L`）与深色黑曜石 / 浅色陶瓷主题；Windows 10/11 原生提供 `Min/Max/Restore/Close` 控制三键、Win11 Snap Layouts 分屏、`PerMonitorV2` 高分屏（最小尺寸 `1120x640` 适配 1080p@150% 笔记本）、无黑框 GUI 启动、静默 `yt-dlp` 兜底及偏好设置内一键打开日志目录。

### 3. 右栏四合一法医拆解工作台（Teardown Inspector）
1. **异常图谱（`Math`）**：采用 `gpui-kit` 原生绘制该频道近 15 期长视频播放量对比柱状图（高亮当前异常爆款），并内置 **`高清原图 / 180px 缩略验字`** 一键切换舞台——真实还原手机信息流微缩尺寸，一眼检验封面大字是否清晰可读。
2. **高赞热评（`Hot 20`）**：按需仅耗 `1 点` 配额拉取观众高赞评论 Top 20，快速定位观众被哪一秒钩住、产生了什么情绪共鸣以及评论区还有哪些未满足的痛点（下一期选题金矿）。
3. **时间轴逐字稿（`Script`）**：**0 API 配额**提取视频时间轴字幕，自动切分并高亮 **`00:00 - 00:45 OPENING HOOK ZONE（黄金开场留存钩子区）`**，支持关键词检索、一键复制纯文本逐字稿及本地 `yt-dlp` 自动兜底。
4. **AI 法医指令（`Prompt Studio`）**：无需在客户端内绑定任何大模型计费接口，内置 **4 套中英双语专业拆解视角**，输入你的目标改编赛道即可实时预览并一键复制完整 Markdown 上下文（含爆款硬指标、频道基线、热评摘要与开场钩子逐字稿），无缝粘贴至 Claude、ChatGPT、Gemini、Cursor 或 Antigravity：
   - *全维爆款基因法医解剖（Full Forensic Outlier Teardown）*
   - *封面 x 标题 CTR 好奇缺口诊断（Cover x Title CTR Gap Diagnosis）*
   - *前 45 秒黄金留存钩子逐句逆向（First 45s Retention Hook Reverse）*
   - *跨赛道借骨还魂改编蓝图（Cross-Niche Structural Adaptation）*

### 4. 自定义赛道包可视化编辑器（`Cmd+N` / `Ctrl+N`）
- 点击左栏 `精选赛道包` 旁的 `+ 新建`（或按 `Cmd+N` / `Ctrl+N`，或点击已有自定义包右侧编辑图标 / 右键菜单），即可打开可视化编辑器。
- 内置 **24 枚精选纯 Lucide 线性矢量图标网格选择器**（全工程严格执行 **Zero-Emoji 规范**，杜绝跨平台字体基线错位与廉价网页玩具感）。
- 支持配置英文/中文名称、多行种子搜索句式（每行一条）、默认目标语种（`EN / ZH / JA / ES / KO / 全球不限`）与默认订阅上限（`<= 5K` 至 `<= 100K`），自动持久化至本地 SQLite 并支持随时删除自定义包或一键重置 9 大内置赛道包。

---

## 内置 9 大全品类创作者赛道包

不仅服务独立开发者与科技博主，Outspike 原生覆盖语言学习、旅行摄影、骑行户外、萌宠科普、独立游戏与效率生活等主流创作者生态：

| Pack ID | Lucide 图标 | 赛道包名称 | 典型适用创作者群体 | 核心爆款检索种子句式示例（节选） |
| :--- | :--- | :--- | :--- | :--- |
| `indie_saas` | `Rocket` | **独立开发与赚钱应用**<br>Indie SaaS & Apps | 独立开发者、出海工具、Micro-SaaS | `how this simple app makes month`, `boring app makes month`, `solo developer app million` |
| `tech_ai` | `Cpu` | **科技 AI 与开源工程**<br>Tech, AI & Coding | AI 工具实测、GitHub 开源项目、编程趋势 | `why developers are switching to`, `github repos blowing up`, `open source makes millions` |
| `biz_finance` | `Briefcase` | **商业法医与财经纪录**<br>Business & Forensics | 商业模式拆解、单位经济、公司兴衰纪录 | `the hidden business model of`, `why actually loses money`, `quietly owns billion company` |
| `english_lang` | `Languages` | **英语学习与语言习得**<br>English & Languages | 口语流利度训练、影子跟读、多语种教学 | `how to actually become fluent in english`, `shadowing english method results` |
| `travel_vlog` | `Compass` | **旅行探索与旅拍攻略**<br>Travel & Cinematic | 城市避坑指南、穷游预算拆解、电影感旅拍 | `things to know before visiting`, `most underrated city in`, `solo travel budget breakdown` |
| `cycling_gear` | `Bike` | **骑行摩旅与户外装备**<br>Cycling & Outdoors | 公路车/砾石车、Bikepacking、轻量化露营 | `cycling gear i wish i bought sooner`, `cheap vs expensive road bike`, `bikepacking setup mistakes` |
| `pets_animals` | `PawPrint` | **宠物科普与萌宠生活**<br>Pets & Animals | 猫狗行为学、兽医营养科普、原生造景水族 | `cat behavior explained`, `things dog owners do wrong`, `vet explains pet food`, `aquascape build` |
| `gaming_dev` | `Gamepad2` | **游戏深度解析与独游**<br>Gaming & Indie Dev | 游戏机制分析、Steam 销量复盘、独游开发日志 | `million wishlists then the crash`, `why game failed after hype`, `months of solo game dev` |
| `productivity` | `Layers` | **效率系统与极简自律**<br>Productivity & Life | 笔记系统（Obsidian/Notion）、习惯养成 | `productivity system that actually works`, `boring habits changed my life`, `obsidian workflow` |

---

## 1 分钟免费申请 YouTube API Key 指引（BYOK 零成本）

Outspike **不设任何中转收费服务器**，只需填入你自己免费申请的官方 `YouTube Data API v3 Key` 即可永久零月费使用：

1. 打开 [Google Cloud Console](https://console.cloud.google.com/)，新建或选择一个项目。
2. 进入 **APIs & Services（API 和服务）-> Library（库）**，搜索 **YouTube Data API v3** 并点击 **Enable（启用）**。
3. 进入 **APIs & Services -> Credentials（凭据）**，点击 **Create Credentials -> API key**，复制生成的密钥（以 `AIzaSy` 开头）。
4. *（推荐安全加固）* 在密钥详情页的 **API restrictions** 中勾选仅允许调用 **YouTube Data API v3**。
5. 启动 **Outspike**，按 `Cmd+,`（Windows/Linux 按 `Ctrl+,`）打开偏好设置：
   - 粘贴 API Key（自动加密存入 **macOS 钥匙串** / **Windows 凭据管理器** / **Linux 系统密钥环**，绝不明文落盘）。
   - 配置代理模式：填写显式 HTTP / SOCKS5 代理（默认预填 `http://127.0.0.1:7897`）、**留空并保存**以自动跟随系统手动代理（macOS `scutil` / Windows WinINET 注册表 / 环境变量，不含 PAC 脚本），或填入 `none` 强制直连（`yt-dlp` 同步直连）；点击 **Test Ping** 一键验证连通性与延迟。
   - 点击左下角 **一键扫描当前赛道** 或按 `Cmd+K`（Windows/Linux 按 `Ctrl+K`）即可开始挖掘。

> **免费配额消耗账本说明**：Google 官方每日免费赠送 **10,000 点配额**（美西太平洋时间午夜自动重置，Outspike 顶栏内置夏令时/冬令时精确感知的 `America/Los_Angeles` 实时配额表）。得益于 Outspike 的 50 条批量合并查询（50 个视频详情仅耗 `1 点`）与 24 小时 SQLite 缓存，完整深度穿透一个赛道包通常仅耗约 `620 点`，**每天免费额度足够深度扫描 15 个以上赛道（数千条候选视频）**。

---

## 架构亮点（`Rust 1.100 + GPUI Kit 1.0 + Metal / Direct3D 11 120Hz`）

- **核心业务与 UI 渲染层物理隔离**：Workspace 拆分为零 GPUI 依赖的 `outspike-core`（四步漏斗算法、中位数与防买量评分、多格式字幕解析、双语 Prompt 组装、JSON/CSV 导出引擎）、零 GPUI 依赖的 `outspike-storage`（静态内置 SQLite WAL、系统原生凭据库、原子配置、太平洋时间配额账本、并发代理封面缓存）以及顶层 GPUI 原生桌面视图层。
- **单一 `gpui = "=0.3.0"` 渲染内核**：基于 `gpui-kit 1.0.0` 构建，macOS 原生调用 Apple Metal、Windows 原生调用 Direct3D 11（静态链接 CRT 免装 VC++ 运行库，内置 6 档分辨率 `assets/icon.ico` 与 Win11 Snap Layouts 原生标题栏）、Linux 调用 Vulkan/X11/Wayland 120Hz 硬件渲染管线，无任何 WebView / Electron 内存开销。
- **零 Tokio 单异步运行时**：所有网络请求、图片原子落盘与 SQLite 读写全部调度在 GPUI 内置 `smol` `background_executor` 线程池，配合单调递增 `generation` 令牌消除快速切换赛道时的竞态覆盖，主线程保持 120Hz 零卡顿。
- **纯 Rust TLS 与三级代理穿透**：基于 `ureq 3` + `rustls` + 系统原生证书链（零 OpenSSL C 依赖），支持显式 HTTP/SOCKS5 代理、环境变量以及系统手动代理自动回退（macOS 走 `scutil --proxy`，Windows 读取 WinINET 注册表 `Internet Settings`，不含 PAC 脚本）。
- **工业级防闪退编译护栏**：全工作区强制启用 `unsafe_code = "deny"` 与 `unwrap_used = "deny"`，配备全源码 Lucide 矢量图标防空白单测、`#[gpui_kit::test]` 无头窗口交互回归测试及 CI 全仓 Zero-Emoji 静态门禁。

---

## 全局快捷键速查

| 快捷键 (macOS / Win & Linux) | 功能说明 |
| :--- | :--- |
| `Cmd+K` / `Ctrl+K` | 聚焦顶栏搜索框（输入即时本地过滤当前结果，按 `Enter` 发起全网关键词突击扫描） |
| `Cmd+N` / `Ctrl+N` | 打开自定义赛道包可视化编辑器 |
| `Cmd+R` / `Ctrl+R` | 强制刷新并重新扫描当前赛道包或突击关键词 |
| `Cmd+E` / `Ctrl+E` | 将当前筛选出的爆款列表一键导出为带 UTF-8 BOM 的 CSV（Windows Excel 直开无乱码）至下载目录 |
| `Cmd+Shift+E` / `Ctrl+Shift+E` | 将当前筛选出的爆款列表一键导出为 UTF-8 JSON 至下载目录 |
| `Cmd+,` / `Ctrl+,` | 打开系统偏好设置（API 凭据库加密管理、代理延迟测速、清理 24h 缓存与打开日志目录） |
| `Cmd+B` / `Ctrl+B` | 折叠 / 展开左侧导航栏 |
| `Cmd+I` / `Ctrl+I` | 折叠 / 展开右侧法医拆解工作台 |
| `Cmd+L` / `Ctrl+L` | `EN / 简体中文` 界面与拆解 Prompt 语言零刷新瞬切 |

---

## 本地构建与打包

### 环境准备
- **Rust `1.100.0`**（仓库根目录 [`rust-toolchain.toml`](./rust-toolchain.toml) 已自动锁定版本）
- **macOS**：Xcode Command Line Tools（`xcode-select --install`），支持 macOS 12.0+
- **Windows 10 (1903+) / Windows 11**：
  - **`x86_64-pc-windows-msvc`**（主力发布目标）：安装 [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)（勾选 **使用 C++ 的桌面开发** + **Windows 10/11 SDK**）与 `rustup`；`ureq/rustls` 通过 `prebuilt-nasm` 编译，无需额外安装 CMake 或 NASM。
  - **`aarch64-pc-windows-msvc`**（可选原生 ARM64 构建）：请在 Visual Studio Build Tools 中额外勾选 **用于 Windows 的 C++ Clang 编译器 (`clang-cl`)**（编译 `aws-lc-sys` 必需）。
  - *（可选：制作安装器）* 安装 [Inno Setup 6](https://jrsoftware.org/isinfo.php)（`choco install innosetup -y`）以生成免管理员每用户安装器 `Setup.exe`。
- **Linux (Ubuntu/Debian)**：
  ```bash
  sudo apt-get install -y libfontconfig1-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libxkbcommon-x11-dev libssl-dev pkg-config
  ```

### 源码运行与测试
```bash
git clone https://github.com/hahaxiong/outspike.git
cd outspike

# 启动 Release 高性能原生客户端
cargo run --release

# 运行全工作区核心算法单测 + SQLite 存储单测 + SVG 图标扫描单测 + 无头 GPUI 集成测试
cargo test --workspace
```

### 打包 macOS 原生 `Outspike.app` 与 `.dmg` 镜像
```bash
./scripts/package-macos.sh
# 产物路径：
#   target/aarch64-apple-darwin/release/bundle/osx/Outspike.app
#   dist/Outspike-aarch64-apple-darwin.dmg
```

### 打包 Windows 独立便携版 `.zip` 与 `Setup.exe` 安装器
```powershell
# 静态链接 CRT 编译 outspike.exe、执行 30 秒首帧 D3D11 冒烟验证并打包绿色便携版 ZIP 与 SHA256
pwsh -File scripts/package-windows.ps1

# 同步构建免管理员每用户 Inno Setup 安装器（需安装 Inno Setup 6 / ISCC.exe）
pwsh -File scripts/package-windows.ps1 -BuildInstaller

# 无头 CI 环境下跳过首帧 GUI 冒烟检查
pwsh -File scripts/package-windows.ps1 -BuildInstaller -SkipSmoke

# 产物路径：
#   target\x86_64-pc-windows-msvc\release\outspike.exe
#   dist\Outspike-x86_64-pc-windows-msvc.zip（含 .sha256）
#   dist\Outspike-x86_64-pc-windows-msvc-Setup.exe（含 .sha256）
```

---

## 隐私与安全声明

- **零后端、零遥测**：Outspike 仅直接（或经由你配置的本地代理）请求 YouTube 官方接口与封面图源，不包含任何用户行为追踪代码或第三方服务器。
- **系统级密钥隔离**：`YouTube Data API v3 Key` 加密保存在操作系统原生凭据库中（macOS 钥匙串 / Windows 凭据管理器 -> 通用凭据，目标名 `youtube_api_key.com.outspike.app`，用户名 `youtube_api_key` / Linux 系统密钥环），绝不写入 `settings.json` 或日志文件。
- **本地数据透明可控**：
  - macOS 数据库与偏好目录：`~/Library/Application Support/com.outspike.app/`
  - macOS 缩略图缓存与滚动日志：`~/Library/Caches/com.outspike.app/`
  - Windows 数据库与偏好目录：`%APPDATA%\outspike\outspike\config\`
  - Windows 缩略图缓存与滚动日志：`%LOCALAPPDATA%\outspike\outspike\cache\`
  - 隔离沙箱环境变量：设置 `OUTSPIKE_CONFIG_DIR=/path/to/dir` 可在完全隔离的临时目录中运行测试与冒烟校验。

---

## 开源许可

本项目采用 Rust 生态标准双许可证授权，你可任选其一使用：

- **Apache License, Version 2.0**（详见 [LICENSE-APACHE](./LICENSE-APACHE)）
- **MIT License**（详见 [LICENSE-MIT](./LICENSE-MIT)）
