# Outscout — 产品需求与架构设计说明书 (PRD & Technical Blueprint v1.0)

> **定位**：开源、跨赛道、GPU 硬件加速（120Hz Metal）的原生桌面端 YouTube 黑马爆款雷达与法医拆解工作站  
> **一句话 Slogan**：*Native GPU-accelerated outlier video scout & teardown studio, built with Rust + GPUI Kit.*  
> **工程路径**：`<home>/development/opensource/outscout`  
> **架构准则**：严格遵循 `docs/GPUI_ARCHITECTURE_SPEC.md`（Rust Edition 2024，`rustc 1.100.0` + `gpui-kit = "1.0.0"` 单一 `gpui = "=0.3.0"` 依赖树 + 核心业务与 UI 物理隔离 + 120Hz 主线程零阻塞）

---

## 1. 产品背景与开源定位

### 1.1 解决的核心痛点
在 YouTube 算法推荐机制下，研究百万粉大 V 存在严重的“粉丝滤镜偏差（Subscriber Bias）”；真正验证了 **【好选题 + 高点击封面标题 + 高留存前 30 秒钩子】** 的，是**订阅量很低（如 500～30,000 订）、但单条视频播放量达到频道平时长视频中位数 5x～500x 的异常爆款（Outliers）**。
- **商业竞品昂贵且封闭**：`1of10`、`TubeLab`、`Viewstats Pro` 等网页 SaaS 普遍收费 `$29 ~ $79 / 月`，且仅停留在“找视频”，缺乏把封面、热评、时间轴字幕一键打包用于深度拆解的工作台。
- **现有开源工具碎片化**：GitHub 上仅有零散的 CLI 爬虫或简易浏览器插件，缺乏全品类创作者开箱即用的原生桌面应用。

### 1.2 核心产品原则（MVP 黄金铁律）
1. **BYOK 零月费（Bring Your Own Key）**：用户仅需填入自己免费申请的 `YouTube Data API v3 Key`（官方每日赠送 10,000 点免费额度，约可扫描数千条候选视频），零后端服务器、零订阅费、隐私数据 100% 留在本机。
2. **全品类创作者通用**：不仅服务独立开发者与科技 AI 博主，同样原生内置**英语/语言学习、旅行 Vlog、骑行与户外装备、游戏评测与独立游戏、商业财经纪录片、效率与生活方式**等全赛道预设包，并支持用户无限新建自定义赛道包与多语种（英/中/日/西/韩/全局）检索。
3. **搜索与拆解一体闭环（MVP 极简高可靠 AI 策略）**：MVP 阶段**不耦合大模型计费接口**，而是专注把“硬核数据图谱 + 180px 缩略图验字 + Top 20 高赞观众热评 + 时间轴逐字稿（高亮前 45 秒黄金钩子）”抓取干净，提供 **4 套专业拆解 Prompt 模板一键复制**，无缝衔接任意外部 AI（Claude / ChatGPT / Gemini / Cursor / Antigravity）。
4. **双语国际化（EN Default + 简体中文瞬切）**：默认英文界面面向全球 GitHub / Hacker News / Reddit 创作者开源传播，顶栏一键无刷新切换简体中文满足日常高频自用。

---

## 2. MVP 功能范围与边界（Scope & Non-Goals）

| 模块 | MVP v0.1 必做（In Scope） | 后续版本演进 v0.2+（Out of Scope for MVP） |
| :--- | :--- | :--- |
| **配置与安全** | macOS Keychain 安全读写 `YouTube API Key`；HTTP/SOCKS5 本地代理配置（如 `http://127.0.0.1:7897`）与一键连通性测试；太平洋时间（PT）每日 10,000 点配额实时仪表盘 | 多 API Key 池自动轮换突破单日 10,000 点上限 |
| **赛道包管理** | 内置 **9 大全品类精选赛道包**（含宠物与动物等大众热门赛道）；支持新建、编辑、删除自定义赛道包（绑定 Lucide 矢量图标、自定义多条种子句式、默认语种、默认订阅上限）；支持顶栏单次临时关键词突击搜索 | 社区赛道包 JSON 一键导入/分享市场 |
| **爆款算法引擎** | 剔除 Shorts（`<180s`）；识破买量投流假爆款（赞播比 `<0.15%`）；穿透拉取小号近 15 期作品计算**真实长视频中位数**；双轨识别 `Outlier Spike`（单点异常爆款）与 `Streak Winner`（连爆黑马号）；**0 额外配额顺藤摸瓜**同号近期王炸；24h SQLite 缓存（二次调参 0 配额） | 定时后台静默轮询观察列表（Watchlist）并推送系统通知 |
| **中栏筛选卡片墙** | GPUI 120Hz 虚拟化网格渲染高清封面（代理异步落盘缓存）；毫秒级本地过滤（订阅上限、最低均值倍数、播粉比、时间窗口、同频道最多显示 1~2 条防霸屏、形态标签、多维排序）；收藏视频（Saved）与关注黑马频道（Watchlist） | 多选视频批量对比导出 PDF 报告 |
| **右栏法医拆解台** | ① **Outlier Math**：`gpui-kit` 原生绘制该频道近 15 期播放量对比柱状图 + `Full HD / 180px Mobile Feed` 缩略图一键切换验字；<br>② **Hot Comments**：按需耗 1 点配额抓取 Top 20 高赞评论；<br>③ **Transcript**：零配额提取视频时间轴字幕（自动切分高亮 `00:00–00:45` 开场钩子区，支持 `yt-dlp` 本地兜底）；<br>④ **Prompt Studio**：内置 4 套拆解模板（全维基因解剖 / 封面标题 CTR 诊断 / 前30秒钩子逆向 / 跨赛道借骨改编），一键打包完整上下文复制到剪贴板 | 内置可选 LLM API Key 直连流式输出拆解报告；封面局部放大镜标注画板 |

---

## 3. 确定性技术选型（严格遵循单一 GPUI 依赖树）

经 crates.io 与 GitHub 实时核验，`longbridge/gpui-kit` 已于 `2026-12-14` 正式发布里程碑版本 **`1.0.0`**（底层统一锁定官方正式版 `gpui = "=0.3.0"` / `gpui_platform = "=0.3.0"`），且标杆项目 `vicanso/zedis` 主分支已同步升级至 `gpui-kit 1.0.0` + `rust-version = "1.100.0"`（与本机 `rustc 1.100.0` 完全一致）。

| 架构分层 | Crate 名称与版本 | 选型依据与架构收益 |
| :--- | :--- | :--- |
| **UI 框架与组件集** | `gpui-kit = { version = "1.0.0", default-features = false, features = ["gpui-pre", "component", "assets", "x11"] }` | 1.0 正式版统一导出官方 `gpui = "=0.3.0"`、`gpui_platform = "=0.3.0"`、`gpui-component 1.0.0`、`gpui-base 1.0.0` 与内置 Lucide `gpui-kit-assets 1.0.0`（桌面端裁掉无用的 `web-threads`）；测试态配 `features = ["test-support"]` 与 `#[gpui_kit::test]` |
| **矢量图标与静态嵌入** | `gpui_kit::assets::icon_assets!` + `rust-embed = "8"` | 组合 `gpui_kit::assets::Assets`（107 默认图标）与 `icon_assets!` 零拷贝按需嵌入 9 大赛道与业务 Lucide 图标，配合单测全仓扫描杜绝图标空白 |
| **并发与异步执行** | GPUI 内置 `smol` (`background_executor`) | **不引入 `tokio`**！所有网络请求、图片落盘、SQLite 查询均在 `cx.background_executor().spawn(...)` 线程池运行，杜绝双异步运行时冲突，编译提速约 45%，二进制体积减少 5MB+ |
| **网络与代理穿透** | `ureq = { version = "3", default-features = false, features = ["rustls", "platform-verifier", "gzip", "socks-proxy", "json"] }` | 纯 Rust `rustls` TLS + `platform-verifier` 系统证书信任链（零 OpenSSL 依赖），开启 `gzip` 加速 JSON 拉取，支持 `http://127.0.0.1:7897` / SOCKS5 代理及 macOS Finder 启动时的 `scutil --proxy` 系统回退 |
| **本地结构化存储** | `rusqlite = { version = "0.37", features = ["bundled"] }` | 内置静态编译 SQLite（开启 `WAL` 并发日志与 `busy_timeout = 5000`），持久化保存 API 24h 缓存、配额明细账本、爆款库、收藏夹、自定义赛道包与已抓字幕/热评 |
| **系统安全钥匙串** | `keyring = { version = "3", features = ["apple-native", "windows-native", "sync-secret-service", "crypto-rust"] }` | 生产态调用 macOS Keychain / Windows Credential Manager 存储 `YouTube Data API Key`；单测与隔离目录（`OUTSCOUT_CONFIG_DIR`）自动回退 `0600` 本地密钥文件，避免未签名开发构建频繁触发系统钥匙串弹窗 |
| **路径与原子写入** | `directories = "6"` + `atomic-write-file = "0.3"` | 规范存放配置（`~/Library/Application Support/com.outscout.app/`）与缩略图缓存（`~/Library/Caches/com.outscout.app/thumbs/`），临时文件原子重命名防崩溃损坏 |
| **不可变快照集合** | `imbl = { version = "7", features = ["serde"] }` | 供 UI `render()` 120Hz `O(1)` 零拷贝读取百级/千级过滤后卡片列表快照 |
| **序列化、时区与语种** | `serde` + `serde_json` + `chrono = "0.4"` + `chrono-tz = "0.10"` + `sys-locale = "0.3"` | 解析 ISO-8601 时长/发布时间，通过 `America/Los_Angeles` 精确处理美西夏令时/冬令时（UTC-7/UTC-8）每日 API 配额重置点 |
| **错误处理与日志** | `thiserror = "2"` + `anyhow = "1"` + `tracing` + `tracing-subscriber` + `tracing-appender` | `outscout-core` / `outscout-storage` 用 `thiserror` 强类型错误，GUI 层用 `anyhow` + Toast 友好提示，滚动日志写入本地 `logs/` |
| **编译期防闪退护栏** | `[workspace.lints]` (`unsafe_code = "deny"`, `unwrap_used = "deny"`) | 对齐 `OpenLogi` 与 `zedis` 最高工程纪律，全工作区禁止 `unsafe` 与裸 `.unwrap()`，从编译期根除桌面端异常闪退 |

### 3.1 `gpui-kit 0.10 -> 1.0.0` 破坏性变更与实战避坑清单

完整最小可编译代码契约详见同目录 `docs/GPUI_ARCHITECTURE_SPEC.md`，编码阶段必须严守以下 10 条 `1.0.0` 核验铁律：

1. **单一官方 `gpui = "=0.3.0"` 依赖树（BC-01）**：`gpui-kit 1.0.0` 已从早期 `gpui-pre` 快照切换至官方 `gpui = "=0.3.0"`。应用层仅依赖 `gpui-kit` 并声明 `extern crate gpui_kit as gpui;`，通过 `cargo tree -i gpui` 验收唯一版本、通过 `cargo tree -i gpui-pre` 验收零残留。
2. **编译器 MSRV 锁定 `1.100.0`（BC-02）**：`gpui-pre-macros = "=0.3.16"` 使用了 Rust `1.100.0` 稳定化的 `str::trim_prefix`，根目录以 `rust-toolchain.toml` 固定 `channel = "1.100.0"`。
3. **`gpui_kit::open_window` 异步 `Task` 返回值（BC-03）**：`1.0.0` 中 `open_window` 返回 `Task<Result<(AnyWindowHandle, Entity<V>)>>`。直接丢弃返回值（如 `let _ = open_window(...)`）会立即取消建窗请求导致窗口永不显示，必须调用 `.detach_and_log_err(cx)`。
4. **默认 `Assets` 仅打包 107 个组件内置图标（BC-04）**：`Rocket`、`Briefcase`、`Compass`、`Bike`、`PawPrint`、`Gamepad2`、`Layers` 等赛道图标不在默认 `Assets` 中。必须通过 `src/assets.rs` 组合 `ComponentAssets` + `gpui_kit::assets::icon_assets!`（或 `AllAssets`），并运行全源码图标可加载单测。
5. **统一使用 `gpui_kit::assets::IconName`（BC-05）**：弃用仅含 107 项的兼容枚举 `gpui_kit::component::IconName`，全面导入含 1,830 个 Lucide 图标的 `gpui_kit::assets::IconName`（注意 Lucide 新版命名：`ChartColumn`、`TriangleAlert`、`SlidersHorizontal`、`ListFilter`）。
6. **`BarChart` 切换为 `.band()` / `.value()` / `.fill()` 签名（BC-06）**：旧版 `.x()` / `.y()` 已移除；`1.0.0` 使用 `BarChart::new(data).band(|d| ...).value(|d| ...).fill(|d, _, _, _| ...)`，支持单柱动态高亮色与 `.appear_key(video_id)` 切换过渡。
7. **`open_dialog` / `open_sheet` 幂等渲染闭包铁律（BC-07）**：弹窗构建闭包在图层重绘时会重复执行，严禁在闭包内部调用 `cx.new(|cx| InputState::new(...))`（会导致输入内容被清空）。必须在调用 `window.open_dialog` 前预先创建所有 `Entity<InputState>` 并用 `Cell::new(true)` 控制首次焦点。
8. **三栏左右面板显式声明 `.flex_none()`（BC-08）**：`resizable_panel().size(px(232.)).flex_none()` 与右栏 `.size(px(418.)).flex_none()` 必须加 `.flex_none()`，防止折叠一侧面板时另一侧面板异常膨胀。
9. **圆角卡片内的 `gpui::img(PathBuf)` 必须自身携带圆角（BC-09）**：GPUI 容器 `overflow_hidden` 仅做矩形裁剪，必须在 `img(local_path)` 上同步设置 `.rounded(...)` 防止封面四角溢出，且缩略图一律先经 `ureq` 代理落盘后再传本地 `PathBuf`。
10. **切换主题后恢复 `14px` 桌面字号基准与中英文组件同步（BC-10）**：调用 `Theme::change(mode, None, cx)` 后需立即重设 `Theme::global_mut(cx).font_size = px(14.0)`；切换 `EN / 简体中文` 时同步调用 `gpui_kit::component::set_locale("en" | "zh-CN")` + `cx.refresh_windows()`。

---

## 4. 视觉设计铁律与三栏式交互架构（UI & Design Specification）

### 4.1 强制视觉规范：Zero-Emoji 纯矢量工业级质感（Mandatory Design Rule）
为确保 Outscout 具备与 **Zed、Linear、Raycast、TablePlus** 同等级别的原生桌面专业软件质感，全工程严格执行 **Zero-Emoji 规范**：
1. **严禁使用任何 Unicode Emoji 表情符号**：整个应用的所有代码、导航栏、赛道包名称、爆款倍数角标、按钮、Tab 标签、弹窗标题、空状态提示及状态栏中，**一律禁止出现任何 Emoji 字符**（避免跨系统字体渲染不一致、破坏 120Hz 行高基线对齐以及廉价的“AI 网页玩具感”）。
2. **统一使用 `gpui-kit` 内置 Lucide 线性矢量图标**：所有图形语义均通过 `gpui_kit::assets::IconName`（`14px ~ 16px`，统一 `1.5px ~ 1.75px` 描边，色彩绑定主题语义 Token）表达；自定义赛道包同样提供精选 Lucide 图标选择器而非 Emoji 输入。
3. **几何状态指示器与等宽数字排版**：在线状态采用 `6px` 纯色几何圆点；爆款等级采用高对比度胶囊徽标（如 `246.7x`、`STREAK`）搭配 SVG 矢量图标；所有播放量、倍数、配额与时间戳强制启用等宽数字特性（Tabular Numerals），保证列表纵向严丝合缝对齐。

### 4.2 三栏式主工作台线框结构
窗口默认尺寸：`1440 × 900`（最小尺寸 `1120 × 720`），采用 macOS 原生沉浸式透明标题栏（`appears_transparent: true`，红绿灯偏移 `(14.0, 14.0)`）。

```text
┌──────────────────────────────────────────────────────────────────────────────────────────────────────┐
│ o o o   OUTSCOUT        [ [Search] Quick scout any keyword... (Cmd+K) ]  Quota 1,995/10K  :7897 EN/中│ 46px Titlebar
├────────────────────┬───────────────────────────────────────────────────┬─────────────────────────────┤
│ DISCOVER           │ [Subs <=50K v] [Mult >=3.5x v] [90d v] [Max 2 v]  │ TEARDOWN INSPECTOR       X  │
│  * Radar Results   │ [Lang: EN v]   [Style: All v]  [Sort: Outlier v]  │ ┌─────────────────────────┐ │
│  * Saved (12)      ├───────────────────────────────────────────────────┤ │ Thumbnail Preview       │ │
│  * Watchlist (5)   │ ┌──────────────────────┐ ┌──────────────────────┐ │ │ [Full HD] [180px Feed]  │ │
│                    │ │ 246.7x      180x Sub │ │ STREAK     18.7x Sub │ │ └─────────────────────────┘ │
│ NICHE PACKS    [+] │ │   [ 16:9 Thumbnail ] │ │   [ 16:9 Thumbnail ] │ │ Adobe Charged Him to Cancel │
│  - Indie & SaaS    │ │                16:09 │ │                12:40 │ │ Rough Cut Pete · 10.5K subs │
│  - Tech & AI       │ ├──────────────────────┤ ├──────────────────────┤ │ [Open YT]  [Save]  [+Watch] │
│  - Biz & Finance   │ │ Adobe Charged Him to │ │ I Rebuilt Tolan      │ ├─────────────────────────────┤
│  - English Learn   │ │ Cancel. So He...     │ │ ($900K/Mo AI App)... │ │ [Math] [Hot 20] [Sub] [AI]  │
│  - Travel Vlog     │ │ Rough Cut · 10.5K    │ │ Buildercult · 5.2K   │ │                             │
│  - Cycling & Gear  │ │ 1.89M  │ 7.7K │ 28K/d│ │ 97.2K  │ 34K │ 6.4K/d│ │  Channel Last 15 Uploads    │
│  - Pets & Animals  │ └──────────────────────┘ └──────────────────────┘ │   _ _ _ █ _ _ _ _ _ _ _ _   │
│  - Gaming & Dev    │ ┌──────────────────────┐ ┌──────────────────────┐ │  1.89M vs 7.66K Median      │
│  - Productivity    │ │ 1018x       343x Sub │ │ 896x       357x Sub  │ │                             │
│                    │ │ ...                  │ │ ...                  │ │ [Copy Forensic Prompt]      │
├────────────────────┴───────────────────────────────────────────────────┴─────────────────────────────┤
│ Ready · Showing 112 outliers across 44 channels (Cache hit: 24h)                   Quota resets in 6h│ 26px StatusBar
└──────────────────────────────────────────────────────────────────────────────────────────────────────┘
      232px Sidebar                 Flex Center Canvas (Grid)                 418px Resizable Inspector
```

---

## 5. Cargo Workspace 分层工程结构

严格执行 **“纯业务逻辑与 GPUI 渲染层物理隔离”**，确保 `outscout-core` 与 `outscout-storage` 可在无窗口环境下毫秒级跑通 `cargo test`：

```text
~/development/opensource/outscout/
├── Cargo.toml                      # Workspace (resolver="3") + LTO/Strip 瘦身 + [workspace.lints] (unsafe/unwrap_used="deny")
├── rust-toolchain.toml             # 锁定 channel = "1.100.0" + rustfmt / clippy
├── Entitlements.plist              # macOS Hardened Runtime 网络客户端权限声明
├── LICENSE                         # MIT / Apache-2.0 双许可（开源标准）
├── README.md                       # 英文主文档（面向 GitHub 全球社区）
├── README.zh-CN.md                 # 简体中文文档
├── .github/
│   └── workflows/
│       ├── ci.yml                  # Zero-Emoji 静态门禁 + rustfmt + 三端 Clippy + Headless UI 测试
│       └── release.yml             # Tag 触发 macOS (.dmg) / Windows (.zip) / Linux (.deb/.tar.gz) 矩阵发布
├── scripts/
│   └── package-macos.sh            # cargo-bundle@0.11.0 (bundle/osx/Outscout.app) + 首帧冒烟测试 + DMG 打包签名
├── docs/
│   ├── PRD.md                      # 本需求与架构蓝图
│   ├── GPUI_ARCHITECTURE_SPEC.md   # gpui-kit 1.0.0 源码级架构契约与最小可编译 API 代码集
│   └── ui-prototype.html           # 中英双语可交互三栏高保真视觉原型
├── assets/
│   ├── icon.icns                   # macOS 应用图标
│   └── icon.png                    # Linux / 跨平台 512x512 应用图标
├── crates/
│   ├── outscout-core/              # 【零 GPUI 依赖】核心领域模型与算法引擎
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── models.rs           # VideoOutlier, ChannelBaseline, NichePack, FilterSpec, QuotaStatus, Comment, TranscriptSegment
│   │       ├── niche_presets.rs    # 内置 9 大全品类创作者赛道包定义
│   │       ├── youtube_api.rs      # YouTube Data API v3 4步省配额漏斗客户端 (ureq 3 连接池 + 三级代理回退)
│   │       ├── scoring.rs          # 真实长片中位数、连爆体质识别、买量假广告剔除、顺藤摸瓜合并
│   │       ├── transcript.rs       # 零配额时间轴字幕提取（内置 timedtext 解析 + 本地 yt-dlp 兜底 + 前45s钩子切分）
│   │       ├── prompt_builder.rs   # 4 套中英双语 AI 法医拆解 Prompt 组装引擎
│   │       └── i18n.rs             # 类型安全零分配双语词典 (Locale::En / Locale::ZhCn)
│   └── outscout-storage/           # 【零 GPUI 依赖】持久化与安全存储层
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── paths.rs            # directories 标准路径解析与 OUTSCOUT_CONFIG_DIR 测试隔离覆盖
│           ├── db.rs               # rusqlite (WAL) 表初始化、24h API 缓存、太平洋时间配额账本、收藏夹与自定义赛道包 CRUD
│           ├── secrets.rs          # keyring 系统钥匙串读写 API Key（含隔离测试态/Linux 0600 本地密钥回退）
│           ├── settings.rs         # 应用偏好 (代理端口、语言、主题、窗口尺寸) atomic-write-file 原子落盘
│           └── thumb_cache.rs      # 经由 ureq 代理并发下载 YouTube 缩略图至本地缓存目录并返回 PathBuf
└── src/                            # GPUI 桌面客户端表现层 (extern crate gpui_kit as gpui)
    ├── main.rs                     # 二进制极简入口
    ├── lib.rs                      # 启动流水线、防白屏建窗并导出 UI 模块供 #[gpui_kit::test] 无头测试
    ├── assets.rs                   # ComponentAssets + icon_assets! 静态矢量图标组合源及全源码图标防漏单测
    ├── actions.rs                  # 全局快捷键 Action (Cmd+K 搜索, Cmd+, 设置, Cmd+R 强刷, Cmd+B 折叠侧栏, Cmd+L 切语言) 与原生菜单栏
    ├── states/
    │   └── app_store.rs            # GlobalStore(Entity<AppStore>) 单一状态中心 + EventEmitter + generation 防竞态后台编排
    ├── views/
    │   ├── workspace.rs            # h_resizable (.flex_none()) 三栏主骨架 + 46px 顶栏 TitleBar + 26px 底栏 StatusBar
    │   ├── sidebar.rs              # 左栏：Discover 导航 + 9 大内置赛道包 + 自定义包入口
    │   ├── radar_grid.rs           # 中栏：筛选控制条 + v_virtual_list 响应式多列封面卡片网格
    │   └── inspector.rs            # 右栏：Full HD / 180px 缩略图切换 + 4 Tabs (BarChart / 热评 / 字幕 / Prompt 生成器)
    ├── dialogs/
    │   ├── settings_dialog.rs      # API Key (密码掩码预创建 InputState) + 代理连通性测试 + 缓存清理弹窗
    │   └── pack_editor_dialog.rs   # 新建/编辑自定义赛道包弹窗（纯 Lucide 图标选择器）
    └── components/
        ├── outlier_card.rs         # #[derive(IntoElement)] RenderOnce 高性能视频卡片（img 自身绑定圆角）
        └── metric_pill.rs          # 均值倍数 / 播粉比 / 连爆胶囊徽标纯组件（等宽数字排版）
```

---

## 6. SQLite 本地数据模型（Schema 设计）

数据库文件位置：`~/Library/Application Support/com.outscout.app/outscout.sqlite3`

```sql
-- 1. 赛道包表（内置包 is_builtin=1 可重置，用户自定义包 is_builtin=0）
CREATE TABLE IF NOT EXISTS niche_packs (
    id              TEXT PRIMARY KEY,
    name_en         TEXT NOT NULL,
    name_zh         TEXT NOT NULL,
    icon            TEXT NOT NULL,
    queries_json    TEXT NOT NULL,      -- JSON array of seed phrases
    default_lang    TEXT NOT NULL DEFAULT 'en',
    default_max_subs INTEGER NOT NULL DEFAULT 50000,
    is_builtin      INTEGER NOT NULL DEFAULT 0,
    sort_order      INTEGER NOT NULL DEFAULT 100
);

-- 2. API 响应 24h 缓存表（相同查询零配额秒回）
CREATE TABLE IF NOT EXISTS api_cache (
    cache_key       TEXT PRIMARY KEY,
    endpoint        TEXT NOT NULL,
    response_json   TEXT NOT NULL,
    fetched_at_unix INTEGER NOT NULL
);

-- 3. 每日免费配额精确账本（按美西太平洋日期 pt_date 如 '2026-12-17' 聚合）
CREATE TABLE IF NOT EXISTS quota_ledger (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    pt_date         TEXT NOT NULL,
    endpoint        TEXT NOT NULL,
    units           INTEGER NOT NULL,
    created_at_unix INTEGER NOT NULL
);

-- 4. 发现的爆款视频与收藏库
CREATE TABLE IF NOT EXISTS saved_outliers (
    video_id        TEXT PRIMARY KEY,
    channel_id      TEXT NOT NULL,
    payload_json    TEXT NOT NULL,      -- Serialized VideoOutlier struct
    is_bookmarked   INTEGER NOT NULL DEFAULT 0,
    last_pack_id    TEXT,
    updated_at_unix INTEGER NOT NULL
);

-- 5. 关注黑马频道观察列表（Watchlist）
CREATE TABLE IF NOT EXISTS watched_channels (
    channel_id      TEXT PRIMARY KEY,
    channel_title   TEXT NOT NULL,
    channel_handle  TEXT NOT NULL,
    subs            INTEGER NOT NULL,
    median_views    INTEGER NOT NULL,
    added_at_unix   INTEGER NOT NULL
);

-- 6. 右侧拆解台：视频热评与字幕离线缓存
CREATE TABLE IF NOT EXISTS teardown_materials (
    video_id        TEXT PRIMARY KEY,
    comments_json   TEXT,               -- Top 20 hot comments
    transcript_json TEXT,               -- Vec<TranscriptSegment> with start_sec, duration_sec, text
    fetched_at_unix INTEGER NOT NULL
);
```

---

## 7. 内置 9 大全品类创作者赛道包（Niche Packs Catalog · 纯 Lucide 矢量图标绑定）

*(注：`icon` 字段存储 `gpui_kit::assets::IconName` 枚举键名，严禁使用 Emoji)*

| Pack ID | Lucide `IconName` | 英文名 / 中文名 | 典型覆盖创作者群体 | 核心爆款检索种子句式示例（节选） |
| :--- | :--- | :--- | :--- | :--- |
| `indie_saas` | `Rocket` | Indie SaaS & Apps<br>独立开发与赚钱应用 | 独立开发者、出海 App、Micro-SaaS | `how this simple app makes month`, `boring app makes month`, `we studied apps making`, `solo developer app million` |
| `tech_ai` | `Cpu` | Tech, AI & Coding<br>科技 AI 与开源工程 | AI 工具评测、GitHub 开源、编程趋势 | `why developers are switching to`, `github repos blowing up`, `exposed the truth about vibe coding`, `open source makes millions` |
| `biz_finance` | `Briefcase` | Business & Forensics<br>商业法医与财经纪录 | 商业案例拆解、单位经济、金融科普 | `how make money even if`, `the hidden business model of`, `why actually loses money`, `quietly owns billion company` |
| `english_lang` | `Languages` | English & Languages<br>英语学习与语言习得 | 英语口语博主、听力习得、多语种教学 | `how to actually become fluent in english`, `stop learning english like this`, `shadowing english method results`, `english speaking habit changed` |
| `travel_vlog` | `Compass` | Travel & Cinematic<br>旅行探索与旅拍攻略 | 环球旅行、小众目的地、穷游省钱攻略 | `things to know before visiting`, `most underrated city in`, `solo travel budget breakdown`, `tourist traps to avoid in` |
| `cycling_gear` | `Bike` | Cycling & Outdoors<br>骑行摩旅与户外装备 | 公路车/砾石车骑行、Bikepacking、装备党 | `cycling gear i wish i bought sooner`, `cheap vs expensive road bike`, `bikepacking setup mistakes`, `why cyclists are switching to` |
| `pets_animals` | `PawPrint` | Pets & Animals<br>宠物科普与萌宠生活 | 猫狗行为学、宠物医学营养、萌宠 Vlog、水族异宠 | `cat behavior explained`, `things dog owners do wrong`, `vet explains pet food`, `aquascape build from scratch`, `living with dog honest` |
| `gaming_dev` | `Gamepad2` | Gaming & Indie Dev<br>游戏深度解析与独游 | 游戏机制拆解、Steam 销量复盘、独游日志 | `million wishlists then the crash`, `why game failed after hype`, `months of solo game dev in minutes`, `the dark side of game` |
| `productivity` | `Layers` | Productivity & Life<br>效率系统与极简自律 | 笔记工作流（Obsidian/Notion）、习惯养成 | `productivity system that actually works`, `boring habits changed my life`, `how i organize my entire life in`, `dopamine detox honest results` |

---

## 8. 分阶段研发与交付里程碑（Implementation Roadmap）

遵循“小步快跑、每阶段均可独立编译运行并通过测试”的原则，拆分为 **4 个清晰迭代**：

### Milestone 1：核心引擎与存储底座（纯 Rust 无 UI · `cargo test` 100% 验证）
- 初始化 `<home>/development/opensource/outscout` Cargo Workspace；
- 实现 `outscout-storage`（SQLite 6 张表、Keychain 密钥存取、Settings 原子读写、太平洋时间配额账本、代理缩略图下载器）；
- 实现 `outscout-core`（移植并强化 `outlier_hunter v2.1` 四步漏斗算法、9 大全品类赛道包、双语 `i18n` 词典、Top 20 热评拉取、时间轴字幕提取器与 4 套 AI 拆解 Prompt 组装引擎）；
- 编写单元测试覆盖中位数边界、假广告过滤、ISO 时长解析与 SQLite 缓存命中。

### Milestone 2：GPUI 原生三栏主框架 + 设置弹窗 + 实时搜索卡片墙
- 接入 `gpui-kit = "1.0.0"`（严格按 `docs/GPUI_ARCHITECTURE_SPEC.md` 注册 `AppAssets` 与异步 `open_window`），搭建沉浸式 macOS 透明标题栏、顶栏搜索与配额表、左栏赛道导航、中栏筛选器与虚拟化卡片网格；
- 实现 `SettingsDialog`（外部预创建 `InputState` 保存 YouTube API Key 到 Keychain、默认填入并测试 `:7897` 代理连通性、一键清缓存）与顶栏 `EN / 中文` 无刷新切换；
- 打通点击任一赛道包 -> 后台异步扫描（进度条实时反馈）-> 缩略图经代理并发原子落盘 -> 120Hz 渲染高清封面卡片墙 + 收藏/关注频道。

### Milestone 3：右侧 Teardown Inspector 法医拆解工作台
- 实现可拖拽宽度的右侧 `Inspector` 面板与 `Full HD / 180px Feed` 封面微缩验字切换；
- 实现 Tab 1 `Outlier Math`（使用 `gpui-kit` 图表组件渲染该频道近 15 期长视频播放对比柱状图）；
- 实现 Tab 2 `Hot Comments` 与 Tab 3 `Transcript`（按需异步抓取并缓存，高亮 `00:00–00:45` 黄金开场钩子）；
- 实现 Tab 4 `Prompt Studio`（切换 4 套拆解视角、填入目标改编赛道、实时预览组装好的 Markdown Prompt 并一键复制到剪贴板弹 Toast 提示）。

### Milestone 4：自定义赛道包编辑器 + 开源门面打包打磨
- 实现 `New Niche Pack` 自定义赛道包增删改弹窗（带精选 Lucide 矢量图标选择器，严格执行 Zero-Emoji 规范）与 CSV/JSON 导出；
- 配置 `cargo-bundle@0.11.0`（通过 `scripts/package-macos.sh` 产出 `target/release/bundle/osx/Outscout.app` 及 `.dmg`）、GitHub Actions 跨平台构建工作流（`.github/workflows/ci.yml` + `release.yml`）与中英双语开源 `README.md`；
- 执行 `cargo clippy --workspace --all-targets -- -D warnings`（`unsafe_code = "deny"`、`unwrap_used = "deny"` 零告警）、`#[gpui_kit::test]` 无头 UI 回归测试与全仓 Zero-Emoji 静态扫描。
