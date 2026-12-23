> [!NOTE]
> **Outspike 仍在积极演进中**，功能与默认配置仍可能持续优化。欢迎点个 **Star**、**Watch** 发布动态，或关注 [CHANGELOG.md](CHANGELOG.md) 第一时间掌握更新内容。

<p align="center">
  <img src="assets/icon.png" width="128" alt="Outspike" />
</p>

<h1 align="center">Outspike</h1>
<p align="center">
  <strong>原生 120Hz GPU 加速的 YouTube 低粉黑马雷达与法医级拆解工作站，使用 Rust 构建。</strong><br />
  锁定 <code>5x--500x</code> 低粉爆款黑马 &middot; BYOK 永久零月费 &middot; 100% 本地隐私优先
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
  <img alt="BYOK 零月费" src="https://img.shields.io/badge/pricing-BYOK_%E9%9B%B6%E6%9C%88%E8%B4%B9-D97706?style=flat" />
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
  <a href="#为什么选择-outspike">为什么选择</a> &middot;
  <a href="#核心特性">核心特性</a> &middot;
  <a href="#主题缩放与动态应用图标">主题与图标</a> &middot;
  <a href="#下载与安装">下载安装</a> &middot;
  <a href="#1-分钟免费配置-byokyoutube-data-api-v3">1 分钟配置</a> &middot;
  <a href="CHANGELOG.md">更新日志</a> &middot;
  <a href="docs/DEVELOPMENT.md">参与开发</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/workbench-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/screenshots/workbench-light.png" />
    <img src="docs/assets/screenshots/workbench-dark.png" width="860" alt="Outspike 三栏式 120Hz 原生桌面工作台，包含左侧赛道包导航、中栏黑马爆款雷达封面墙与右侧四合一法医拆解台" />
  </picture>
</p>

<p align="center">
  <sub>原生支持 macOS (Metal)、Windows (Direct3D 11) 与 Linux (Vulkan) 120Hz 渲染 &mdash; 随 GitHub 深色 / 浅色外观自动切换预览图。</sub>
</p>

---

## 为什么选择 Outspike

> **厌倦了每月花 $29--$79 订阅卡顿的网页版爆款工具？Outspike 用纯原生 Rust 工作站把“找黑马 -> 验封面 -> 扒钩子 -> 生成 AI 拆解”全部装进本地，永久 $0/月。**

在 YouTube 推荐机制下，盲目模仿百万粉大号存在严重的**粉丝滤镜偏差（Subscriber Bias）**——头部大 V 即使选题平庸、包装随意，靠粉丝基数也能拿到数十万播放。真正用数据跑通了**高需求选题 + 高点击封面标题好奇缺口 + 前 45 秒留存钩子**的，是**低粉小号（500--30,000 订）中，单条长视频播放量飙升至该频道近 15 期中位数 5x--500x 的异常黑马（Outliers）**。

Outspike 开箱即提供：

- **原生 120Hz 丝滑质感。** 基于 Rust + GPUI（`Metal` / `Direct3D 11` / `Vulkan`），零 Electron、零 Tokio 冗余，Windows 静态链接 CRT 免装 VC++ 运行库。
- **剔除虚假爆款噪声。** 自动过滤 `<180s` Shorts 短视频，精准拦截 Google Ads 买量投流假高播（赞播比 `<0.15%`，同时智能豁免隐藏点赞的视频）。
- **一站式法医级拆解闭环。** 内置 15 期长片基线柱状图、`180px` 手机信息流微缩验字台、SQLite 离线缓存的 Top 20 高赞热评、0 配额 `00:00 - 00:45` 开场钩子逐字稿，以及 4 套一键复制的 AI 拆解指令。
- **BYOK 永久 $0/月。** 自带免费 Google Cloud YouTube Data API v3 Key（每天免费 10,000 点配额），配合 50 条批量合并查询（50 条详情仅耗 `1 点`）与 24 小时 SQLite 缓存，免费额度每天可深度扫描 15+ 赛道。
- **100% 本地优先与零遥测。** 无云端服务器、无行为上报，磁盘绝不明文保存 API Key——macOS 采用本机硬件绑定的 `AES-256-GCM` `0600` 加密文件（告别开源自签版本的钥匙串弹窗），Windows 使用 `Windows 凭据管理器`（DPAPI），Linux 使用 `Secret Service`，并支持 `OUTSPIKE_YOUTUBE_API_KEY` 环境变量零落盘注入。

<details>
<summary>查看 Outspike 与海外商业 SaaS / 爬虫脚本的详细对比</summary>

<br />

| 对比维度 | 海外商业网页 SaaS (`1of10` / `TubeLab` / `Viewstats Pro`) | 零散 CLI 爬虫脚本 / 浏览器插件 | **Outspike（开源原生桌面工作站）** |
| :--- | :--- | :--- | :--- |
| **使用成本** | `$29 -- $79 / 月` 持续订阅费 | 免费，但依赖手工跑脚本与拼表 | **$0 / 月（BYOK 自带免费 YouTube 官方 API Key）** |
| **基线纯净度** | 常被 Shorts 拉偏均值，或混入买量广告视频 | 缺乏频道历史穿透与中位数基线核算 | **剔除 Shorts (`<180s`)、拦截买量假爆款（`<0.15%`）、穿透核算近 15 期真实长片中位数** |
| **拆解闭环度** | 仅停留在看卡片，验字、热评、字幕需跨工具搬运 | 只有冰冷 JSON/CSV，无法验看封面层级 | **全宽沉浸式独立视频详情页（`1080px` Hero + 4 宽幅标签页）：可点击 15 期对比柱状图、简介清洗外链库、`180px` 手机验字、Top 20 热评、`StoryBlueprint` 分幕蓝图 + `?t=` 精准跳秒、4 套 AI 指令一键复制** |
| **性能与质感** | 百张高清封面滚动掉帧、网页内存占用高 | 无图形界面 | **Rust + GPUI 原生 Metal / Direct3D 11 / Vulkan 120Hz 虚拟化网格** |
| **数据与隐私** | 搜索词与关注列表上传第三方云端 | API Key 明文散落在 `.env` 文件 | **100% 本地 SQLite (`WAL`) + 本机加密密钥库 / 环境变量零落盘 + 零遥测上报** |

</details>

---

## 核心特性

### 黑马雷达与双轨评分漏斗

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-radar-grid.png" width="440" alt="Outspike 黑马雷达封面墙，展示筛选栏、高倍异常标签、MINED 顺藤摸瓜标签与一键 CSV/JSON 导出" /></td>
    <td width="48%">
      <b>四步省配额黑马漏斗</b>
      <ul>
        <li><b>意图优先左侧 7 项主导航与双池物理隔离引擎</b>：左侧栏收敛为一屏 7 项固定意图与资产入口（<b>低粉爆款 / 最新热门 / 关注频道</b> + <b>收藏样板 / 爆款元件 / 我的频道 / 最近直拆</b>）；<b>「低粉爆款」</b>（<code>order=relevance</code> + 句式钩子/细分主题双层种子词、默认 <code>&lt;= 50K</code> 订阅与 <code>&gt;= 3.5x</code> 倍数、默认<b>封面墙 Grid</b>）与<b>「最新热门」</b>（专属极简 <code>24h / 5d / 7d / 14d</code> 胶囊顶栏直通 YouTube API <code>publishedAfter</code> 并采用 <code>order=viewCount</code> + 显式 1--3 词高召回主题词、默认不限订阅与累计倍数、可选 <code>含&gt;20分</code> 深度长片开关、<b>Top-45 高 VPH 频道配额护栏</b>稳定锁在 <code>~650--700 点</code>、默认 120Hz <b>紧凑热榜 Table</b>）在 SQLite（<code>in_outlier_pool</code> / <code>in_fresh_pool</code>）与内存中完全物理隔离、零跨池污染；同步核算累计异常倍数与<b>相对流速倍数</b>（当前 <code>VPH</code> 对比近 15 期长片中位流速）并接入排序、卡片、详情页与导出</li>
        <li><b>双轨捕获引擎</b>：同时锁定单条飙升 <code>3.5x--500x+</code> 的单点王炸，以及刚起号连续 4 期以上高播粉比的 <b>STREAK</b> 连爆新号</li>
        <li><b>0 额外搜索配额顺藤摸瓜（<code>MINED</code>）</b>：在核验频道近 15 期长片作品时，顺带收割该频道同期隐藏爆款</li>
        <li><b>Creator Lab 作者实验室、主从双栏关注频道名录、内置 80 精选种子库、0 配额 RSS 快扫与停更批量剔除</b>：点击任意作者 <code>Lab</code> 按钮或用 <code>Cmd+K</code> 粘贴 <code>@handle</code>，仅耗 <code>3 点</code> 配额生成近 50 期长片档案（<code>Top 20% vs Bottom 20%</code> 控制变量对照、固定栏目聚类、破圈拐点、近 20 期封面视觉墙及「我的频道」对标）；关注频道采用<b>「双栏主从名录工作台」</b>（顶栏标准化 <code>30px</code> 横向滚动分组胶囊轨 + <code>28px</code> 一体化分段控制轨，下方左栏为可折叠持久化的 120Hz 虚拟滚动频道名录，支持搜索与 5 种排序，单击频道行在右栏单独聚焦过滤该作者视频流、点 <code>Lab</code> 直达基因拆解，互不挤压独立滚动）；内置编译期零外部路径依赖的<b>「5 大主题组 / 80 个核验精选频道种子包」</b>（<code>AI &amp; Agents</code>、<code>CS &amp; Systems</code>、<code>Indie App &amp; SaaS</code>、<code>Startups &amp; Founders</code>、<code>Business &amp; Tech Forensics</code>），支持自定义 TXT / JSON 清单导入导出与视频卡片/对比栏一键批量归组；提供基于本地缓存的 <code>0</code> 配额<b>频道信噪比健康诊断</b>（<code>停更 &gt;90天</code>、<code>Shorts &gt;=60%</code>、<code>低有机互动</code>，拒绝 0--100 黑盒打分）与 <code>&gt;90天 / &gt;180天 / +低信噪</code> 一键原子批量剔除（节省深度强刷配额）；配合 <code>今日(24h) / 5日 / 7日 / 30日 / 全部</code> 时间窗、<code>VPH 小时飙升 / 日均流速 / 频道倍数 / 总播放量</code> 排序、时长策略切换及<b>「RSS 今日快扫」</b>（0 配额官方 RSS 探测 + 批量 <code>videos.list</code> 50 条仅 1 点）与<b>「深度强刷」</b>（单频道 50 期 1 点）双通道</li>
        <li><b>最近直拆历史与一键转正赛道包</b>：自动留存最近 20 条 <code>Cmd+K</code> 视频/频道/关键词直查记录（24h 缓存内 0 配额一键回看），关键词突击横幅支持 <code>+ 存为赛道包</code> 一键固化至左侧栏</li>
        <li><b>顶部置顶赛道胶囊栏、同排配额透明预估与四场景解耦工作台</b>：发现工作台顶部内置单行置顶赛道胶囊栏（<code>全部</code> + 默认置顶 3 个核心赛道 + 未置顶赛道临时预览与一键置顶 + <code>+K</code> 更多赛道置顶下拉菜单），右侧同排紧邻缓存来源标签、紧凑配额预估胶囊（如 <code>~660 点</code> 或 <code>0 点缓存</code>，悬停查看剩余配额与算式明细）与主扫描按钮；<b>「关注频道」</b>与<b>「收藏样板」</b>彻底剥离发现筛选栏噪声，各自配备纯净专属顶栏（内置独立封面墙/紧凑列表切换与一键导出），且「低粉爆款」与「最新热门」各自独立记忆偏好的 16:9 <b>封面墙 Grid</b> 或 120Hz 虚拟化<b>紧凑热榜 Table</b>（单屏同屏对比 15--20 条视频的 <code>BoundedImageCache</code> 微缩封面、标题/频道、<code>VPH</code>、相对流速倍数、频道倍数、总播放、频道订阅与发布小时数，支持表头点击本地排序、勾选对比与收藏）</li>
        <li><b>24 小时 SQLite WAL 缓存</b>：切换订阅上限、倍数、语种、时间窗、同号限流与排序均在 <code>&lt;1 ms</code> 内纯内存重算，<code>0</code> 配额消耗</li>
        <li><b>多片横向对比选题简报、批量归入观察分组与跨源原始素材档案（勾选 2--5 条 · 0 额外配额）</b>：在中栏卡片直接勾选 <code>2--5</code> 条同主题爆款，顶部浮现轻量对比行动条，支持将所选视频所属频道自动去重并一键批量归入已有或新建观察分组，一键复制横向对比简报（Markdown）或 <b>AI 差异化定题指令</b>、导出 <code>.md</code> / <code>.json</code>，或一键复制/导出严格<b>工具无关跨源原始素材档案（<code>outspike.source_dossier.v1</code>）</b>，纯客观汇总对比指标（含 VPH 与倍数）、简介清洗去重产品/工具/代码库外链、共享观众痛点、留存波峰与分章全量逐字稿</li>
        <li><b>180px 信息流封面 × 标题盲测沙盒（Feed Shadow-Boxing）</b>：在筛选栏点击「盲测草稿」，载入本地 PNG/JPG/WebP 封面草图（经 <code>BoundedImageCache</code> 限流下采样，零显存泄漏）并输入 1--2 个候选标题，将草稿随机混排进同赛道真实爆款网格，支持一键洗牌换位、<code>180px</code> 手机小图切换、「盲测伪装」隐藏草稿标记以及一键明暗主题对照</li>
        <li><b>原子级爆款元件库（Atomic Swipe Library）</b>：按 4 类积木（<code>黄金开场钩子 / 标题填空母版 / 封面视觉骨架 / 高留存波峰片段</code>）、标签或关键词秒搜复盘沉淀，支持封面骨架缩略图预览、0 配额跳回原片、以及与 <code>outspike-cli atoms search</code> 共享 SQLite 的干净单向 <code>.md</code> / <code>.json</code> 导出</li>
        <li><b>一键干净导出</b>：按 <code>Cmd+E</code> / <code>Ctrl+E</code> 直出 Windows Excel 零乱码 UTF-8 BOM CSV，或 <code>Cmd+Shift+E</code> / <code>Ctrl+Shift+E</code> 导出 UTF-8 JSON</li>
      </ul>
    </td>
  </tr>
</table>

### 全宽沉浸式独立视频详情页（Focused Video Detail Studio）

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-math-180px.png" width="440" alt="Outspike 全宽独立视频详情页：180px 手机信息流封面微缩验字舞台、可点击频道近 15 期播放量对比柱状图、简介清洗外链库与 Top 20 高赞观众热评" /></td>
    <td width="48%">
      <b>全宽双栏 Hero 舞台 &amp; Tab 1--2 &mdash; 异常数据、简介清洗外链与高赞热评</b>
      <ul>
        <li><b>全宽沉浸式详情页与无损秒回</b>：点击任意卡片、紧凑热榜行或 Creator Lab 封面即进入 <code>1080px</code> 居中全宽精拆工作台（列表态释放全部横向宽度以排布 4--5 列封面墙）；按 <code>Esc</code> / <code>Cmd+[</code> 秒回原列表且 <b>100% 保留滚动位置、筛选与勾选状态</b>，顶栏内置同批次 <code>上一条 [K] / 下一条 [J]</code> 切换与 <code>+ 加入对比 (N/5)</code></li>
        <li><b>双栏 Hero 验真舞台与 180px 手机微缩验字</b>：左侧 <code>356x200</code> 高清封面验字台（一键切换 <code>Full HD</code> 与真实 <code>180x101</code> 手机信息流小图），右侧完整展示无截断标题、频道主页跳转、4 张硬核 KPI 卡片（<code>中位数异常倍数</code>、<code>总播放 vs 基线</code>、<code>VPH 小时增速 + 流速倍数</code>、<code>赞播比有机验真</code>）及快捷动作</li>
        <li><b>多行复盘笔记、自定义 <code>#标签</code> 与 <code>本片已剪藏 (N)</code> 抽屉</b>：支持 <code>待拆解 / 可改编 / 已制作</code> 三态流转、多行自适应心得记录与自定义 <code>#标签</code>（持久化至 SQLite，支持收藏库输入 <code>#标签</code> 秒搜并自动注入 AI 指令），并可直接在详情页展开查看、编辑或移除从本片剪藏的全部爆款元件</li>
        <li><b>可点击近 15 期长片柱状图与简介清洗外链库</b>：点击图表下方任意 <code>#1..#15</code> 历史柱位即可零配额直拆该期兄弟视频；Tab 1 自动清洗去重简介中的代码库、产品工具与参考外链（自动剥离 UTM 追踪参数与短链噪音），并附带可折叠完整简介原文框</li>
        <li><b>Top 20 高赞热评与双列信号矿脉</b>：按需仅耗 <code>1 点</code> 配额拉取并离线缓存于 SQLite（二次查看 <code>0</code> 配额），自动聚类评论时间戳共鸣热点并以双列卡片提炼观众追问、争议与下期催更选题</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-hook-prompt.png" width="440" alt="Outspike 全宽独立视频详情页：StoryBlueprint 分幕叙事蓝图、00:00-00:45 黄金开场留存钩子逐字稿、?t= 秒级跳转与双栏 AI 拆解指令工作台" /></td>
    <td width="48%">
      <b>Tab 3--4 &mdash; StoryBlueprint 分幕叙事蓝图、<code>?t=</code> 秒级跳原片与双栏 AI 指令台</b>
      <ul>
        <li><b>左侧 <code>StoryBlueprint</code> 分幕叙事蓝图 + 右侧全量逐字稿</b>：Tab 3 采用 <code>316px + 1fr</code> 双栏结构，左栏将官方章节（无章节视频自动由留存波峰推导分幕）融合为带心理意图（<code>ActIntentKind</code>）、时长占比 <code>%</code>、波峰标记与推荐视觉载体（<code>VisualCarrierKind</code>）的分幕蓝图（点击任意分幕即定位右侧台词，支持一键复制 <code>StoryBlueprint .md</code>），右栏呈现隔离高亮的 <code>00:00 - 00:45</code> 黄金开场钩子区与完整时间轴逐字稿</li>
        <li><b>全链路 <code>?t=</code> 精准秒数跳原片与逐行 <code>+ 剪藏此句</code></b>：在 <code>208x117</code> Storyboard 帧预览栏、横向并排的 Top 3 <code>Most Replayed</code> 波峰卡片、黄金开场区表头以及逐字稿每一行均提供 <code>?t=MM:SS</code> 精准跳原片按钮，任意单句台词均可一键 <code>+ 剪藏此句</code> 存入原子元件库</li>
        <li><b>渐进式留存曲线与 Storyboard 悬停联动条（0 配额）</b>：40 槽交互式 <code>Most Replayed</code> 热力条叠加章节与评论热点、<code>BoundedImageCache</code> 本地懒裁切 Storyboard 画面帧、可选 <code>SponsorBlock</code> 干货占比与离线 <code>PacingTelemetry</code> 语速参考</li>
        <li><b>双栏 AI 指令工作台、原始素材档案与叙事蓝图导出</b>：左栏汇集 4 套五语种母版选择、目标改编赛道、证据就绪胶囊（含 <code>分幕蓝图</code>、<code>简介外链</code>、<code>留存波峰</code>）、<code>完整 / 精简 12K</code> 开关及一键复制/导出工具无关 <code>SourceDossier</code>（<code>.md</code> / <code>.json</code>）与 <code>StoryBlueprint</code>（<code>.md</code>），右栏并排实时展示宽幅 Markdown 预览</li>
      </ul>
    </td>
  </tr>
</table>

### 主题、缩放与动态应用图标

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-appearance-studio.png" width="440" alt="Outspike 双页偏好设置外观与图标工作台，展示浅色深色跟随系统微缩预览、4 款 macOS 3D 应用图标、圆角档位与界面缩放" /></td>
    <td width="48%">
      <b>双页外观工作台与 4 款 macOS 动态图标</b>
      <ul>
        <li><b>实时预览与取消一键回滚</b>：支持浅色 / 深色 / 跟随系统（macOS 同步原生 <code>NSAppearance</code> 标题栏材质），点击预览即刻生效，取消或按 <code>Esc</code> 原子级无损回滚</li>
        <li><b>圆角档位与全局界面缩放</b>：自由切换 <code>Sharp (0px) / Default (6px) / Round (12px)</code> 圆角，支持 <code>90%--125%</code> 四档全局字号与控件密度缩放</li>
        <li><b>4 款 3D macOS 应用图标</b>：点击 1 帧实时预览 Dock 图标，点击保存后自动持久化同步至访达（Finder）、启动台与聚焦搜索</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-theme-picker.png" width="440" alt="Outspike 偏好设置中支持实时搜索与分类筛选的 48 款内置主题 4 列色卡网格" /></td>
    <td width="48%">
      <b>48 款内置主题 + 用户目录 <code>themes/*.json</code></b>
      <ul>
        <li>内置 <b>5 套 Outspike 官方无绿双模品牌主题</b>（Cobalt / Amber Ice / Indigo / Flame / Monochrome）、<b>OpenLogi 明暗双模</b>及 <b>21 套上游主题包</b>（Catppuccin、Tokyo Night、Gruvbox、Flexoki、Ayu、Everforest、Solarized、macOS Classic 等）</li>
        <li><b>WCAG 对比度自愈引擎</b>自动校准第三方主题，保证徽章、柱状图与封面深色叠层在明暗模式下始终锐利易读</li>
        <li>将自定义主题 JSON 放入 <code>&lt;ConfigDir&gt;/themes/</code> 即可在启动时自动加载</li>
      </ul>
    </td>
  </tr>
</table>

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
  <img src="docs/assets/screenshots/theme-gallery.png" width="860" alt="Outspike 多主题实机工作台 2x2 展示：Outspike Amber Ice Dark、Flexoki Light、Gruvbox Dark 与 Tokyo Night" />
</p>
<p align="center">
  <sub>2x2 多主题实机工作台：<b>Outspike Amber Ice Dark</b> &middot; <b>Flexoki Light</b> &middot; <b>Gruvbox Dark</b> &middot; <b>Tokyo Night</b></sub>
</p>

### 全品类赛道包与可视化定制

<table>
  <tr>
    <td width="52%"><img src="docs/assets/screenshots/card-pack-builder.png" width="440" alt="Outspike 自定义赛道包可视化编辑器，内置 24 枚纯 Lucide 线性矢量图标选择器、中英文名称与种子词配置" /></td>
    <td width="48%">
      <b>9 大内置赛道 + 自定义赛道包编辑器</b>
      <ul>
        <li>开箱覆盖 9 大主流创作者赛道，并支持 <code>Cmd+K</code> / <code>Ctrl+K</code> 全网任意关键词突击扫描</li>
        <li>按 <code>Cmd+N</code> / <code>Ctrl+N</code> 随时新建、编辑或克隆自建赛道包——亦支持直接就地定制任一内置赛道的双轨种子词并一键恢复单包出厂种子——内置<b>双轨并排种子词编辑器</b>（左列配置 <code>relevance</code> 低粉钩子句式、右列配置 <code>viewCount</code> 1--3 词热门主题锚点）、<b>单条种子词一键启用/暂停切换与双模式实时配额预估</b>、顶部赛道栏一键置顶开关、<b>24 枚纯 Lucide 矢量图标选择器</b>（全仓严格 Zero-Emoji 规范）及 5 套面向 AI / 计算机 / 独立 App / 创业 / 商业的高信噪比一键模板</li>
        <li>原生内置 <b>5 大界面与 AI 拆解语言</b>（<b>English / 简体中文 / 繁體中文 / 日本語 / 한국어</b> + 自动跟随系统语言，支持 <code>Cmd+L</code> / <code>Ctrl+L</code> 在最近使用的两种语言间零刷新瞬切）</li>
      </ul>
    </td>
  </tr>
</table>

<details>
<summary>展开查看内置 9 大创作者赛道包与核心种子句式</summary>

<br />

| Pack ID | Lucide 图标 | 赛道包名称 | 典型适用创作者群体 | 核心爆款检索种子句式示例（节选） |
| :--- | :--- | :--- | :--- | :--- |
| `indie_saas` | `Rocket` | **独立开发与赚钱应用**<br>Indie SaaS & Apps | 独立开发者、出海工具、Micro-SaaS | `how this simple app makes month`, `micro saas revenue breakdown`, `indie app paywall onboarding` |
| `tech_ai` | `Cpu` | **科技 AI 与开源工程**<br>Tech, AI & Coding | AI 工具实测、GitHub 开源项目、编程趋势 | `why developers are switching to`, `ai coding agent workflow`, `open source github repo breakdown` |
| `biz_finance` | `Briefcase` | **商业法医与财经纪录**<br>Business & Forensics | 商业模式拆解、单位经济、公司兴衰纪录 | `the hidden business model of`, `startup unit economics breakdown`, `pricing psychology case study` |
| `english_lang` | `Languages` | **英语学习与语言习得**<br>English & Languages | 口语流利度训练、影子跟读、多语种教学 | `how to actually become fluent in english`, `shadowing english pronunciation method` |
| `travel_vlog` | `Compass` | **旅行探索与旅拍攻略**<br>Travel & Cinematic | 城市避坑指南、穷游预算拆解、电影感旅拍 | `things to know before visiting`, `solo travel budget breakdown`, `digital nomad cost of living` |
| `cycling_gear` | `Bike` | **骑行摩旅与户外装备**<br>Cycling & Outdoors | 公路车/砾石车、Bikepacking、轻量化露营 | `cycling gear i wish i bought sooner`, `bikepacking setup gear list`, `gravel bike wheelset tire review` |
| `pets_animals` | `PawPrint` | **宠物科普与萌宠生活**<br>Pets & Animals | 猫狗行为学、兽医营养科普、原生造景水族 | `things dog owners do wrong`, `cat behavior body language science`, `planted aquascape build guide` |
| `gaming_dev` | `Gamepad2` | **游戏深度解析与独游**<br>Gaming & Indie Dev | 游戏机制分析、Steam 销量复盘、独游开发日志 | `million wishlists then the crash`, `indie game steam launch postmortem`, `roguelike game design breakdown` |
| `productivity` | `Layers` | **效率系统与极简自律**<br>Productivity & Life | 笔记系统（Obsidian/Notion）、习惯养成 | `productivity system that actually works`, `obsidian second brain workflow`, `deep work focus routine` |

</details>

<details>
<summary>展开查看全局快捷键速查表（macOS / Windows &amp; Linux）</summary>

<br />

| 快捷键 (macOS / Win & Linux) | 功能说明 |
| :--- | :--- |
| `Cmd+K` / `Ctrl+K` | 聚焦顶栏搜索框（输入即时本地过滤；按 `Enter` 发起关键词突击扫描并支持 `+ 存为赛道包`，粘贴视频链接 / ID 直达拆解，或粘贴 `@handle` / `UC...` 直达 Creator Lab；最近 20 条记录自动存入「最近直拆 / 历史」） |
| `Cmd+N` / `Ctrl+N` | 打开自定义赛道包可视化编辑器 |
| `Cmd+R` / `Ctrl+R` | 强制刷新当前赛道包、关注作者周报、Creator Lab 近 50 期档案或突击关键词 |
| `Cmd+E` / `Ctrl+E` | 一键导出当前筛选结果为 Windows Excel 友好 UTF-8 BOM CSV 至下载目录 |
| `Cmd+Shift+E` / `Ctrl+Shift+E` | 一键导出当前筛选结果为 UTF-8 JSON 至下载目录 |
| `Cmd+,` / `Ctrl+,` | 打开双页偏好设置工作台（通用与网络 + 外观与图标，支持全量实时预览与取消一键回滚） |
| `Cmd+B` / `Ctrl+B` | 折叠 / 展开左侧导航栏 |
| `Cmd+I` / `Ctrl+I` | 打开 / 关闭当前选中视频的全宽沉浸式独立详情页 |
| `Esc` 或 `Cmd+[` / `Ctrl+[` | 从独立视频详情页无损返回原列表（100% 保留滚动位置、筛选与勾选对比状态） |
| `1` / `2` / `3` / `4` | 详情页非输入框焦点下瞬切 4 个宽幅标签页（`异常数据与简介外链` / `高赞热评矿脉` / `留存蓝图与逐字稿` / `AI 拆解指令工作台`） |
| `J` / `K` | 在独立视频详情页内切换当前批次 `下一条` / `上一条` 视频 |
| `Cmd+L` / `Ctrl+L` | 在最近使用的两种界面与拆解 Prompt 语言（`English / 简体中文 / 繁體中文 / 日本語 / 한국어`）之间零刷新瞬切 |
| `Cmd+Shift+L` / `Ctrl+Shift+L` | 一键反转当前生效的深色 / 浅色外观主题 |

</details>

### 无头命令行引擎（`outspike-cli`）

Outspike 同时提供一个**零 GPUI、零 Tokio 的独立无头 CLI 工具**（`crates/outspike-cli`），与桌面端共享同一份本地 SQLite WAL 数据库（支持 `OUTSPIKE_CONFIG_DIR` 隔离）、`settings.json` 代理配置与本机加密 API Key 密钥库。`stdout` 仅输出干净 JSON 或 Markdown（诊断与错误走 `stderr` 并返回规范 `ExitCode`），可直接串联外部写稿、脚本、Agent 或任意视频制作管线：

```bash
# 发现层：分组追踪频道热榜（0 配额 RSS 快扫 / 深度强刷 / 离线缓存）与赛道包/关键词扫描
cargo run -p outspike-cli -- watchlist hot --days 1 --group "AI & Dev" --duration long --sort vph --rss-fast --md
cargo run -p outspike-cli -- watchlist hot --days 7 --duration short --sort vel_mult --offline --json
cargo run -p outspike-cli -- scan tech_ai --days 7 --mode fresh --include-long --json
cargo run -p outspike-cli -- scan "indie saas pricing" --days 30 --mode outlier --md

# 工具无关原始素材档案（支持单片或 2--5 条跨源合并事实包，MD / JSON）
cargo run -p outspike-cli -- dossier "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- dossier VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --json

# 法医精拆、Creator Lab 作者档案、多片对比、StoryBlueprint 与本地元件检索
cargo run -p outspike-cli -- inspect "https://www.youtube.com/watch?v=VIDEO_ID" --md
cargo run -p outspike-cli -- channel @handle --json
cargo run -p outspike-cli -- compare VIDEO_ID_1 VIDEO_ID_2 VIDEO_ID_3 --prompt --niche "独立开发"
cargo run -p outspike-cli -- blueprint VIDEO_ID --json
cargo run -p outspike-cli -- atoms search --status adaptable --tag pricing --md
```

- **端到端无头发现与素材管线**：通过 `watchlist hot`（`--days 1|5|7|30`、`--group`、`--duration long|short|all`、`--sort vph|vel_mult|velocity|mult|views`、`--rss-fast | --refresh | --offline`）与 `scan <query-or-pack>`（`--days 1|5|7|14|30`、`--mode outlier|fresh`、`--include-long`，与桌面端共享 SQLite 缓存键、短窗 `order=viewCount`、Top-45 频道配额护栏并在 JSON/Markdown 输出 `velocity_multiplier`）捕获热片，直接衔接 `dossier <video-id-or-url...>` 导出结构化素材包。
- **工具无关 `SourceDossier` 契约（`outspike.source_dossier.v1`）**：`dossier` 为单片或 `2--5` 条跨源视频输出纯客观事实包——硬指标（`VPH`、日均流速、频道倍数、时长、发布时间）、从简介清洗去重提取的产品/工具/代码库/参考外链清单、官方章节、按章分段完整逐字稿、`Most Replayed` Top 3 留存波峰原话及评论区追问与争议（多片自动聚合共享外链与共享痛点），不绑定任何下游叙事模板、Agent 或渲染工具。
- **本地缓存优先与离线模式**：默认优先命中 SQLite 缓存；支持 `--offline`（严格零联网）、`--refresh`（强制穿透刷新 24h 缓存）与 `--lang en|zh-CN|zh-TW|ja|ko`（五语种 Markdown 报告与 AI 简报输出）。
- **`StoryBlueprint` 与本地元件检索**：`blueprint <video-url-or-id>` 输出含 `"platform": "youtube"` 预留字段的分幕心理意图蓝图，`atoms search` 支持按 `--kind`、`--tag`、`--status`、`--query` 检索本地 `video_study_notes` 与 `swipe_atoms`。

### 跨平台支持矩阵

| 能力 | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| GPU 120Hz 渲染引擎 | Metal | Direct3D 11 | Vulkan / X11 / Wayland |
| 原生标题栏与窗口控制 | 沉浸式交通灯标题栏 | Win11 Snap Layouts + 最小化/最大化/关闭 | 原生窗口框架 |
| 加密密钥存储 | 本机绑定 AES-256-GCM `0600` 加密文件（零弹窗） | Windows 凭据管理器（DPAPI） | Linux Secret Service（无头自动回退 AES-256-GCM `0600`） |
| 系统手动代理自动跟随 | `scutil --proxy` + 环境变量 | WinINET 注册表 + 环境变量 | 环境变量 |
| 高分屏与小屏笔记本适配 | 原生 Retina | `PerMonitorV2`（最小 `1120x640`） | X11 / Wayland HiDPI |
| 主题与外观定制 | 48+ 主题、原生 `NSAppearance` 同步、4 款 Dock/访达动态图标 | 48+ 主题、深浅/跟随系统、`90%--125%` 缩放 | 48+ 主题、深浅/跟随系统、`90%--125%` 缩放 |
| UTF-8 JSON 与 Excel BOM CSV 导出 | 支持 | 支持 | 支持 |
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
   - 按需配置代理模式：填写显式 HTTP/SOCKS5 代理（如 `http://127.0.0.1:7897`）、**留空保存**以自动跟随系统手动代理（不含 PAC 脚本），或填入 `none` 强制直连（`yt-dlp` 同步直连），点击 **Test Ping** 验证延迟。
   - 点击左下角 **一键扫描当前赛道** 或按 `Cmd+K`（`Ctrl+K`）即可开始挖掘。

> [!TIP]
> **每日免费配额账本**：Google 官方每天免费赠送 **10,000 点配额**（美西太平洋时间午夜重置，顶栏内置精准感知夏令时的 `America/Los_Angeles` 实时配额表）。依靠 50 条批量合并查询（50 个视频详情仅耗 `1 点`）与 24 小时 SQLite 缓存，深度扫描一个 6 种子赛道包通常仅耗约 `620 点`，**每天免费额度足够深度穿透 15 个以上赛道**。

---

## 隐私与安全

- **零遥测、零云端**：Outspike 仅直接（或经由你配置的本地代理）连接 `googleapis.com` 与 `youtube.com` / `i.ytimg.com`，无任何第三方服务器与统计上报。
- **加密密钥存储与零落盘环境变量模式**：API Key 绝不写入 `settings.json`、SQLite、导出文件或日志。Windows 使用 `Windows 凭据管理器`（DPAPI）；Linux 使用 `Secret Service`（无桌面密钥环时自动回退至 `AES-256-GCM` `0600` 加密文件）；macOS 采用绑定本机硬件 `IOPlatformUUID` 与当前用户的 `AES-256-GCM`（`HKDF-SHA256`）`0600` 加密文件（`~/Library/Application Support/com.outspike.app/.youtube_api_key`），彻底杜绝开源 ad-hoc 签名在 macOS 启动或升级时反复弹出钥匙串密码框。设置环境变量 `OUTSPIKE_YOUTUBE_API_KEY`（例如搭配 `op run`）即可纯内存注入密钥、硬盘零落盘。
- **独立沙箱目录**：设置环境变量 `OUTSPIKE_CONFIG_DIR=/path/to/dir` 即可与个人数据库、缓存和凭据库完全隔离运行（目录明细见 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)）。

## 更新日志与版本发布

所有面向用户的版本演进均遵循 [Keep a Changelog 1.1.0](https://keepachangelog.com/zh-CN/1.1.0/) 与 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/) 规范记录于 [CHANGELOG.md](CHANGELOG.md)，各平台预编译安装包发布于 [GitHub Releases](https://github.com/wuyexiong/outspike/releases)。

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
