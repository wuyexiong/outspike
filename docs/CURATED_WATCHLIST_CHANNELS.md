# Outspike 精选垂直 YouTube 频道观察池（5 大分组 · 80 个核验频道）

> **用途**：面向 **AI / 计算机与底层系统 / 独立 App 与出海 SaaS / 创业与一人公司 / 商业模式与科技战略** 5 大方向的高信噪比 YouTube 源频道清单（兼顾行业头部标杆、中腰部垂类专家、低粉黑马/独立开发者与官方一手源）。  
> **配合功能**：可直接导入 Outspike 左侧「黑马号观察（Watchlist）」分组雷达（Step 4.2 已支持分组批量导入与 **0 配额官方 RSS 今日快扫**，全量 80 个频道刷一次今日热榜仅耗约 **20--30 点** API 配额）。

---

## 一键导入 Outspike 的方法

仓库同时提供了与 `outspike-storage::watchlist_io` 100% 兼容的两种现成导入文件（直接选文件或全选粘贴进 Watchlist 的「导入」弹窗即可）：

- **JSON 分组清单（推荐）**：[curated_watchlist_channels.json](curated_watchlist_channels.json)（内置 5 个 `groups` 分组、精确 `@handle` 与频道标题）
- **TXT 分组清单**：[curated_watchlist_channels.txt](curated_watchlist_channels.txt)（标准 `[Group Name]` 分段格式，方便你直接删减或追加自己的频道）

> **首次导入配额提示**：首次将 80 个 `@handle` 解析为永久 `channel_id` 约耗 **80 点**（每频道 1 点 `channels.list(forHandle)`，仅首次解析一次，之后永久写入本地 SQLite）；后续日常点击「RSS 今日快扫」仅通过 0 配额官方 RSS 探测新片 + 每 50 条视频 1 点批量查播放量。如果想先小规模试用，可以从 TXT 中先挑 15--30 个贴贴导入。

---

## Group 1: `AI & Agents`（AI 前沿、智能体与编程工作流 · 18 个）

| 频道名称 | Handle | 层级 | 核心看点 / 选题价值 |
| :--- | :--- | :--- | :--- |
| Fireship | `@Fireship` | Flagship | 超高密度 AI / 编程热点速递，第一时间捕捉全网爆点词 |
| Andrej Karpathy | `@AndrejKarpathy` | Flagship | 大模型与深度学习第一性原理，每发必成年度级长片标杆 |
| AI Explained | `@aiexplained-official` | Mid-Large | 模型能力基准、实测与行业真相拆解，全网极高信噪比 |
| Two Minute Papers | `@TwoMinutePapers` | Flagship | 前沿 AI 论文与视觉/生成突破可视化解读 |
| Matthew Berman | `@matthew_berman` | Mid | 开源模型、本地部署、Coding Agent 实测对比 |
| Matt Wolfe | `@mreflow` | Flagship | 每周 AI 产业与工具新品全景汇总，适合扫新产品选题 |
| Yannic Kilcher | `@YannicKilcher` | Mid | 顶级 AI 论文逐页硬核拆解与争议评述 |
| Cole Medin | `@colemedin` | Rising/Mid | MCP、AI Coding Agent、RAG 与工程落地实战工作流 |
| IndyDevDan | `@IndyDevDan` | Rising | Agentic Coding、Claude Code 与多智能体工程，极高信噪比黑马 |
| AI Jason | `@AIJason` | Mid | AI 应用工程、Context Engineering 与多 Agent 系统搭建 |
| David Ondrej | `@DavidOndrej` | Rising/Mid | 实战派 AI Agent 搭建、新模型与编程工具第一时间首测 |
| Sam Witteveen | `@SamWitteveen` | Mid | LLM / Agent / LangGraph 代码级深度拆解与实验 |
| Wes Roth | `@WesRoth` | Mid | AI 头部实验室动态、AGI 进展与产业风向追踪 |
| Riley Brown | `@rileybrownai` | Rising/Mid | Vibe Coding、AI App 快速原型与独立产品实战 |
| Nick Saraev | `@nicksaraev` | Mid | AI 自动化工作流、Make/n8n 与商业变现案例 |
| Nate Herk | `@nateherk` | Rising/Mid | n8n 与 AI Agent 自动化实战，高互动教程包装范本 |
| Anthropic | `@anthropic-ai` | Official | Claude / Claude Code / MCP 官方工程实践与开发者演讲 |
| AI Engineer | `@AIEngineer` | Official | 全球 AI 工程师大会一线实战演讲，最密集的生产级架构案例 |

---

## Group 2: `CS & Systems`（计算机科学、底层系统与软件架构 · 16 个）

| 频道名称 | Handle | 层级 | 核心看点 / 选题价值 |
| :--- | :--- | :--- | :--- |
| 3Blue1Brown | `@3blue1brown` | Flagship | 数学与神经网络可视化叙事天花板，顶级科普视觉参考 |
| Computerphile | `@Computerphile` | Flagship | 经典计算机底层原理、安全、算法与编译科普 |
| Ben Eater | `@BenEater` | Flagship | 从零面包板搭 8 位 CPU 与网卡，硬核计算机底层标杆 |
| ByteByteGo | `@ByteByteGo` | Flagship | 分布式系统设计、高并发与数据库架构图解 |
| Theo - t3.gg | `@theo` | Mid-Large | 现代全栈、AI 编程工具、工程选型与技术圈热议锐评 |
| ThePrimeTime | `@ThePrimeTimeagen` | Flagship | 软件工程实践、性能哲学与开源圈热议话题高能拆解 |
| Low Level | `@LowLevel` | Mid-Large | 操作系统、内存安全、底层漏洞与 C/Rust 底层机制 |
| Core Dumped | `@CoreDumped` | Rising/Mid | 操作系统、CPU 缓存、并发与内存动画神作，强爆款体质 |
| Hussein Nasser | `@hnasr` | Mid | 数据库内核、网络协议与后端系统深度工程剖析 |
| Jon Gjengset | `@jongjengset` | Mid | Rust 并发、异步运行时与底层系统工程深度直播 |
| No Boilerplate | `@NoBoilerplate` | Mid | 高密度 Rust / 工程哲学短片，标题钩子与快节奏叙事极强 |
| Dreams of Code | `@dreamsofcode` | Rising/Mid | Go / Rust / 终端工具链与现代开发者架构实战 |
| Code Aesthetic | `@CodeAesthetic` | Mid | 软件工程可读性与架构美学，低更频率超高爆款率标杆 |
| ArjanCodes | `@ArjanCodes` | Mid | Python 软件架构、重构与工程设计模式实战 |
| Sebastian Lague | `@SebastianLague` | Flagship | 图形学、仿真与算法从零实现纪录片，极致视听叙事 |
| Acerola | `@Acerola_t` | Rising/Mid | 图形学与渲染管线硬核拆解，强个人风格高留存黑马 |

---

## Group 3: `Indie App & SaaS`（独立 App、出海工具与 Micro-SaaS · 16 个）

| 频道名称 | Handle | 层级 | 核心看点 / 选题价值 |
| :--- | :--- | :--- | :--- |
| Starter Story | `@starterstory` | Flagship | 独立开发者、Micro-SaaS 与移动 App 真实营收访谈金矿 |
| Marc Lou | `@marclou` | Mid | 极速出货、Build in Public、Indie SaaS 营销与收入复盘 |
| Takuya Matsuyama | `@craftzdog` | Mid | Inkdrop 一人 App 长期变现、极简工作流与独立开发日常 |
| Chris Raroque | `@chrisraroque` | Rising | 独立 iOS App 真实收入公开、产品设计与增长实验 |
| Adam Lyttle | `@adamlyttleapps` | Rising | 独立 iOS 开发者公开 App Store 收入与小工具矩阵打法 |
| Jack Friks | `@jackfriks` | Rising | 独立 App 增长、短视频 UGC 冷启动与真实 RevenueCat 复盘 |
| Steven Cravotta | `@stevencravotta` | Rising | 消费级移动 App 从 0 到百万下载的增长与变现拆解 |
| Simon Hoiberg | `@SimonHoiberg` | Mid | Micro-SaaS 独立创业、定位策略与无融资软件增长 |
| Buildercult | `@buildercultai` | Rising/Outlier | 低粉连爆型标杆，专注 AI App 与小团队赚钱应用深度拆解 |
| Rough Cut Pete | `@roughcutpete` | Rising/Outlier | 极高异常倍数低粉黑马，独立产品与科技反击战故事拆解 |
| RevenueCat | `@RevenueCat` | Official | 移动订阅 App 付费墙、定价基准与年度订阅状态报告 |
| Superwall | `@superwall` | Official/Rising | 移动端 Paywall 转化实验、Onboarding 拆解与增长访谈 |
| AppMasters | `@appmasters` | Mid | ASO 应用商店优化、下载增长与中小 App 变现策略 |
| Sean Allen | `@seanallen` | Mid | iOS / SwiftUI 独立开发生态与开发者商业化思考 |
| Indie Worldwide | `@IndieWorldwide` | Rising | 全球独立黑客社群访谈与微 SaaS 实战复盘 |
| Supabase | `@Supabase` | Official | 开源后端与 AI / 独立开发生态前沿实践与产品发布 |

---

## Group 4: `Startups & Founders`（创业实战、一人公司与产品增长 · 15 个）

| 频道名称 | Handle | 层级 | 核心看点 / 选题价值 |
| :--- | :--- | :--- | :--- |
| Y Combinator | `@ycombinator` | Flagship | 全球顶级孵化器：AI 创业方向、PMF、定价与最新赛道风向 |
| Greg Isenberg | `@GregIsenberg` | Mid | AI 时代一人公司、社区驱动产品与高频商业点子拆解 |
| My First Million | `@MyFirstMillionPod` | Flagship | 高频挖掘冷门赚钱生意、新兴赛道与互联网商业机会 |
| Lenny's Podcast | `@LennysPodcast` | Mid-Large | 顶级产品经理与增长负责人深度方法论访谈 |
| MicroConf | `@MicroConf` | Mid | Bootstrapped 无融资 SaaS 创业实战经验与大会演讲 |
| a16z | `@a16z` | Flagship | 硅谷顶级 VC 对 AI 应用层、基础设施与商业变局的一线判断 |
| 20VC | `@20VC` | Mid | 顶级创始人与投资人访谈，拆解增长、估值与单位经济 |
| No Priors | `@NoPriorsPodcast` | Rising/Mid | 聚焦前沿 AI 创业公司与核心创始人深度对话 |
| Dwarkesh Patel | `@DwarkeshPatel` | Flagship | 全球最高密度 AI 领袖与科技思想家深度长访谈 |
| Noah Kagan | `@noahkagan` | Flagship | AppSumo 创始人，实战验证点子、冷启动与百万美金生意拆解 |
| Dan Martell | `@danmartell` | Flagship | SaaS 增长、定价、复制化交付与创始人经营心法 |
| Alex Hormozi | `@AlexHormozi` | Flagship | Offer 设计、获客漏斗与高客单转化模型拆解 |
| Liam Ottley | `@liamottley` | Mid | AI 创业机会、AI Agency 与垂直行业商业落地案例 |
| Brett Malinowski | `@TheBrettWay` | Rising/Mid | 一人公司、AI 产品创意与细分互联网创业拆解 |
| Dan Koe | `@DanKoeTalks` | Flagship | 超级个体 / 一人公司内容杠杆与数字产品变现体系 |

---

## Group 5: `Business & Tech Forensics`（商业模式法医拆解、科技纪录片与宏观经济 · 15 个）

| 频道名称 | Handle | 层级 | 核心看点 / 选题价值 |
| :--- | :--- | :--- | :--- |
| ColdFusion | `@ColdFusion` | Flagship | 科技巨头兴衰、工程奇迹与商业历史纪录片标杆 |
| MagnatesMedia | `@MagnatesMedia` | Flagship | 电影级商业帝国崛起与崩塌叙事拆解 |
| Modern MBA | `@ModernMBA` | Mid-Large | 极高深度商业战略与公司财务/运营模式法医拆解 |
| Asianometry | `@Asianometry` | Mid-Large | 半导体、硬件供应链、亚洲科技产业与商业史深挖 |
| Logically Answered | `@LogicallyAnswered` | Mid | 科技公司商业策略、AI 变局与资本估值泡沫拆解 |
| Company Man | `@companyman` | Flagship | 公司兴衰数据复盘，强可复用固定栏目与标题母版范本 |
| How Money Works | `@HowMoneyWorks` | Flagship | 商业与金融底层逻辑拆解，高点击好奇缺口包装标杆 |
| Patrick Boyle | `@PBoyle` | Flagship | 对冲基金经理视角犀利解读金融、科技泡沫与商业热点 |
| Slidebean | `@slidebean` | Mid | 创业公司失败复盘、融资故事与商业模式拆解 |
| Acquired | `@AcquiredPodcast` | Mid-Large | 全球最深度的科技/商业巨头完整编年史长篇拆解 |
| PolyMatter | `@PolyMatter` | Flagship | 商业、地缘与全球产业链高密度视觉研究论文 |
| Wendover Productions | `@Wendoverproductions` | Flagship | 物流、航空、基础设施与隐形商业经济学拆解 |
| Economics Explained | `@EconomicsExplained` | Flagship | 宏观经济、行业定价与商业结构深度解析 |
| Visual Venture | `@visualventure` | Mid | 互联网现象、科技黑盒与数字文化商业拆解 |
| Business Insider | `@BusinessInsider` | Flagship | 商业产业专题、隐形赚钱行业与科技供应链深度报道 |
