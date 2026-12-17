use crate::{
    i18n::Locale,
    models::{HotComment, PromptTemplateKind, TeardownMaterials, TranscriptSegment, VideoOutlier},
    scoring::format_compact_views,
    transcript::partition_golden_hook,
};
use std::fmt::Write as _;

/// Input context assembled by the right-pane Teardown Inspector for one-click AI prompt generation.
#[derive(Clone, Copy, Debug)]
pub struct PromptContext<'a> {
    pub outlier: &'a VideoOutlier,
    pub materials: Option<&'a TeardownMaterials>,
    pub target_niche: Option<&'a str>,
    pub locale: Locale,
}

impl<'a> PromptContext<'a> {
    pub const fn new(outlier: &'a VideoOutlier, locale: Locale) -> Self {
        Self {
            outlier,
            materials: None,
            target_niche: None,
            locale,
        }
    }

    #[must_use]
    pub const fn with_materials(mut self, materials: &'a TeardownMaterials) -> Self {
        self.materials = Some(materials);
        self
    }

    #[must_use]
    pub const fn with_target_niche(mut self, target_niche: &'a str) -> Self {
        self.target_niche = Some(target_niche);
        self
    }
}

fn format_transcript_sections(segments: &[TranscriptSegment], locale: Locale) -> String {
    if segments.is_empty() {
        return locale
            .pick(
                "(Transcript not loaded yet — click Fetch Transcript in Outspike to include verbatim timeline.)",
                "（尚未加载时间轴字幕 — 可在 Outspike 拆解台点击提取字幕后自动嵌入逐字稿。）",
            )
            .to_owned();
    }

    let (hook_segs, body_segs) = partition_golden_hook(segments);
    let mut buf = String::new();

    let _ = writeln!(
        buf,
        "### {}",
        locale.pick(
            "Golden Opening Hook Zone (00:00 - 00:45)",
            "黄金开场留存钩子区 (00:00 - 00:45)"
        )
    );
    if hook_segs.is_empty() {
        let _ = writeln!(
            buf,
            "{}",
            locale.pick(
                "(No spoken lines in 00:00 - 00:45)",
                "（前 45 秒内无口播字幕）"
            )
        );
    } else {
        for seg in hook_segs {
            let _ = writeln!(buf, "[{}] {}", seg.timestamp_label(), seg.text);
        }
    }

    if !body_segs.is_empty() {
        let _ = writeln!(
            buf,
            "\n### {}",
            locale.pick(
                "Main Body Timeline Excerpt (00:45+)",
                "正片时间轴逐字稿节选 (00:45+)"
            )
        );
        let mut char_budget: usize = 0;
        for seg in body_segs {
            if char_budget >= 4_200 {
                let _ = writeln!(
                    buf,
                    "{}",
                    locale.pick(
                        "... [truncated remaining body segments for context budget]",
                        "... [为控制上下文长度，后续正片逐字稿已截断]"
                    )
                );
                break;
            }
            let line = format!("[{}] {}", seg.timestamp_label(), seg.text);
            char_budget += line.len();
            let _ = writeln!(buf, "{line}");
        }
    }

    buf
}

fn format_hot_comments(comments: &[HotComment], locale: Locale) -> String {
    if comments.is_empty() {
        return locale
            .pick(
                "(Top 20 hot comments not loaded yet — click Fetch Hot Comments in Outspike to include audience sentiment.)",
                "（尚未加载 Top 20 高赞评论 — 可在 Outspike 拆解台点击拉取热评后自动附带观众情绪样本。）",
            )
            .to_owned();
    }

    let mut buf = String::new();
    for (idx, c) in comments.iter().take(20).enumerate() {
        let clean_text = c.text.replace('\n', " ");
        let _ = writeln!(
            buf,
            "{}. [{} {}] @{}: {}",
            idx + 1,
            c.like_count,
            locale.pick("likes", "赞"),
            c.author,
            clean_text
        );
    }
    buf
}

fn format_evidence_dossier(ctx: &PromptContext<'_>) -> String {
    let v = ctx.outlier;
    let loc = ctx.locale;
    let mut buf = String::with_capacity(2_048);

    let streak_str = if v.is_consistent_winner {
        loc.pick(
            "Yes (Consistent Multi-Hit Streak Channel)",
            "是（连爆体质黑马频道）",
        )
    } else {
        loc.pick("Single Breakout Spike", "单点异常爆款突围")
    };

    let _ = writeln!(
        buf,
        "## {}",
        loc.pick(
            "Outlier Telemetry & Evidence Dossier",
            "异常爆款硬核数据与证据档案"
        )
    );
    let _ = writeln!(buf, "- {}: {}", loc.pick("Title", "视频标题"), v.title);
    let _ = writeln!(buf, "- {}: {}", loc.pick("Video URL", "原片链接"), v.url);
    let _ = writeln!(
        buf,
        "- {}: {}",
        loc.pick("Thumbnail URL", "高清封面原图"),
        v.thumbnail_url
    );
    let _ = writeln!(
        buf,
        "- {}: {} ({})",
        loc.pick("Content Archetype", "内容形态"),
        v.content_style.label(loc),
        v.lane_label
    );
    let _ = writeln!(
        buf,
        "- {}: {} ({}) | {}: {}",
        loc.pick("Channel", "频道"),
        v.channel_title,
        v.channel_handle,
        loc.pick("Subscribers", "当前订阅数"),
        format_compact_views(v.subs)
    );
    let _ = writeln!(
        buf,
        "- {}: {} ({} {}, {} {}/day, {} {})",
        loc.pick("Total Views", "该片总播放"),
        format_compact_views(v.views),
        v.age_days,
        loc.pick("days old", "天前发布"),
        format_compact_views(v.views_per_day),
        loc.pick("views", "播放"),
        loc.pick("Duration", "片长"),
        v.duration_fmt
    );
    let _ = writeln!(
        buf,
        "- {}: {} -> {}: {}x | {}: {}x",
        loc.pick("Channel Long-Form Median", "频道近15期长片中位数"),
        format_compact_views(v.median_views),
        loc.pick("Outlier Multiplier", "中位数异常倍数"),
        v.outlier_multiplier,
        loc.pick("Views-to-Subs Ratio", "播粉比"),
        v.views_to_subs
    );
    let _ = writeln!(
        buf,
        "- {}: {} {}: {} | {}: {}",
        loc.pick("Engagement", "互动指标"),
        format_compact_views(v.likes),
        loc.pick("likes, comments", "点赞，评论数"),
        format_compact_views(v.comments),
        loc.pick("Channel Pattern", "爆款模式"),
        streak_str
    );

    if !v.recent_uploads.is_empty() {
        let samples: Vec<String> = v
            .recent_uploads
            .iter()
            .take(8)
            .map(|u| format!("{} ({})", format_compact_views(u.views), u.title))
            .collect();
        let _ = writeln!(
            buf,
            "- {}: {}",
            loc.pick("Recent Sibling Uploads Baseline", "同频道近期作品播放基线"),
            samples.join(" | ")
        );
    }

    if !v.description.trim().is_empty() {
        let one_line = v
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(
            buf,
            "- {}: {}",
            loc.pick("Description Excerpt", "简介摘要"),
            one_line
        );
    }

    let comments_slice: &[HotComment] = ctx.materials.map_or(&[], |m| m.comments.as_slice());
    let transcript_slice: &[TranscriptSegment] =
        ctx.materials.map_or(&[], |m| m.transcript.as_slice());

    let _ = writeln!(
        buf,
        "\n## {}\n{}",
        loc.pick("Top Audience Hot Comments", "高赞观众热评样本 (Top 20)"),
        format_hot_comments(comments_slice, loc)
    );
    let _ = writeln!(
        buf,
        "\n## {}\n{}",
        loc.pick("Timeline Transcript", "时间轴字幕逐字稿"),
        format_transcript_sections(transcript_slice, loc)
    );

    buf
}

/// Assembles one of the 4 built-in bilingual forensic AI teardown prompts (strictly zero Emoji).
pub fn build_forensic_prompt(kind: PromptTemplateKind, ctx: &PromptContext<'_>) -> String {
    let dossier = format_evidence_dossier(ctx);
    let target_niche = ctx
        .target_niche
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            ctx.locale.pick(
                "my creator channel / independent product niche",
                "我的自媒体频道 / 目标创作赛道",
            )
        });

    match (kind, ctx.locale) {
        (PromptTemplateKind::FullForensicTeardown, Locale::En) => format!(
            "# Role: YouTube Low-Subscriber Outlier Forensic Analyst\n\
             Analyze why this low-subscriber video achieved a massive algorithmic breakout ({mult}x channel median, {v2s}x subscriber base) without relying on existing creator fame.\n\n\
             {dossier}\n\
             ## Required Forensic Deliverables\n\
             1. **Algorithmic Breakout Root Cause**: Identify the exact market/psychological demand validated by this topic that allowed a small channel to pierce cold-start recommendation pools.\n\
             2. **Packaging Synergy (Title x Thumbnail)**: Explain how the title and visual composition create an immediate curiosity gap without repeating words.\n\
             3. **Opening 45-Second Retention Architecture**: Dissect how the 00:00 - 00:45 hook confirms click expectations, raises stakes, and blocks early swipe-away.\n\
             4. **Audience Emotional Resonance**: Extract the top 3 unmet desires, debates, or emotional triggers revealed in the Top 20 viewer comments.\n\
             5. **Replicable Playbook**: Distill a concrete, reusable topic + packaging + hook formula tailored for {target_niche}.\n",
            mult = ctx.outlier.outlier_multiplier,
            v2s = ctx.outlier.views_to_subs,
        ),
        (PromptTemplateKind::FullForensicTeardown, Locale::ZhCn) => format!(
            "# 角色设定：YouTube 低粉黑马爆款法医级拆解专家\n\
             请站在摆脱“大 V 粉丝滤镜偏差”的客观算法视角，深度逆向这条低订阅视频为何能跑出频道平时中位数 {mult}x、播粉比 {v2s}x 的极端突围表现。\n\n\
             {dossier}\n\
             ## 必须输出的五步法医拆解报告\n\
             1. **冷启动破圈底层归因**：该选题切中了哪一个高密度认知盲区、利益痛点或反常识冲突，使其在无粉丝基数的情况下打穿首页推荐池？\n\
             2. **外包装点击协同（封面 x 标题）**：标题与封面视觉锚点是如何分工制造“好奇心缺口”而非机械复读的？\n\
             3. **前 45 秒黄金留存骨架**：结合 `00:00 - 00:45` 逐字稿，拆解作者如何在第一句话兑现点击预期、建立可信度并埋下悬念开环。\n\
             4. **评论区观众情绪透视**：从 Top 20 高赞热评中提炼观众最强烈的情绪共鸣点、争议槽点以及尚未被满足的追问（下一期爆款选题金矿）。\n\
             5. **可复用爆款母版公式**：提炼一套可直接迁移到【{target_niche}】的“选题句式 + 封面构图 + 开场 45 秒结构”执行清单。\n",
            mult = ctx.outlier.outlier_multiplier,
            v2s = ctx.outlier.views_to_subs,
        ),
        (PromptTemplateKind::CtrPackagingDiagnosis, Locale::En) => format!(
            "# Role: High-CTR YouTube Packaging & 180px Mobile Feed Strategist\n\
             Conduct a surgical CTR packaging audit on this proven outlier video.\n\n\
             {dossier}\n\
             ## Required CTR Packaging Audit\n\
             1. **Title x Thumbnail Complementarity (Anti-Parrot Test)**: Map what the thumbnail shows visually versus what the title reveals verbally, and pinpoint the exact cognitive gap between them.\n\
             2. **180px Mobile Feed Legibility Diagnosis**: Evaluate focal contrast, visual hierarchy, number/entity anchors, and cognitive load within a 0.8-second scroll window.\n\
             3. **Title Trigger Mechanics**: Deconstruct power words, specificity numbers, authority/proof cues, and reading cadence.\n\
             4. **5 High-CTR Packaging Variations**: Generate 5 upgraded [Thumbnail Visual Brief + Non-Repeating Title] pairs adapted for {target_niche}.\n"
        ),
        (PromptTemplateKind::CtrPackagingDiagnosis, Locale::ZhCn) => format!(
            "# 角色设定：高点击率（High-CTR）封面与标题包装诊断总监\n\
             请对这条已获真实流量验证的低粉爆款进行外包装点击率缺口（Curiosity Gap）专项解剖。\n\n\
             {dossier}\n\
             ## 必须输出的 CTR 外包装诊断报告\n\
             1. **图文互补与反鹦鹉学舌检验**：拆解封面画面承担了什么直觉冲击，标题文字补充了什么反差信息，两者合体产生了怎样的推理缺口？\n\
             2. **180px 手机信息流微缩可读性审计**：评估在移动端 0.8 秒划屏视窗下的视觉主次焦点、数字/实体锚点对比度与极简信息密度。\n\
             3. **标题心理触发器拆解**：逐词剖析标题中的具体数字、身份反差、损失厌恶或揭秘动词是如何拉高点击冲动的。\n\
             4. **5 组高点击包装实战变体**：面向【{target_niche}】，严格遵循“封面极简视觉锚点 + 标题不复读互补”原则，给出 5 组可直接落地的【封面构图指令 + 标题】组合。\n"
        ),
        (PromptTemplateKind::GoldenHookReverse, Locale::En) => format!(
            "# Role: YouTube Retention Engineer (00:00 - 00:45 Golden Hook Specialist)\n\
             Perform a line-by-line retention reverse-engineering of the opening 45 seconds of this outlier video.\n\n\
             {dossier}\n\
             ## Required Hook Engineering Breakdown\n\
             1. **00:00 - 00:05 Click Confirmation & Pattern Interrupt**: How does the very first sentence validate the viewer's click while avoiding generic greetings?\n\
             2. **Sentence-by-Sentence Beat Map (00:00 - 00:45)**: Tag every line in the Golden Hook Zone by its psychological function (Click Payoff / Credibility Proof / Stakes Escalation / Open Loop / Act-1 Pivot).\n\
             3. **Information Density & Pacing Cadence**: Analyze sentence length, concrete nouns/numbers per 10 seconds, and friction removal.\n\
             4. **Reusable 45-Second Hook Blueprint**: Write a structural 45-second beat outline (intent per 10-second block, without stiff filler) adapted to {target_niche}.\n"
        ),
        (PromptTemplateKind::GoldenHookReverse, Locale::ZhCn) => format!(
            "# 角色设定：YouTube 黄金前 45 秒留存率逆向工程师\n\
             请聚焦上方档案中的 `00:00 - 00:45` 黄金开场钩子区逐字稿，逐句逆向其防划走留存机制。\n\n\
             {dossier}\n\
             ## 必须输出的前 45 秒钩子逆向工程报告\n\
             1. **00:00 - 00:05 首句兑现与零废话切入**：作者是如何砍掉传统寒暄自嗨、在头 5 秒内瞬间兑现封面标题承诺的？\n\
             2. **00:00 - 00:45 逐句节拍拆解表**：按时间轴逐句标注每一段话承担的心理职能（兑现预期 / 亮出硬核证据或工作量 / 拉高代价与冲突 / 抛出主悬念开环 / 丝滑切入第一幕）。\n\
             3. **信息密度与节奏控制**：分析每 10 秒内的具体数字/具象名词密度，以及它是如何压制前 30 秒观众流失悬崖的。\n\
             4. **45 秒留存钩子迁移大纲**：针对【{target_niche}】，输出一份按 10 秒为单位的开场视听与叙事意图分镜骨架（锁定每拍心理抓手，不写生硬套话）。\n"
        ),
        (PromptTemplateKind::CrossNicheAdaptation, Locale::En) => format!(
            "# Role: Cross-Niche Viral Structural Architect\n\
             Extract the domain-agnostic viral skeleton from this outlier video and transplant it cleanly into **{target_niche}**.\n\n\
             {dossier}\n\
             ## Required Cross-Niche Adaptation Blueprint\n\
             1. **Skeleton Extraction (De-Domainization)**: Strip away the original industry nouns and express the pure structural tension formula in 2 sentences.\n\
             2. **Audience Equivalency Mapping**: Map the original video's villain/friction, proof mechanism, and payoff onto concrete equivalents inside **{target_niche}**.\n\
             3. **3 Concrete Adapted Episode Proposals**: For **{target_niche}**, propose 3 distinct outlier concepts, each including:\n\
                - Adapted Title + 180px Thumbnail Visual Anchor\n\
                - Core Contrarian Thesis & Proof Asset Needed\n\
                - 00:00 - 00:45 Opening Hook Beat Sequence & Act Progression\n"
        ),
        (PromptTemplateKind::CrossNicheAdaptation, Locale::ZhCn) => format!(
            "# 角色设定：跨赛道“借骨还魂”爆款结构移植总师\n\
             请剥离原片表面的行业名词，提取其经过算法验证的底层爆款叙事骨架，并将其跨界移植到目标赛道：**【{target_niche}】**。\n\n\
             {dossier}\n\
             ## 必须输出的跨赛道借骨改编蓝图\n\
             1. **去行业化母体骨架提取**：抽掉原片的具体名词，用两句话精准概括其底层的“反差张力结构 + 证据链推进逻辑”。\n\
             2. **跨界角色与痛点等价映射表**：将原片中的“靶子/痛点、硬核实证筹码、高潮爽点或认知颠覆”逐一映射为【{target_niche}】中的本土化等价物。\n\
             3. **3 套可直接开拍的跨界改编企划**：围绕【{target_niche}】给出 3 个差异化爆款选题方案，每个方案必须包含：\n\
                - 互补型标题 + 180px 手机端高辨识度封面视觉锚点\n\
                - 核心反常识论点与需要准备的实证素材\n\
                - `00:00 - 00:45` 开场钩子节拍推进与全片分幕转折骨架\n"
        ),
    }
}
