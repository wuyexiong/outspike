# Outspike v2.0 产品与数据挖掘演进路线图 (Active Execution Roadmap)

> **文档状态**：Rev 3.0 -- Stage 1--5 主线与 V1 意图优先导航 + 双轨赛道架构均已完成（`[DONE]`，代码与测试以 `HEAD` 为唯一权威基线）  
> **北极星目标**：从“发现低粉黑马视频（Outlier Discovery）”演进为“集低粉黑马、全网最新飙升爆款、分组垂直频道热榜与工具无关高密度情报输出于一体的本地创作情报工作站”  
> **历史规格与验收记录**：Stage 1--5 历史详细规格与分步提交记录保存在 Git 提交历史中，工作区仅保留当前活跃架构护栏与待办边界。  
> **架构基线**：严格遵循 [AGENTS.md](../AGENTS.md) 全部工程契约（`Rust 1.100.0`、`gpui-kit 1.0.0`、`Zero-Emoji`、`Zero-Tokio`、`Zero-Green`、`unsafe_code = "deny"`、`unwrap_used = "deny"`、`BoundedImageCache`、单文件 `<= 900` 行、BYOK 零月费、100% 本地优先）。

---

## 1. 四条演进铁律（防跑偏护栏）

1. **创作动线优先、数据服务出片（Creator-First, Utility-Over-Vanity）**：优先落地创作者每天都会用、能直接改善下一期选题/封面/结构的入口与能力，绝不为炫技指标挤压高频刚需。
2. **懒加载与本机 IP 反风控底线（Lazy Scrape & Quota Safety）**：所有非官方 API 网页公开信号（`Most Replayed` 热力曲线、Storyboard 雪碧图、`SponsorBlock`）**严禁在列表扫描阶段批量并发抓取**，一律限制在单视频精拆时按需懒加载并写入 SQLite 缓存，无数据时优雅降级。
3. **拒绝黑盒伪指标，数据诚实呈现（Evidence Over Heuristics）**：不输出易误判的 0--100 黑盒启发式总分，不把语速快慢或人称比例当绝对教条；指标只提供客观事实与证据线索，最终审美与选题判断留给人与完整上下文模型。
4. **克制锋利，坚守 100% 本地优先（Scope Discipline）**：不维护浏览器扩展、不手搓重型多轨 DAW 编辑器、不做复杂云端双向同步、不用桌面端硬扛 7x24 云爬虫职责。

---

## 2. 排雷边界与明确不做的事项

### 2.1 关键排雷结论（防止回退踩坑）
- **无 `ImitabilityScore (0..100)` 列表像素过滤**：列表期无雪碧图且低帧率直方图高误判；仅在精拆层提供轻量制作形态提示标签，Storyboard 专职做 40 槽联动预览帧。
- **`PacingTelemetry` 与 `SponsorBlock` 定位**：语速/实证密度仅作离线中性参考，不参与排序打分；`SponsorBlock` 有则标注、无则静默跳过，优先 0 请求解析 `description` 官方 Chapters。
- **`Most Replayed` 双路径兼容**：同时支持 `macroMarkersListEntity`（新）与 `heatMarkerRenderer`（旧），无曲线时以“评论时间戳聚类 + 官方 Chapters”兜底。
- **`StoryBlueprint` 拒绝死板话术填空**：仅记录分幕心理意图、时长占比、留存/评论证据与视觉载体，绝不锁死逐字口播句式。
- **当代破圈拐点聚焦新锐号**：仅针对近 12 个月内、订阅 `<= 50K` 的新锐频道定位突破前期中位数 `5x+` 的拐点作，不考古百万大 V 早期失真数据。

### 2.2 明确不做（Non-Goals）
- **不做浏览器扩展**（由 `Cmd+K` 原生粘贴 URL / `@handle` 覆盖）；
- **不做重型全屏多轨拉片器**（聚焦右栏 40 槽轻量联动条与外部管线衔接）；
- **不做双向云端笔记同步**（本地 SQLite 唯一真源 + 单向 `.md` / `.json` / `.csv` 导出）。

---

## 3. Stage 1--5 已完成能力与模块总览

| 阶段 | 状态 | 核心交付能力 | `HEAD` 权威子模块定位 |
| :--- | :--- | :--- | :--- |
| **Stage 1**（1.1--1.3） | `[DONE]` | 简介官方 Chapters 解析、全量无截断逐字稿、热评时间戳热点与追问矿脉、`VideoStudyNote` 三态笔记、`Cmd+K` 三合一（视频/频道/关键词）直拆 | `outspike-core/src/{forensics.rs,prompt_builder.rs,youtube_api/direct_lookup.rs}`、`outspike-storage/src/db/notes_swipes.rs`、`src/views/inspector/{legibility_stage,tab_comments,tab_script}.rs` |
| **Stage 2**（2.1--2.3） | `[DONE]` | `CreatorLab` 50 期清洗与 Top/Bottom 20% 对照、`My Channel` 对标、`recent_lookups`、`Most Replayed` 双路径波峰 + `PacingTelemetry`、2--5 片横向对比简报、`StoryBlueprint`、`outspike-cli` | `outspike-core/src/{creator_lab.rs,retention/*,briefing/*}`、`outspike-cli/src/*`、`src/states/app_store/{creator_lab,forensics,compare_export}.rs`、`src/views/creator_lab/*` |
| **Stage 3**（3.1--3.3） | `[DONE]` | `180px` 封面 x 标题盲测沙盒（`ShadowBox`）、右栏 40 槽留存 + Storyboard 悬停裁切联动条、4 类原子级爆款元件库（`SwipeAtom`） | `src/views/radar_grid/shadowbox_bar.rs`、`src/views/inspector/film_strip.rs`、`src/views/swipe_library.rs`、`src/dialogs/swipe_atom_dialog.rs` |
| **Stage 4**（4.1--4.3） | `[DONE]` | 小时级 `VPH` 与双模式雷达（低粉黑马 / 最新爆款）、Watchlist 双栏主从名录 + 分组 + 0 配额官方 RSS 快扫 + 50 期强刷 + 停更原子批量剔除、工具无关 `SourceDossier`（单片/跨源）与 CLI 发现命令 | `outspike-core/src/{youtube_api/watchlist_rss.rs,dossier/*}`、`outspike-storage/src/{db/watchlist_db.rs,watchlist_io.rs}`、`src/views/radar_grid/{watchlist_banner.rs,watchlist_roster/*,compare_bar.rs}` |
| **Stage 5**（5.1--5.3 + V1 Nav） | `[DONE]` | `relevance`/`viewCount` 双轨独立种子检索、`velocity_multiplier`、Top-45 高 VPH 配额护栏、内置 5 组 80 精选频道种子与 SNR 健康徽章、V1 左侧 7 项意图导航 + 顶部置顶赛道胶囊栏（含同排配额预估与主扫描按钮）、双池物理隔离（`in_outlier_pool` / `in_fresh_pool`）与四套场景解耦顶栏、120Hz 紧凑热榜 Table 视图 | `outspike-core/src/{watchlist.rs,niche_presets.rs,niche_presets/anchors.rs,models/scan_quota.rs,youtube_api/funnel.rs}`、`src/views/{sidebar.rs,radar_grid/{scope_bar,filter_bar,compact_table}.rs}`、`src/dialogs/{pack_editor_dialog/*,watchlist_dialog/*}` |

---

## 4. Deferred Backlog（明确后置，按需独立立项）

以下方向在主线五阶段之外保持冻结，仅在真实创作痛点明确触发时独立评估，不提前建死表：
- **标准 `stdio` Local MCP Server 薄封装**：复用已稳定的 `outspike-cli` JSON / Markdown 查询契约暴露只读工具集；
- **老视频每日播放快照差分榜（`video_view_snapshots`）**：仅在明确需要捕捉“历史旧片今日翻红”时单独引入；
- **Watchlist 缩略图 `dHash` 改版留痕（`packaging_snapshots`）**与可选自托管边缘轮询；
- **本地 `yt-dlp` / `ffmpeg` 前 45 秒像素级切镜频率（ASL）精拆扩展**；
- **B站等跨平台 `PlatformAdapter`**：复用核心模型已预留的 `platform` 字段与 `StoryBlueprint` / `SourceDossier` 契约扩展。

---

## 5. 已固化架构与产品决策（Decision Log）

1. **演进主线闭环**：Stage 1（直拆入口与完整上下文）-> Stage 2（学作者 + 真实留存 + CLI）-> Stage 3（盲测沙盒 + 联动条 + 元件库）-> Stage 4（全时效 VPH + 分组 RSS 热榜 + 工具无关档案）-> Stage 5（双引擎精准检索 + 80 精选种子闭环 + 双视图工作台）已全部闭环。
2. **可复刻性评估**：拒绝 0--100 黑盒像素打分，仅保留客观证据与轻量制作形态提示。
3. **Headless 优先**：CLI 子命令干净 `stdout` JSON/Markdown 契约先行，Local MCP 薄包后置。
4. **跨平台字段预留**：核心模型保留 `platform`（默认 `"youtube"`），专注把单平台体验做透后再横向扩展。
5. **100% 本地零云端**：不做桌面后台改版轮询，包装打磨聚焦作者封面视觉墙与 `180px` 盲测沙盒。
6. **上游情报与下游制作严格解耦（Tool-Agnostic）**：`SourceDossier` 与 CLI 输出纯客观事实、时间戳原话、清洗外链与观众痛点，零下游工具或话术绑定。
7. **检索精准度与召回率双轨治理**：`低粉黑马` 走 `relevance` + 句式/细分双层词保小号纯度；`最新爆款` 走短窗 `viewCount` + 短主题词 + `velocity_multiplier` 捞头部热片；核心垂类零漏网监控由「80 精选分组频道池 + 0 配额官方 RSS 快扫」兜底。
8. **编译期强类型五语种架构（`en / zh-CN / zh-TW / ja / ko`）**：按业务域分片 `crates/outspike-core/locales/*.toml` 由 `build.rs` 在编译期做五语完备性、具名占位符与 Zero-Emoji 校验并生成 `&'static str` 零拷贝访问器，搭配 `LocalizedOption` 动态 `SelectItem` 实现 GPUI 120Hz 零分配多语热切换。
9. **V1 意图优先一级导航与双池物理隔离架构**：左侧栏收敛为 2 组 7 项固定意图与资产入口（`低粉爆款 / 最新热门 / 关注频道` + `收藏样板 / 爆款元件 / 我的频道 / 最近直拆`），赛道包上移至工作台顶部可置顶胶囊栏（默认置顶 3 个核心赛道，支持 `更多赛道` 快速置顶切换与同排配额+扫描按钮）；SQLite（`in_outlier_pool` / `in_fresh_pool`）与内存双池物理隔离防止百万粉热片或 RSS/直拆污染低粉池，内置/自建赛道均支持并排双轨种子词（`queries` + `fresh_queries`）编辑与单包出厂重置，且四类主工作台拥有各自零冗余的专属顶栏与独立视图记忆（`outlier_view_mode` 默认封面墙，`fresh_view_mode` 默认紧凑热榜）。

---

## 6. 每次迭代验收门禁（Engineering Verification Gates）

所有后续迭代合并前必须 1:1 通过 [AGENTS.md](../AGENTS.md) 与 `.github/workflows/ci.yml` 门禁：
1. **文件粒度与静态门禁**：新增/修改 `.rs` 单文件保持 `<= 900` 行；`python3 scripts/check-static-gates.py`（Zero-Emoji + 6 帧 PNG-in-ICO）与 `cargo fmt --all -- --check` 零告警；
2. **严格 Lint 与单 GPUI 身份门禁**：`cargo clippy --workspace --all-targets -- -D warnings` 零告警；涉及依赖变更须核验 `cargo tree -i gpui` 唯一解析 `gpui = "=0.3.0"` 且 `cargo tree -i gpui-pre` 为空；
3. **隔离测试与真实首帧门禁**：`OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace` 全绿（坚持单顶层测试入口 + 子目录模块）；涉及启动/窗口/资源变更须跑通 `OUTSPIKE_SMOKE_TEST=1 OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo run`；
4. **跨平台审阅与双语文案策略**：编辑 `#[cfg]` 或子进程（`configure_hidden_command`）须完成 macOS / Windows / Linux 全分支静态审阅；双语 `README.md` / `README.zh-CN.md` 在面向用户的特性/CLI/快捷键变更或阶段收官时统一同步。
