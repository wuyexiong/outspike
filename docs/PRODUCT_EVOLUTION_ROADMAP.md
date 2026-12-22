# Outspike v2.0 产品与数据挖掘演进路线图 (Creator-First Execution Roadmap)

> **文档状态**：Rev 2.8 -- Stage 1--5 全部完成（`[DONE]`）（代码与测试仍以 `HEAD` 为权威基线）  
> **北极星目标**：从“发现低粉黑马视频（Outlier Discovery）”演进为“集低粉黑马、全网最新飙升爆款、分组垂直频道热榜与工具无关高密度情报输出于一体的本地创作情报工作站”  
> **架构基线**：严格继承 `AGENTS.md`、`docs/PRD.md` 与 `docs/GPUI_ARCHITECTURE_SPEC.md` 工程契约（`Rust 1.100.0`、`gpui-kit 1.0.0`、`Zero-Emoji`、`Zero-Tokio`、`Zero-Green`、`unsafe_code = "deny"`、`unwrap_used = "deny"`、`BoundedImageCache`、BYOK 零月费、100% 本地优先）

---

## 1. 现状诊断与北极星演进脉络

### 1.1 当前 v1.0 已夯实的能力底座
结合当前仓库实现，Outspike 已经在**“发现低粉真黑马”**与**“单片法医初检”**建立了显著优于网页端商业 SaaS（`1of10`、`Viewstats`、`TubeLab`）的本地原生体验：
- **高纯净度选品漏斗**：四步省配额 API 扫描、剔除 `<180s` Shorts、拦截赞播比 `<0.15%` 买量投流假爆款、穿透核算频道近 15 期长片中位数、双轨捕获单点爆款与 `STREAK` 连爆新号。
- **单片四合一法医拆解台**：15 期播放量对比柱状图、`Full HD / 180px Feed` 手机信息流微缩验字、Top 20 高赞热评、0 API 配额 `00:00 - 00:45` 黄金钩子时间轴字幕，以及 4 套双语 AI 拆解指令组装器。
- **高红利解耦架构**：`outspike-core` 与 `outspike-storage` 零 GPUI、零 Tokio 依赖，天然支持在桌面 UI 之外复用于 CLI、Local MCP 与自动化内容生产管线。

### 1.2 从“自己做自媒体”视角暴露的 5 个真实断层
对照 `HEAD` 源码与创作者每周真实工作流（刷到标杆 -> 学懂作者 -> 定下一期选题 -> 测封面标题 -> 写结构出片 -> 复盘迭代），当前链路存在 5 个关键断点：

```text
[关键词搜黑马: 已强] -> [看到好片/好作者直拆: 缺失] -> [深挖标杆作者全历史与主动巡检: 断链]
  -> [全片结构/真实留存/评论痛点挖掘: 浅层] -> [多片横向定选题 & 草图盲测 & 沉淀复用: 空白]
```

1. **外部刷到即拆入口缺失**：创作者日常在 YouTube 首页或同行推荐里看到一条好视频或宝藏小号时，无法直接把链接或 `@handle` 粘贴进 Outspike 获取其真实 15 期基线与全套法医拆解。
2. **“学习优秀作者”链路未打通**：当前 `src/states/app_store.rs` 中的 `ChannelWatchlist` 仅用 `watched_ids` 过滤本地已缓存的搜索结果，既不能主动拉取关注作者近期新片，也不能一键查看某位作者近 50 期全量长片、封面视觉体系与爆款/扑街对照。
3. **全片结构与评论需求价值未榨干**：
   - `crates/outspike-core/src/prompt_builder.rs` 目前在 `4,200` 字符处硬截断 `00:45+` 正片逐字稿，15 分钟长片只保留前 3--4 分钟，中段反转与结尾收束丢失；
   - `VideoOutlier.description` 已完整拉取作者自带的官方 Chapters 时间戳，但尚未解析利用；
   - Top 20 热评仅作静态罗列，未提取观众追问、吐槽遗漏与时间戳共鸣点，也缺少 `Most Replayed` 真实留存波峰信号。
4. **缺少从“单点拆解”到“定我下一期选题”的桥梁**：看一条爆款容易踩幸存者偏差，准备开拍前需要横向对比 3--5 条同主题爆款、找出观众尚未被满足的痛点，并把自己的封面/标题草图放到真实信息流里盲测。
5. **收藏与复用脱节**：现有 `SavedBookmarks` 只能点收藏，缺少“为什么收藏它”的一句话学习笔记、选题推进状态（待拆/可改编/已拍）以及可复用的原子元件库，过两周回头看收藏夹容易吃灰。

### 1.3 四条演进铁律（防跑偏护栏）
1. **创作动线优先、数据服务出片（Creator-First, Utility-Over-Vanity）**：优先落地创作者每天都会用、能直接改善下一期选题/封面/结构的入口与能力，再逐步增强深度可视化，绝不为炫技指标挤压高频刚需。
2. **懒加载与本机 IP 反风控底线（Lazy Scrape & Quota Safety）**：所有非官方 API 的网页公开信号（`Most Replayed` 热力曲线、Storyboard 雪碧图、`SponsorBlock`）**严禁在列表扫描阶段批量并发抓取**，一律限制在单视频精拆时按需懒加载并写入 SQLite 缓存，且无数据时必须优雅降级。
3. **拒绝黑盒伪指标，数据诚实呈现（Evidence Over Heuristics）**：不迷信易误判的启发式总分（如靠低帧率雪碧图像素直方图给制作难度打 0--100 分），也不把“语速越快越好”“第二人称越多越好”当绝对教条；指标只提供客观事实与高亮线索，最终审美判断留给人与完整上下文模型。
4. **克制锋利，坚守 100% 本地优先（Scope Discipline）**：不维护跨端浏览器扩展、不手搓重型多轨 DAW 编辑器、不做复杂云端双向同步、不用桌面端硬扛 7x24 云爬虫职责。

---

## 2. 架构与产品审计：保留、修正与排雷清单

### 2.1 拍板重仓的七大高 ROI 能力
- **`Cmd+K` 三合一万能直达入口（提前至 Stage 1）**：原生支持粘贴任意 YouTube 视频链接、短链、11 位 `video_id` 或 `@handle`，花 `1--3 点` 配额秒出完整基线与拆解。
- **全片上下文 + 零配额信号释放（提前至 Stage 1）**：解除 `prompt_builder.rs` 的 `4,200` 字符硬截断、零网络请求解析简介官方 Chapters、从已有热评中自动挖掘“观众追问/痛点矿脉”与“时间戳锚点”、补齐收藏一句话笔记与选题状态。
- **Creator Lab & Watchlist 主动巡检（Stage 2 核心）**：把“关注作者”升级为真正的对标同行雷达——一键拉新（近期新作流速周报）、近 50 期长片清洗、`Top 20% vs Bottom 20%` 控制变量对照、近 20 期封面视觉墙、固定栏目/标题模板聚类、新锐频道当代破圈拐点，以及 **`My Channel` 个人频道对标模式**。
- **`Most Replayed` 真实留存波峰绑定逐字稿（Stage 2 核心）**：定位观众真实回看最多的 Top 3 时间窗并与原话、评论时间戳交叉印证，直接注入 AI 拆解与叙事蓝图。
- **多片横向对比简报 + Headless CLI 引擎（Stage 2 收口）**：多选 2--5 条同主题爆款生成「跨片横向对比选题简报」，并通过轻量 CLI（输出干净 JSON / Markdown，后续薄包 stdio Local MCP）无缝接入外部写作/脚本/视频制作管线。
- **`180px` 信息流封面 × 标题盲测沙盒（Stage 3）**：把本地封面草稿与候选标题混排进真实爆款网格同屏盲测，低成本校验真实点击竞争力。
- **右栏轻量留存联动条 + 原子级爆款元件库（Stage 3）**：在右侧拆解台轻量叠加 `Most Replayed` 热度条与 Storyboard 悬停帧，一键剪藏 Hook / 标题母版 / 封面骨架 / 高留存片段并单向导出 Markdown/JSON。

### 2.2 工程暗坑与信噪比排雷表（避免高成本低回报）

| 原始设想 | 经核实的技术暗坑或实战信噪比问题 | 修正后的落地方案 |
| :--- | :--- | :--- |
| **用 Storyboard 像素分类算 `ImitabilityScore (0..100)` 并进中栏 `FilterSpec` 过滤** | ① **架构自相矛盾**：铁律规定列表扫描期严禁批量抓 Storyboard，列表卡片根本没有雪碧图和字幕可供实时过滤；② **实战高误判**：5--10 秒一帧的 `160x90` 色彩直方图会把快节奏 B-roll/数据动效拆解片误判成重资产外景实拍。 | **取消黑盒 0--100 分与列表像素过滤**。仅在单视频精拆/Prompt 层提供轻量「制作形态提示标签」（基于标题/简介信号与人工/AI 复核标记）；Storyboard 回归单纯的“全片视觉版块预览帧”用途。 |
| **用 `PacingTelemetry` 词频打分指导开场写作** | 语速快慢、`You vs I` 比例并非所有好视频的通用定律，顶级叙事博主常以慢节奏第一人称开场（`"Three months ago, I noticed..."`），过度强调易学成生硬营销号腔。 | 保留极轻量的离线统计作为**中性参考面板**，不参与综合排序打分；在 Prompt 与拆解模板中重点强化**前 15 秒 Click-to-Hook 标题承诺兑现校验**。 |
| **将 `SponsorBlock` 纯度作为核心结构信号** | Outspike 聚焦 500--50K 低粉黑马，这类小号在 `SponsorBlock` 众包数据库中的覆盖率极低，大量视频无记录。 | `SponsorBlock` 降级为**“有则标注、无则静默跳过”的附属信号**；优先零请求解析视频 `description` 中的**官方 Chapters 时间戳**（覆盖率极高，立即可用）。 |
| **仅匹配旧字段 `heatMarkerRenderer` 获取重播曲线** | YouTube 已将热力图迁移至 `ytInitialData` -> `frameworkUpdates` -> `macroMarkersListEntity`（`MARKER_TYPE_HEATMAP`），单路径解析会大面积返回空；批量抓 HTML 会触发本机 IP `HTTP 429` 风控。 | 解析器双路径兼容 `macroMarkersListEntity` 与 `heatMarkerRenderer`；严格限制单视频精拆时懒加载并落盘缓存；无官方曲线时用“评论时间戳聚类 + 官方 Chapters”兜底。 |
| **将 `BeatRecipe` 做成按秒硬填空的死板句式模板** | 按秒锁死话术与修辞极易催生“套壳腔 / AI 翻译腔”，脱离创作者个人表达风格。 | 重构为 **`StoryBlueprint`（分幕叙事意图蓝图）**：记录每幕心理意图、时间占比参考、真实留存波峰/评论爆发证据与视觉载体类型，不锁死逐字话术。 |
| **回溯百万粉大 V 当年 `1K -> 50K` 起号作** | API 无历史订阅快照、长尾考古流量污染早期数据，且 3--5 年前起号节奏已过时。 | 聚焦**近 6--12 个月建号（或首条长片在 12 个月内）、当前订阅 3K--50K 的新锐频道**，定位其首条突破前期中位数 `5x+` 并抬升后续基线的**当代破圈拐点作**。 |
| **桌面端定时巡检封面/标题改版（`Packaging Changelog`）** | 桌面非 7x24 云服务，必然漏掉发片前 12 小时最关键的 YouTube `Test & Compare` 换图窗口；对成长期自媒体而言，学赢家最终定稿规律远比事后追踪改字收益高。 | **移出主线三阶段，降级为 Deferred Backlog**；未来仅按需作为独立可选增强项评估，绝不牺牲 100% 本地零云端承诺。 |

### 2.3 明确不做的边界
- **不做浏览器扩展**：以 `Cmd+K` 原生粘贴 URL / `@handle` 覆盖 90% 跨页面收集场景。
- **不做重型全屏四轨 DAW 拉片器**：优先数据提取、右栏轻量联动条与外部工作流衔接。
- **不做复杂双向笔记同步**：本地 SQLite 为唯一真源，仅提供干净单向 Markdown / JSON 导出。

---

## 3. 核心能力与数据挖掘规格（按创作闭环设计）

### 3.1 日常直拆入口、完整上下文与个人复盘笔记（Stage 1）
1. **`Cmd+K` 三合一万能直达路由**：
   - 普通关键词：保持现有行为（本地即时过滤，按 `Enter` 发起全网黑马扫描）；
   - YouTube 视频链接（`youtube.com/watch?v=...`、`youtu.be/...`、`youtube.com/shorts/...` 或裸 11 位 `video_id`）：消耗 `1--3 点` 配额拉取该视频详情、所属频道信息与近 15 期长片基线，核算真实异常倍数后直接选中推入右侧拆解台（不受赛道语言或订阅上限硬拦截，允许学习任意量级标杆视频）；
   - 频道主页链接（`youtube.com/@handle`、`youtube.com/channel/UC...`）或裸 `@handle`：直接解析频道并加载其近期长片列表（Stage 2 上线后直达 Creator Lab 完整档案视图）。
2. **完整叙事上下文释放（0 额外 API 配额）**：
   - **官方 Chapters 解析**：纯 Rust 正则解析 `VideoOutlier.description`（兼容 `0:00`、`00:00`、`1:02:05` 及前置/后置时间戳格式），产出有序 `Vec<VideoChapter>`，在拆解台与 AI Prompt 中呈现完整章节骨架；
   - **解除 `4,200` 字符硬截断**：升级 `crates/outspike-core/src/prompt_builder.rs`，默认输出全量时间轴逐字稿（按章节自动分段标注），并提供可选上下文上限配置（如 `Full` / `Compact 12K`），确保 15--30 分钟深度视频的中段转折与结尾闭环完整保留。
3. **评论区双轨矿脉挖掘（0 额外 API 配额，复用已拉取热评）**：
   - **时间戳锚点聚类（`CommentTimeAnchor`）**：提取评论中的 `MM:SS` / `H:MM:SS` 引用，按 10 秒桶聚合观众自发高亮的高赞反应；
   - **观众追问与未满足需求提取（`AudienceDemandSignal`）**：识别带疑问句、追问扩展（`how do you / what about / can you make / 怎么 / 能不能讲 / 漏了`）及高回复争议评论，直接提炼为“下一期选题切入点与差异化爽点清单”，自动注入拆解台与 AI Prompt。
4. **一句话学习笔记与选题推进状态**：
   - 在拆解台为任意视频提供极轻量的**一句话复盘备注**与状态标签（`To Study 待拆解` / `Adaptable 可改编` / `Produced 已制作`），并支持在收藏页按状态筛选，避免收藏夹堆积失忆。

### 3.2 Creator Lab、Watchlist 主动巡检与“我的频道”对标（Stage 2）
补齐 v1.0 最大短板，将 `ChannelWatchlist` 进化为真正可复用的**标杆作者研究台**：
1. **Watchlist 主动拉新周报**：
   - 用户点击“刷新关注作者”时，对 `watched_channels` 逐频道以 `1--2 点` 配额拉取最新上传列表与批量视频详情（同样走 24h SQLite 缓存防浪费）；
   - 聚合展示标杆同行近 7--30 天新发长片，按**日均流速（`views_per_day`）**与**相对该作者中位数倍数**排序，第一时间捕捉同行刚起飞的新选题。
2. **单作者深度建档（Creator Lab，每频道约 `2--4 点` 配额）**：
   - 拉取目标频道近 `50` 期上传并补齐详情，执行**严格样本清洗**：剔除 `<180s` Shorts、发布不足 `7 天` 未定型冷启动新片、以及赞播比 `<0.15%`（且点赞未隐藏）的疑似买量视频；
   - **`Top 20%` vs `Bottom 20%` 控制变量对照**（要求有效长片 `>= 10` 期）：量化两组在平均时长甜点、标题长度与结构特征（数字/问号/否定警示/括号补充）、更新间隔与爆款率（`>2x` 中位数占比）上的显著差异；
   - **同作者近 20 期封面视觉墙（Channel Packaging Wall）**：按播放量或发布时间排布作者近 20 期封面 + 倍数徽章，肉眼 10 秒洞察其视觉识别系统（字体、配色、主体构图）；
   - **可复用栏目 / 标题母版聚类（Repeatable Series）**：通过标题前缀/n-gram 骨架相似度聚类作者反复稳定复用的常青栏目公式；
   - **当代破圈拐点作定位**：针对建号（或首条长片）在 12 个月内、订阅 `<= 50,000` 的新锐频道，标记首条跃升至前期中位数 `5x+` 并抬升后续基线的拐点视频。
3. **`My Channel` 个人频道对标模式**：
   - 允许在设置或侧边栏绑定 1 个自己的 YouTube 频道 `@handle`，复盘自己近 15--50 期真实中位数、哪些选题跑赢了自己的基线，并与标杆同行直观对照时长、更新频率和封面视觉密度。

### 3.3 真实留存信号与轻量参考指标（Stage 2）
仅在用户点开单条视频精拆或通过 CLI 请求单视频法医包时按需触发，严格遵守懒加载与优雅降级原则：
1. **`Most Replayed` 归一化热力曲线**：
   - 经三级代理（`ureq 3`）提取播放页 `ytInitialData` 中的 `macroMarkersListEntity`（兼容 `heatMarkerRenderer` 回退），还原 100 桶 `intensity_score_normalized (0.0..=1.0)`；
   - 自动检出 **Top 3 留存波峰时间窗（`RetentionPeakWindow`）**，并与对应时间段的 `TranscriptSegment` 逐字稿、官方章节名、评论时间戳锚点直接绑定，一次性呈现“为什么观众在这里反复回看”。
2. **可选增强信号（无数据零报错）**：
   - **`SponsorBlock` 标记**：按需查询开源社区标记，仅在有数据时显示恰饭切入位置与有效干货占比；
   - **本地 `PacingTelemetry` 参考面板**：纯 Rust 离线基于 `Vec<TranscriptSegment>` 计算前 45 秒与正片语速（英文 `WPM` / 中日韩 `CJK chars/min`）、数字实证密度与停顿节奏，作为客观参考展示，不作为绝对优劣打分；
   - **Storyboard 规格解析**：按需解析 `playerStoryboardSpecRenderer`，为 Stage 3 悬停预览帧提供坐标与切图元数据。

### 3.4 多片横向对比简报与 Headless CLI / Local MCP（Stage 2）
打通“本地情报库 -> 外部 AI 写稿/做封面/生成视频管线”的最后一公里：
1. **多片横向对比选题简报（Multi-Video Topic Compare）**：
   - 支持在中栏网格或收藏夹勾选 2--5 条同主题爆款视频，一键汇总为结构化横向对比包：并排展示各自标题/封面策略、前 45 秒开场钩子、官方章节骨架、留存波峰核心论点，以及所有视频评论区聚合出的**观众共同未满足痛点**，直接用于敲定自己下一期视频的差异化角度。
2. **极轻量 Headless CLI（优先落地，预留 stdio Local MCP）**：
   - 在 Workspace 中新增仅链接 `outspike-core` 与 `outspike-storage` 的无 GUI 入口（例如 `outspike-cli` 或子命令模式），零窗口初始化开销，直接读写同一份本地 SQLite 数据库与加密密钥库，向 stdout 输出干净 JSON 或 Markdown：
     - `outspike inspect <video-url-or-id> [--json | --md]`：返回完整异常基线、官方 Chapters、全量逐字稿、`Most Replayed` 波峰、评论痛点与时间戳锚点、`PacingTelemetry`；
     - `outspike channel <handle-or-url> [--json | --md]`：返回 Creator Lab 的 `Top 20% vs Bottom 20%` 对照、固定栏目聚类、破圈拐点与近 20 期清单；
     - `outspike compare <id1> <id2> [...] [--json | --md]`：输出多片横向对比选题简报；
     - `outspike blueprint <video-url-or-id> [--json | --md]`：输出 **`StoryBlueprint` 叙事意图契约**（按章节与留存波峰划分各幕心理意图、时长预算占比、视觉证据载体与观众痛点清单，模型预留 `platform: "youtube"` 字段以备未来扩展 B站等平台）；
     - `outspike atoms search [--kind ...] [--tag ...]`：检索本地沉淀的原子爆款元件与复盘笔记。
   - 待 CLI 契约在实际创作工作流中稳定后，薄包一层标准 `stdio` Local MCP Server 暴露同一套只读/查询工具集。

### 3.5 包装实战与原子元件沉淀（Stage 3）
1. **`180px` 信息流封面 × 标题盲测沙盒（Feed Shadow-Boxing）**：
   - 在中栏工作台提供轻量 `Test My Draft` 模式：选择本地封面草稿（PNG/JPG，经 `BoundedImageCache` 下采样加载）并输入 1--2 个候选标题，伪装成标准视频卡片随机混排进当前赛道的真实高倍爆款网格，支持一键打乱位置、切换明暗主题、切换常规尺寸与 `180px` 紧凑手机信息流视角。
2. **右栏渐进式留存与视觉联动条（Progressive Film-Study Strip）**：
   - 在右侧拆解台 `Transcript` 标签页顶部增加一条紧凑的 120Hz 联动条（严格遵守 `Zero-Green` 配色，使用 Cobalt Blue / Sky Cyan / Amber 语义色）：绘制 `Most Replayed` 100 桶曲线、章节分割刻度与评论时间戳热点；鼠标悬停即时浮现对应 Storyboard 预览帧（经 `BoundedImageCache` 管理）与评论原话，点击即定位下方逐字稿并可一键剪藏。
3. **原子级爆款元件库（Atomic Swipe Library）**：
   - 支持在拆解台一键剪藏 4 类结构化原子元件至本地 SQLite 并单向导出干净 Markdown / JSON：
     - `hook`：前 15--45 秒黄金开场原话 + 心理切入标签 + 原片倍数；
     - `title_formula`：去名词化标题填空母版 + 关联已验证爆款样本；
     - `thumbnail_frame`：`180px` 下表现优异的封面截图 + 视觉构图笔记；
     - `peak_clip`：精确绑定 `start_sec..end_sec` 的高留存/高共鸣片段与视觉叙事手法备注。

### 3.6 全时效最新爆款、分组频道热榜与工具无关素材档案（Stage 4）
在前三阶段打通“低粉黑马发现 + 作者建档 + 单片/多片精拆 + 包装沙盒 + 元件库”的基础上，补齐**“第一时间捕捉全网与垂直频道最新/近期爆发题材”**以及**“完全工具无关（Tool-Agnostic）的上游高密度情报交付”**，无论下游采用何种叙事方法论、AI 工具、配音或渲染引擎均能直接消费：
1. **小时级爆发度量与双模式赛道雷达**：
   - 核心模型 `VideoOutlier` 补齐向后兼容的 `age_hours` 与 `views_per_hour (VPH)`（解除 `<24h` 新片被 `age_days.max(1.0)` 压平的失真，精准浮出发布 1--72 小时内急速起飞的爆款）；
   - 赛道包扫描窗从现有 `30d / 90d / 180d / 365d` 向下补齐 **`24h (今日) / 5d / 7d / 14d`**，并将短窗口直接透传至 YouTube API `publishedAfter`（不再仅对 90 天旧池做本地过滤）；
   - 在赛道工作台提供一键切换的双模式预设（各自保持独立筛选状态，互不污染）：
     - **低粉黑马模式（默认）**：`<= 50K` 订阅 + `>= 3.5x` 倍数 + `30d / 90d` -> 专挖可复制的小号结构与包装；
     - **最新爆款模式（新增）**：`24h / 5d / 7d` 短窗 + 开放订阅上限（`<= 100K / 不限`）与倍数下限（`>= 1.5x / 不限`）+ 按 `VPH 飙升 / 日均流速 / 总播放量` 排序 -> 第一时间捕获 AI、计算机、App、创业、商业等高时效赛道的新题材。
2. **分组垂直频道热点雷达与 0 配额 RSS 快扫**：
   - 为 `watched_channels` 增加轻量分组字段 `group_name`（向后兼容旧数据，未分组默认归入 `Ungrouped`），支持按主题维护多个源频道池（例如 `AI & Dev`、`Indie App & 赚钱`、`创业 & 商业拆解`）以及 TXT / JSON 批量导入导出 `@handle` 与频道链接；
   - Watchlist 热榜时间窗扩展为 **`今日(24h) / 5日 / 7日 / 30日 / 全部`**，排序支持 **`VPH 小时飙升` / `日均流速` / `频道倍数` / `总播放量`**；
   - 时长过滤升级为可选开关（`仅长片 >=180s` / `含短片 >=60s` / `全部含 Shorts`），单频道深度拉取上限从 `15` 扩至 `50`（`playlistItems.list(50)` 仍仅消耗 1 点配额），并支持一键强制绕过缓存获取实时播放量；
   - 新增**「0 配额官方 RSS 今日快扫」**通道：先经三级代理拉取 YouTube 免费官方频道 RSS（`https://www.youtube.com/feeds/videos.xml?channel_id=...`，0 配额，返回最新 15 条视频 ID 与发布时间），再用 `videos.list` 批量查实时播放量（50 条视频 = 1 点配额），监控 50 个频道刷一次今日热榜仅耗约 `15` 点配额，支持高频刷新零配额焦虑。
3. **工具无关「原始素材档案（Source Dossier）」与完备 Headless CLI**：
   - 坚守**工具无关原则**：不硬绑定任何特定下游叙事模板、Agent 平台或视频渲染器；新增纯粹、高密度、零话术绑架的 `Source Dossier`（MD / JSON）导出，打包硬指标（含 `VPH` 与倍数）、从视频简介自动提取的**提及产品/工具/参考外链清单**、官方 Chapters、按章切分的全量逐字稿、`Most Replayed` Top 3 留存波峰原话以及评论区观众追问与争议矿脉（同样支持 2--5 条跨源合并事实档案）；
   - 在 `outspike-cli` 补齐发现层命令（`watchlist hot`、`scan`、`dossier`），与既有 `inspect / channel / compare / blueprint / atoms search` 组成端到端无头发现与情报输出管道。

### 3.7 数据挖掘准确率跃升与产品形态精雕（Stage 5）
基于 Stage 4 实测暴露的 3 个真实数据挖掘失真点与产品认知断层（短窗 `search.list` 仍用 `order=relevance`、`>= 1.5x` 累计中位数门槛误杀刚发 `<7d` 的高 VPH 新热片、纯长句种子词导致低粉与短窗召回偏窄，以及 `>20min` 长片缺失与模式扫描语境不够透明），Stage 5 从**检索精度/召回率**与**创作者工作台产品形态**双轨深化：
1. **双引擎检索策略与相对流速度量（Data Mining Precision & Recall）**：
   - **`search.list` 模式感知排序（`relevance` vs `viewCount`）**：`低粉黑马` 模式维持 `order=relevance` 保护小号不被百万大 V 挤出 Top 50；`最新爆款` 模式在 `24h / 5d / 7d / 14d` 短窗下切换 **`order=viewCount`**，直接抓取该时间窗内真实播放量领先的 Top 50 长片；
   - **消除 `<7d` 新热片的累计中位数误杀 + 引入相对流速倍数（`velocity_multiplier`）**：
     - 将「最新爆款」模式默认 `min_multiplier` 调整为 **`不限 (0.0)`**（API 阶段全量计算并保留真实 15 期中位数，不再因“12 小时新片累计播放尚未追平 60 天老片中位数”而误杀刚起飞的超级热片；下拉仍保留 `>= 1.5x` 供本地收紧）；
     - 新增向后兼容的 **`velocity_multiplier`（相对流速倍数）**：用当前视频的真实 `VPH` 对比该频道近 15 期长片中位日均/小时流速（而非只比累计总播放），让刚发 6--24 小时的高流速大中号新片也能拥有公平的异常倍数度量；
   - **种子词双层配比与 `>20min` 深度长片支持**：
     - `低粉黑马` 内置赛道包重构为**「高纯度句式钩子 + 中等颗粒度细分主题词」双层混合配比**（既防百万大号霸榜，又大幅减少因标题没套用固定句式造成的漏片）；
     - `最新爆款` 专属种子词重构为适配 `order=viewCount` 的 **1--3 词高召回赛道主题词**（覆盖 AI / 计算机 / App / 创业 / 商业等全 9 大赛道）；
     - 放开可选 `含 >20min 深度长片` 开关（`include_long`），不再漏掉 20--45 分钟深度技术拆解与商业访谈爆款；
   - **Stage 4 Top-N 高 VPH 频道配额智能护栏**：在 `不限订阅` 模式下，优先按候选 `VPH` / 播放量对前 `45` 个独立频道拉取近 15 期基线，既确保头部热片 100% 拥有准确中位数，又把单次扫描配额稳定锁在 **~650--700 点**区间。
2. **预置垂直频道种子库与发现反哺闭环（Curated Seed Watchlist Loop）**：
   - 将人工筛选核验的 **5 大主题分组、80 个高信噪比垂直频道**（见 [CURATED_WATCHLIST_CHANNELS.md](CURATED_WATCHLIST_CHANNELS.md) 与 [curated_watchlist_channels.json](curated_watchlist_channels.json)）作为内置可选「精选频道种子包」接入 Watchlist 导入弹窗，支持按分组勾选一键导入并与 Step 4.2 的 **0 配额官方 RSS 快扫** 形成完整闭环——彻底摆脱 `search.list` 关键词盲区；
   - 支持在任意扫描结果（中栏网格/多选对比栏）一键**「批量加入观察分组」**，并在 Watchlist 侧对长期停更、高占比 Shorts 或疑似买量高发频道给出轻量信噪比提示，帮助创作者把源频道池越养越准。
3. **产品形态与创作者工作台精雕（Product Craft & Ergonomics）**：
   - **模式专属语境提示与数据新鲜度透明化**：中栏在「低粉黑马 / 最新爆款」模式切换后展示紧凑的模式语境与缓存新鲜度徽章（明确区分“当前展示为 90d 低粉合并池” vs “最新 7d/24h 短窗实扫结果”），并提供一键「按当前模式/窗口实扫」行动按钮，彻底消除用户对“切模式要不要重扫、眼前是不是旧缓存”的认知模糊；
   - **扫描前配额透明预估**：按钮提示与确认态直接给出本次扫描预估配额（例如 `~660 点 · 剩余 9,340 点` 或 `0 点（命中本地缓存）`），支持按赛道包单独启用/暂停单条种子词以精细控配额；
   - **封面墙 / 高密度情报榜单双视图（Grid vs Compact Table）**：在中栏新增 120Hz 虚拟化紧凑排行榜视图开关，一屏同时对比 15--20 条视频的微缩封面、标题、`VPH`、相对流速倍数、总播放、频道订阅与发布小时数，大幅提升每日选题初筛效率（严守 `BoundedImageCache`、Zero-Green 与现有控件高度 token）。

---

## 4. SQLite 增量存储模型（`outspike-storage` Schema v2）

保持与现有 6 张表 100% 向后兼容，通过幂等 `CREATE TABLE IF NOT EXISTS` 扩展以下 4 张高内聚新表（不引入死表，远期 Backlog 功能不提前建表）：

```sql
-- 7. 单视频个人学习笔记与选题推进状态（Stage 1）
CREATE TABLE IF NOT EXISTS video_study_notes (
    video_id            TEXT PRIMARY KEY,
    workflow_status     TEXT NOT NULL DEFAULT 'to_study', -- 'to_study' | 'adaptable' | 'produced'
    takeaway_note       TEXT NOT NULL DEFAULT '',
    tags_json           TEXT NOT NULL DEFAULT '[]',
    updated_at_unix     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_study_notes_status ON video_study_notes(workflow_status, updated_at_unix DESC);

-- 8. 单视频高维法医扩展信号缓存（Stage 1/2，按需懒加载落盘）
CREATE TABLE IF NOT EXISTS video_forensics_ext (
    video_id            TEXT PRIMARY KEY,
    chapters_json       TEXT,               -- Parsed official chapters from description / player
    comment_insights    TEXT,               -- Timestamp anchors + audience demand / question clusters
    heatmap_json        TEXT,               -- 100-bucket normalized Most Replayed curve & top peak windows
    storyboard_spec     TEXT,               -- Parsed storyboard template & frame grid metadata
    sponsor_segments    TEXT,               -- Optional SponsorBlock segments JSON (nullable)
    pacing_json         TEXT,               -- Offline PacingTelemetry reference metrics
    production_hints    TEXT,               -- Lightweight production style hints (no black-box 0..100 score)
    fetched_at_unix     INTEGER NOT NULL
);

-- 9. 标杆作者 Creator Lab 档案与“我的频道”对标缓存（Stage 2）
CREATE TABLE IF NOT EXISTS channel_dna_profiles (
    channel_id          TEXT PRIMARY KEY,
    channel_handle      TEXT NOT NULL,
    channel_title       TEXT NOT NULL,
    is_self_channel     INTEGER NOT NULL DEFAULT 0,
    subs                INTEGER NOT NULL DEFAULT 0,
    sample_count        INTEGER NOT NULL DEFAULT 0,
    median_views        INTEGER NOT NULL DEFAULT 0,
    contrast_json       TEXT NOT NULL,      -- Top 20% vs Bottom 20% controlled comparison metrics
    series_clusters     TEXT NOT NULL DEFAULT '[]', -- Detected repeatable title/format series clusters
    inflection_video_id TEXT,               -- Contemporary breakout inflection video if detected
    recent_uploads_json TEXT NOT NULL DEFAULT '[]', -- Cleaned recent 50 longform uploads for wall & watchlist sync
    last_synced_unix    INTEGER NOT NULL,
    updated_at_unix     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_channel_dna_self ON channel_dna_profiles(is_self_channel);

-- 10. 原子级爆款元件库（Stage 3，预留 platform 字段）
CREATE TABLE IF NOT EXISTS swipe_atoms (
    id                  TEXT PRIMARY KEY,
    platform            TEXT NOT NULL DEFAULT 'youtube',
    atom_kind           TEXT NOT NULL,      -- 'hook' | 'title_formula' | 'thumbnail_frame' | 'peak_clip'
    source_video_id     TEXT,
    source_channel      TEXT,
    niche_pack_id       TEXT,
    start_sec           REAL,
    end_sec             REAL,
    title_or_template   TEXT NOT NULL,
    content_body        TEXT NOT NULL,
    takeaway_note       TEXT NOT NULL DEFAULT '',
    tags_json           TEXT NOT NULL DEFAULT '[]',
    outlier_multiplier  REAL,
    created_at_unix     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_swipe_atoms_kind ON swipe_atoms(atom_kind, created_at_unix DESC);

-- 11. Cmd+K 最近直拆与搜索历史（Stage 2.1，解决未收藏视频/频道/关键词“一次性消失”问题）
CREATE TABLE IF NOT EXISTS recent_lookups (
    lookup_key          TEXT PRIMARY KEY,   -- 'video:<id>' | 'channel:<cid>' | 'keyword:<norm>'
    lookup_kind         TEXT NOT NULL,      -- 'video' | 'channel' | 'keyword'
    target_value        TEXT NOT NULL,      -- video_id / channel_id or @handle / raw keyword
    display_label       TEXT NOT NULL,      -- video title / channel title (@handle) / keyword
    meta_subtitle       TEXT NOT NULL DEFAULT '',
    last_used_unix      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_recent_lookups_used ON recent_lookups(last_used_unix DESC);

-- 12. 追踪频道分组扩展（Stage 4.2，通过 PRAGMA table_info 幂等迁移，100% 向后兼容）
-- ALTER TABLE watched_channels ADD COLUMN group_name TEXT NOT NULL DEFAULT '';
-- CREATE INDEX IF NOT EXISTS idx_watched_channels_group ON watched_channels(group_name, added_at_unix DESC);
-- 注：VideoOutlier 新增的 age_hours / views_per_hour 字段采用 #[serde(default)] 兼容既有 cached_outliers JSON 缓存。
```

---

## 5. 分步执行路线（5 Stages / 15 个可独立验收切片）

每个子步骤都保证**独立可编译、独立有测试、独立可用**，按“最快反哺真实自媒体创作”顺序推进：

### Stage 1：打通日常直拆入口与完整叙事上下文（已完成 `[DONE]`）

- **[DONE] Step 1.1 -- 全量章节上下文与评论需求矿脉（`outspike-core` + `src/`）**
  - 已落地简介官方 Chapters 解析器（0 网络请求，同时将 API 拉取的简介保留上限由 `320` 扩至 `5,000` 字符）；
  - 已解除 `prompt_builder.rs` `4,200` 字符正片截断，支持 `Full Script / Compact 12K` 切换并按章节分段输出完整逐字稿；
  - 已落地评论双轨本地提取（10 秒时间戳热点 + 观众追问/遗漏争议/催更选题），同步注入拆解台卡片与 4 套双语 AI Prompt。
- **[DONE] Step 1.2 -- 一句话学习笔记与选题推进状态（`outspike-storage` + `src/`）**
  - 已落地 `video_study_notes` 表与 CRUD；
  - 已在右侧拆解台落地一句话笔记条与 `待拆解 / 可改编 / 已制作` 三态胶囊（写笔记/改状态自动收藏防丢，并自动注入 AI Prompt）；
  - 已在「已收藏视频」视图落地状态筛选条、卡片状态徽章，并**豁免 `50K 订 / 3.5x 倍数` 发现期过滤阈值**（收藏的大号标杆视频永不被默认筛选隐藏，且支持搜索个人复盘笔记）。
- **[DONE] Step 1.3 -- `Cmd+K` 三合一万能直达入口（`outspike-core` + `src/`）**
  - 已实现视频链接/短链/11 位 ID、频道链接/`@handle`/`UC...` 与普通关键词三合一解析器（规避 11 字母普通英文词误判）；
  - 已落地单视频 2--4 点配额直拆（自动补全近 15 期基线、豁免赛道筛选上限并自动展开拆解台）及 `@handle` 频道近期长片直扫。

### Stage 2：补齐“学优秀作者”、`Cmd+K` 归宿闭环、真实留存曲线与下游生产闭环

- **[DONE] Step 2.1 -- Creator Lab、Watchlist 主动拉新、`Cmd+K` 归宿闭环与 `My Channel` 对标**
  - 已补齐 `Cmd+K` 三类探索归宿闭环：`recent_lookups` 表与左侧「最近直拆 / 历史」视图（保留近 20 条，24h 缓存 0 配额一键回看）、Watchlist 频道卡片点击直达 Creator Lab 专属页（豁免 50K 发现上限），以及关键词突击横幅 `+ 存为赛道包` 一键转正并迁移已命中视频；
  - 已落地 `channel_dna_profiles` 表与单作者近 50 期长片清洗管线（剔除 `<180s` Shorts、`<7d` 冷启动与 `<0.15%` 疑似买量，并在 UI 透明呈现清洗明细）；
  - 已实现 `Top 20% vs Bottom 20%` 控制变量对照（`>= 10` 期成熟长片）、EN/CJK 可复用栏目与标题母版聚类、以及新锐频道（`<= 50K` 订、12 个月内）当代破圈拐点作定位；
  - 已升级 Watchlist 一键主动巡检关注作者近期新作周报（批量省配额拉取、更新实时订阅与中位数、支持 `全部 / 近30天周报 / 近7天新作` 与 `日均流速 / 频道倍数` 切换）；
  - 已上线 `CreatorLabView`（含 `BoundedImageCache` 管理的近 20 期封面视觉墙、排序切换与对照矩阵）、Inspector 一键跳转「作者档案」以及侧边栏/设置双入口 `My Channel` 个人频道绑定对标。
- **[DONE] Step 2.2 -- `Most Replayed` 留存波峰与轻量参考信号**
  - 已实现单视频按需懒加载解析器（`crates/outspike-core/src/retention.rs`）：双路径 `Most Replayed` 热力曲线（`macroMarkersListEntity` + `heatMarkerRenderer` 回退）与 Top 3 留存波峰自动绑定逐字稿/章节/评论时间戳、可选 `SponsorBlock`（无数据静默跳过）、`playerStoryboardSpecRenderer` 规格与帧坐标解析、本地离线 `PacingTelemetry`（EN `WPM` / CJK `字/分` + 前 15 秒 Click-to-Hook 兑现摘录）及轻量制作形态提示标签；
  - 已落地 SQLite `video_forensics_ext` 持久化缓存与单次播放页 HTML 复用管线（覆盖无热力图、SponsorBlock 404 及 HTTP 429 网络失败优雅降级测试）；
  - 已将留存波峰原话、节奏参考、可选 `SponsorBlock` 干货占比与制作形态提示自动注入 `prompt_builder.rs` 与右侧法医拆解台（含 32 柱热力微缩条、波峰原话卡片与点击直跳逐字稿）。
- **[DONE] Step 2.3 -- 多片横向对比选题简报 + Headless CLI（预留 MCP）**
  - 已在 `crates/outspike-core/src/briefing.rs` 落地多片横向对比引擎（`2--5` 条视频并排硬指标、共性标题/制作形态矩阵、分片前 45 秒钩子/章节/留存波峰对照、跨片未满足评论痛点聚合、Markdown 简报与 AI 差异化定题指令）以及含 `platform: "youtube"` 预留字段的 `StoryBlueprint` 分幕心理意图蓝图（不锁死逐字台词）；
  - 已在 `crates/outspike-storage` 幂等落盘 `swipe_atoms` 表并补齐单视频/频道本地缓存查询、`video_study_notes` + `swipe_atoms` 检索与通用 `.md` / `.json` 下载导出；
  - 已新增零 GPUI、零 Tokio 独立工作区 Crate `crates/outspike-cli`（与桌面端共享 SQLite、`settings.json` 与加密 API Key，干净 `stdout` + `ExitCode`），交付 `inspect`、`channel`、`compare`、`blueprint`、`atoms search` 5 个子命令（默认优先本地缓存，支持 `--json | --md`、`--offline`、`--refresh`、`--prompt`）；
  - 已在桌面端中栏卡片落地 `2--5` 条勾选控件（保持 16:9 封面尺寸与既有布局测试 100% 不变）及顶部轻量对比行动条，支持 0 额外配额一键复制 Markdown 简报 / AI 差异化定题指令，以及一键导出 `.md` / `.json` 至下载目录；
  - （Local MCP 按路线图后置，待 CLI JSON/Markdown 契约在实战工作流跑稳后薄包一层 `stdio` Server）。

### Stage 3：包装实战沙盒与长期素材资产收割（已完成 `[DONE]`）

- **[DONE] Step 3.1 -- `180px` 信息流封面 × 标题盲测沙盒**
  - 已在中栏工作台落地 `Test My Draft / 盲测草稿` 沙盒控制条：支持通过系统原生文件选择器导入本地 PNG/JPG/WebP 封面草图（绑定 `RadarGridView` 的 `BoundedImageCache`，换图/清除即时回收 GPU 纹理零泄漏）、输入 1--2 个候选标题做同屏 A/B 盲测，并支持确定性洗牌换位、`180px` 手机小图固定宽网格（`178x100` 16:9 比例）、`Blind Mask` 盲测伪装以及一键明暗主题切换；已补齐单元与 `#[gpui_kit::test]` 无头 UI 回归测试。
- **[DONE] Step 3.2 -- 右栏渐进式留存与 Storyboard 悬停联动条**
  - 已在 `outspike-storage` 扩展 Storyboard 雪碧图磁盘缓存路径与三级代理懒拉取，并在 `src/image_cache.rs` 落地后台线程按坐标精确裁切帧与独立限流 `BoundedImageCache::storyboard_frames()`；
  - 已将右侧拆解台 `Script` 标签顶部的留存区升级为 40 槽 120Hz 渐进式留存曲线 + 官方章节刻度 + 评论时间戳热点联动条（严守 `Zero-Green` 语义色），悬停即按需展示 Storyboard 对应画面帧、章节、口播原话与评论锚点，点击联动跳转下方逐字稿；已补齐裁切单测与无头 UI 测试。
- **[DONE] Step 3.3 -- 原子级爆款元件库（Atomic Swipe Library）**
  - 已在 `outspike-core` 补齐标题自动挖空母版生成器（`suggest_title_formula_template`）与元件 ID 生成器，在 `AppStore` 完成 `swipe_atoms` 冷启动水合、增删改查、0 配额原片回跳及 `.md` / `.json` 下载导出；
  - 已落地独立中心视图 `SwipeLibraryView`（含 4 类元件筛选、标签胶囊、关键词检索、封面骨架缩略图 `BoundedImageCache` 预览、二次确认删除及干净单向导出）、`BC-07` 合规剪藏/编辑弹窗 `SwipeAtomEditorFormView`，以及右侧拆解台头部下拉、黄金开场区、留存波峰行与联动条预览 4 处一键剪藏入口，并补齐完整 `#[gpui_kit::test]` 无头 UI 回归测试。

### Stage 4：全时效最新爆款发现、分组频道热榜与工具无关情报管线（已完成 `[DONE]`）

- **[DONE] Step 4.1 -- 小时级飙升度量（`VPH`）与双模式全时效赛道雷达（`outspike-core` + `src/`）**
  - 已在 `outspike-core` 为 `VideoOutlier` 增加向后兼容的 `age_hours` 与 `views_per_hour (VPH)`（`#[serde(default)]` 兼容旧 SQLite `saved_outliers` / `pack_outliers` 缓存，自动从 `age_days` / `published_at` / `views_per_day` 合理回退），通过 `compute_video_velocity` 修复 `<24h` 新片被 `age_days.max(1.0)` 压平流速的失真，并在 `SortBy` 补齐 `ViewsPerHour`（连同既有 `TotalViews`）与双语排序文案；
  - 已放开短周期扫描与本地筛选窗口（新增 `24h / 5d / 7d / 14d`，其中 `24h` 保留滚动小时精度透传至 YouTube API `publishedAfter`），支持放开订阅上限（`<= 100K` / `不限`）与倍数下限（`>= 1.5x` / `不限`），并在 `niche_presets.rs` 补齐面向 AI / 计算机 / App / 创业 / 商业的高信噪比 Fresh Breakout 种子词、领域锚点与 5 套新建赛道包一键模板（严守 Zero-Emoji 与 `OutspikeIcons` 三点同步）；
  - 已在桌面端中栏落地「**低粉黑马（Outlier）** vs **最新爆款（Fresh Breakout）**」一键双模式切换器（各自独立保留筛选参数，默认低粉模式纯度与现有 `.id(...)` 布局契约 100% 保持不变），在卡片与右侧拆解台展示 `VPH` 并对 `<48h` 新热片高亮小时增速；已补齐核心单测、SQLite 兼容测试与 `#[gpui_kit::test]` 无头 UI 回归测试。
- **[DONE] Step 4.2 -- 分组垂直频道热点雷达与 0 配额 RSS 今日快扫（`outspike-core` + `outspike-storage` + `src/`）**
  - 已在 `outspike-storage` 对 `watched_channels` 表落地基于 `PRAGMA table_info` 的幂等迁移（`group_name TEXT NOT NULL DEFAULT ''` 与索引 `idx_watched_channels_group`），补齐单频道分组更新、批量分组重命名、按组查询、批量原子入库以及 `watchlist_io` TXT / JSON 频道清单解析与无损导入导出（兼容 `@handle`、`channel/UC...` 链接、`[Group]` 分段与 JSON 分组格式）；
  - 已在 `outspike-core` 实现 YouTube 官方频道 RSS（`https://www.youtube.com/feeds/videos.xml?channel_id=...`，0 配额，复用三级代理 `ureq 3`，严格校验 HTTP `200..300` 与 Atom `<feed` 载荷，单频道 429/5xx/超时优雅降级不污染）探测最新视频 ID，并按需时间窗预过滤后批量调用 `videos.list`（50 条 = 1 点，无新片 0 点）核算实时播放量、`VPH` 与频道倍数；同时将深度刷新通道 `playlistItems.list` 上限扩至 `50` 条/频道（仍仅 1 点/频道），并落地可配置时长模式枚举 `WatchlistDurationMode`（`LongformOnly >=180s` / `IncludeShortClips >=60s` / `All`）；
  - 已升级桌面端 Watchlist 顶部控制栏：频道分组切换胶囊、编辑分组与批量导入/导出 `BC-07` 合规弹窗、`今日(24h) / 5日 / 7日 / 30日 / 全部` 5 档时间窗、`VPH 小时飙升 / 日均流速 / 频道倍数 / 总播放量` 4 档排序、3 档时长开关，以及「RSS 今日快扫（极省配额）」与「深度强刷」双入口；已补齐本地 `TcpListener` mock HTTP、SQLite 迁移与 `#[gpui_kit::test]` 无头 UI 回归测试。
- **[DONE] Step 4.3 -- 工具无关「原始素材档案（Source Dossier）」与完备 Headless CLI（`outspike-core` + `crates/outspike-cli` + `src/`）**
  - 已在 `crates/outspike-core/src/dossier.rs` 落地严格工具无关的 `SourceDossier`（`outspike.source_dossier.v1`）模型、构建器与 Markdown / JSON 渲染器：纯客观汇总硬指标（含 `VPH`、日均流速、频道倍数、发布时间与时长）、从视频简介自动提取并清洗去重的产品/工具/代码库/参考外链清单（剥离追踪参数、展开 YouTube 重定向并分类排序）、官方章节骨架、零截断按章分段完整逐字稿、`Most Replayed` Top 3 留存波峰原话及评论区观众追问与争议痛点，同时支持单片档案与 `2--5` 条跨源合并事实档案（含共享外链、共享痛点与对比指标）；
  - 已在 `crates/outspike-cli` 补齐发现层与素材导出子命令：`watchlist hot --days 1|5|7|30 [--group ...] [--duration long|short|all] [--sort vph|velocity|mult|views] [--rss-fast | --refresh | --offline] [--json | --md]`、`scan <query-or-pack> --days 1|5|7|30 [--mode outlier|fresh] [--refresh | --offline] [--json | --md]` 与 `dossier <video-id-or-url...> [--refresh | --offline] [--json | --md]`，与桌面端共享 SQLite 缓存键与加密密钥库（零 GPUI、零 Tokio、纯净 `stdout`、规范 `ExitCode`）；
  - 已在桌面端右侧法医拆解台（`inspector-source-dossier-strip`）与中栏多片对比行动条（`compare-dossier-row`）补齐 0 额外配额「复制/导出原始素材档案（MD / JSON）」一键入口（保持所有既有按钮与 `.id(...)` 测试选择器 100% 不变），并补齐核心单测、CLI 集成测试、`#[gpui_kit::test]` 无头 UI 回归测试及双语 `README` 文档同步。

### Stage 5：数据挖掘准确率跃升与产品形态精雕（已完成 `[DONE]`）

- **[DONE] Step 5.1 -- 双引擎精准检索（`viewCount` 短窗、相对流速倍数、混合种子词与配额护栏）（`outspike-core` + `crates/outspike-cli` + `src/`）**
  - 已在 `outspike-core` 为 `ScanParams` 增加向后兼容的 `#[serde(default)] pub search_order: SearchOrder`（`Relevance` / `ViewCount`，默认 `Relevance`）并透传至 `youtube_api::search_list` 与双层缓存键（`api_cache` + `pack_outliers:*`，严格隔离 `relevance` / `viewCount` 与 `include_long`）：`低粉黑马` 维持 `order=relevance`，`最新爆款` 在 `<= 14d` 短窗自动切换 `order=viewCount` 直捞真实播放 Top 50 长片；
  - 已将「最新爆款」默认 `min_multiplier` 修正为 `0.0 (不限)`（下拉保留 `>= 1.5x` 供本地 0 配额收紧）以消除 `<7d` 高 VPH 新热片被累计中位数误杀，并在 `VideoOutlier` 增加向后兼容的 `velocity_multiplier`（相对流速倍数：当前 `VPH` 对比频道近 15 期已清洗长片中位小时流速，兼容老 SQLite 缓存反序列化回退），同步补齐 `SortBy::VelocityMultiplier` 及卡片/右侧拆解台/导出/AI Prompt 展示；
  - 已重构 `niche_presets.rs`：全 9 大内置赛道 `低粉黑马` 升级为「3 条高纯度句式钩子 + 3 条中等颗粒度细分主题词」双层混合配比，`最新爆款` 切换为适配 `order=viewCount` 的 1--3 词高召回短主题词（自定义赛道包自动回退自身 `queries`）；同时在桌面端筛选栏（`btn-filter-include-long`）与 `outspike-cli scan --include-long` 落地可选 `>20min` 深度长片检索开关；
  - 已落地 Stage 4 Top-45 高 VPH 频道智能配额护栏（当 `max_subs` 为不限或 `> 50K` 且候选独立频道 `> 45` 时，按候选 `VPH / 播放量` 优先拉取前 `45` 个频道近 15 期基线，单次扫描配额稳定控制在 ~650--700 点），并补齐离线漏斗单测、CLI 集成测试、`#[gpui_kit::test]` 无头 UI 回归测试及双语 `README` 文档同步。
- **[DONE] Step 5.2 -- 内置精选频道种子库与发现反哺观察闭环（`outspike-core` + `outspike-storage` + `src/`）**
  - 已在 `crates/outspike-core/src/watchlist.rs` 通过 `include_str!` 编译期零路径依赖嵌入 [curated_watchlist_channels.json](curated_watchlist_channels.json)（5 大主题分组、80 个覆盖大小号与官方源的高信噪比核验频道，严格通过 Zero-Emoji 校验），并在 `outspike-storage::watchlist_io` 落地按分组筛选转 `WatchlistImportEntry` 及不破坏用户已改名分组与已有 `subs / median_views` 基线的合并去重引擎（支持离线/未配 Key 先行落库并在首次联网 RSS 快扫/深度强刷/Creator Lab 时无缝升级 `@handle` 为永久 `UC...` ID）；
  - 已升级桌面端 Watchlist「批量导入 / 导出」`BC-07` 合规弹窗（`wl-seed-catalog-section`），支持 5 大精选种子分组勾选预览与一键归组导入，与 Step 4.2 的 0 配额官方 RSS 快扫形成每日无关键词盲区的热点雷达；
  - 已在中栏视频卡片操作区（`outlier-wl-*`）与多选对比行动条（`compare-action-bar` -> `btn-compare-add-watchlist`）落地 `BC-07` 合规「批量加入 Watchlist 分组」入口（自动跨片去重合并频道、支持选已有分组/推荐分组或输入新分组并校验 Zero-Emoji），并在 Watchlist 顶部频道筹码渲染 0 配额纯函数信噪比健康徽章与证据 Tooltip（`Dormant >90d` 长期停更、`ShortsHeavy >=60%` 高占比 Shorts、`LowOrganicEngagement` 疑似低有机互动/买量，零 0--100 黑盒打分，严守 Zero-Green 配色与 `OutspikeIcons` 注册约束）；已补齐核心单测、存储单测、`#[gpui_kit::test]` 无头 UI 测试及双语 `README` 同步。
- **[DONE] Step 5.3 -- 发现工作台产品形态升级（模式语境引导、配额透明预估与紧凑榜单视图）（`outspike-core` + `outspike-storage` + `src/`）**
  - 已在 `outspike-core` 为 `NichePack` 扩展向后兼容的 `#[serde(default)] pub disabled_queries: Vec<String>`（及 `outspike-storage` `niche_packs.disabled_queries_json` `PRAGMA table_info` 幂等迁移），支持对赛道包内单条种子词单独启用/暂停而不丢失原词，并在 4 阶段漏斗与 `pack_scan_cache_key` 活跃词指纹计算中严格剔除已暂停种子词；同步落地纯函数扫描配额预估器 `estimate_pack_scan_quota`（综合启用种子词数、`include_long`、`Outlier / FreshBreakout` 模式、Top-45 高 VPH 频道护栏、SQLite 缓存命中与美西今日剩余配额，精准输出 `~660 点 · 剩余 9,340 点` 或 `0 点缓存命中`）；
  - 已在中栏筛选栏下方落地极紧凑单行模式语境与缓存新鲜度状态条（`radar-mode-context-bar`），明确区分「`90d 低粉合并池`」本地过滤态与「`最新 24h/5d/7d 实扫结果`」精确快照态，实时呈现缓存新鲜度、活跃种子词配比、预估扫描配额及一键「按当前模式/窗口实扫 / 加载缓存 / 强制重扫」行动按钮（`btn-context-scan-mode`）；同步升级 `BC-07` 合规赛道包编辑器（`PackEditorFormView`），支持单条种子词点击启停切换（`pack-seed-toggle-*`）与实时配额估算预览（`pack-editor-quota-preview`）；
  - 已在中栏落地「**封面墙 Grid** vs **紧凑热榜 Table**」120Hz 虚拟化双视图切换（`radar-view-switcher` -> `outlier-radar-table`），单屏同屏展示 15--20 条视频的微缩封面（严格通过 `img(...).image_cache(&cache)` 绑定 `BoundedImageCache`，零裸 `gpui::img` 显存泄漏）、标题与频道、`VPH`、`velocity_multiplier`、频道倍数、总播放、频道订阅与发布小时数（支持表头点击本地排序、点击行联动右侧拆解台、勾选对比与收藏，严守 Zero-Green、`OutspikeIcons` 注册、1120px 最小窗口宽度无溢出及全部既有 `.id(...)` 测试契约），并补齐核心/存储单测、`#[gpui_kit::test]` 无头 UI 回归测试、真实 GPU 首帧冒烟及双语 `README` 同步。

### Deferred Backlog（明确后置，不挤占主线五阶段）
- 老视频历史播放量每日快照差分增量榜（`video_view_snapshots`，仅在明确需要“历史旧片今日翻红”时单独引入）；
- Watchlist 缩略图 `dHash` 改版历史留痕（`packaging_snapshots`）与可选自托管 Cloudflare Worker；
- 基于本地 `yt-dlp` / `ffmpeg` 的前 45 秒像素级切镜频率（ASL）精拆扩展；
- 全屏独立四轨专业拉片视图；
- B站 `PlatformAdapter`（复用 `platform` 预留字段与 `StoryBlueprint` 契约，在 YouTube 闭环完全验证后再独立接入）。

---

## 6. 已对齐决策记录（Decision Log）

以下 7 项架构与产品决策已在本版路线图中固化，后续分步执行直接遵照落地：

1. **切入优先级**：按 **Stage 1（入口与完整上下文）-> Stage 2（学作者 + 真实留存 + CLI 生产闭环）-> Stage 3（盲测沙盒 + 联动条 + 原子元件库）-> Stage 4（全时效最新爆款 + 分组频道热榜 + 工具无关情报管线）-> Stage 5（双引擎精准挖掘 + 精选频道闭环 + 工作台产品形态精雕）** 推进，确保每一步产出都能立刻用于真实选题与做片。
2. **可复刻性评分策略**：取消易误判的 0--100 黑盒像素打分与列表扫描期过滤，改为单视频精拆层的轻量制作形态参考提示。
3. **Headless 接入形态**：优先交付零常驻进程的子命令 CLI（干净 JSON / Markdown 输出到 stdout），契约验证稳定后再薄包一层 `stdio` Local MCP Server。
4. **跨平台扩展预留**：在 `StoryBlueprint` 与 `swipe_atoms` 等核心模型中零成本预留 `platform` 字段（默认 `"youtube"`），一期专注把 YouTube 闭环做透。
5. **封面改版追踪边界**：坚守 100% 本地零云端，不将低 ROI 的桌面端改版轮询塞入主线；把包装迭代精力集中在“作者封面视觉墙 + `180px` 草稿盲测沙盒”。
6. **上游情报与下游制作严格解耦（Tool-Agnostic）**：Outspike 不绑定任何特定叙事方法论、外部 Agent 平台或视频渲染工具，持续打磨「低粉黑马 + 全网最新爆款 + 分组频道热榜」三大发现引擎与零话术绑架的 `Source Dossier` / CLI 数据契约；高时效热门发现优先采用短窗 `publishedAfter` + 真实 `VPH` + 0 配额频道 RSS 方案，将重型历史播放量每日快照差分留在 Deferred Backlog。
7. **检索精准度与召回率双轨治理**：承认 YouTube `search.list` 50 条分页上限的客观物理约束，不再用同一套长句式和 `relevance` 硬扛所有场景——`低粉黑马` 走 `relevance` + 「句式/细分主题双层混合词」保小号纯度，`最新爆款` 走 `viewCount` + 短主题词 + 相对流速倍数捞短窗头部热片，而核心垂类的全量零漏网监控交由「分组精选频道池 + 0 配额官方 RSS 快扫」兜底。

---

## 7. 每步验收门禁（Engineering Verification Gates）

每个子步骤（Step 1.1 .. Step 5.3）合并前必须满足与 `AGENTS.md` 与 `.github/workflows/ci.yml` 1:1 对齐的验收门禁：
1. **静态与零 Emoji 门禁**：`python3 scripts/check-static-gates.py` 与 `cargo fmt --all -- --check` 零告警通过；
2. **严格 Lint 门禁**：`cargo clippy --workspace --all-targets -- -D warnings` 零告警通过（严禁 `.unwrap()`、`.expect()`、`unsafe`、无理由 `#[allow]`、引入 `tokio`）；
3. **隔离测试门禁**：`OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace` 全绿，新增 UI 视图与状态流转同步补充 `#[gpui_kit::test]` 无头用例，图像渲染严格绑定 `BoundedImageCache`；
4. **跨平台与文案同步**：涉及 `cfg` 分支或子进程调用（`outspike_core::configure_hidden_command`）须完成 macOS / Windows / Linux 静态审阅；面向用户的新能力与快捷键同步更新 `README.md` 与 `README.zh-CN.md`。
