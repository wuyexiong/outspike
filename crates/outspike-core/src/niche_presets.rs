use crate::models::{NichePack, RadarMode};

pub const PACK_INDIE_SAAS: &str = "indie_saas";
pub const PACK_TECH_AI: &str = "tech_ai";
pub const PACK_BIZ_FINANCE: &str = "biz_finance";
pub const PACK_ENGLISH_LANG: &str = "english_lang";
pub const PACK_TRAVEL_VLOG: &str = "travel_vlog";
pub const PACK_CYCLING_GEAR: &str = "cycling_gear";
pub const PACK_PETS_ANIMALS: &str = "pets_animals";
pub const PACK_GAMING_DEV: &str = "gaming_dev";
pub const PACK_PRODUCTIVITY: &str = "productivity";

/// Allowed Lucide `IconName` identifiers for Niche Packs (strictly zero Emoji).
pub const CURATED_PACK_ICONS: &[&str] = &[
    "Rocket",
    "Cpu",
    "Briefcase",
    "Languages",
    "Compass",
    "Bike",
    "PawPrint",
    "Gamepad2",
    "Layers",
    "Camera",
    "Video",
    "Music",
    "Mic",
    "Code",
    "Terminal",
    "GraduationCap",
    "Dumbbell",
    "Utensils",
    "Wrench",
    "BookOpen",
    "ChartColumn",
    "Sparkles",
    "Globe",
    "Radar",
];

/// Returns `true` if `text` contains any Unicode Emoji codepoints or variation selectors
/// prohibited by Outspike's Zero-Emoji visual specification.
pub fn contains_forbidden_emoji(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch as u32,
            0x2600..=0x27BF
                | 0xFE0F
                | 0x1F000..=0x1F2FF
                | 0x1F300..=0x1FAFF
        )
    })
}

/// Generates a deterministic, collision-free ASCII slug ID (`user_<slug>`) for a newly created
/// custom Niche Pack. Never starts with `"custom:"` and never collides with existing IDs.
pub fn generate_custom_pack_id(name_en: &str, name_zh: &str, existing_ids: &[&str]) -> String {
    let raw_slug: String = name_en
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();

    let mut clean_slug = String::with_capacity(raw_slug.len());
    let mut prev_underscore = true;
    for ch in raw_slug.chars() {
        if ch == '_' {
            if !prev_underscore {
                clean_slug.push('_');
                prev_underscore = true;
            }
        } else {
            clean_slug.push(ch);
            prev_underscore = false;
        }
    }
    while clean_slug.ends_with('_') {
        clean_slug.pop();
    }

    let base_stem = if clean_slug.is_empty() {
        // Stable deterministic hash suffix for CJK-only names
        let mut h: u32 = 2_166_136_261;
        for b in name_zh.trim().as_bytes() {
            h ^= u32::from(*b);
            h = h.wrapping_mul(16_777_619);
        }
        format!("user_pack_{h:08x}")
    } else {
        let truncated: String = clean_slug.chars().take(28).collect();
        format!("user_{}", truncated.trim_end_matches('_'))
    };

    if !existing_ids.iter().any(|existing| *existing == base_stem) {
        return base_stem;
    }

    for suffix in 2_u32..10_000 {
        let candidate = format!("{base_stem}_{suffix}");
        if !existing_ids.iter().any(|existing| *existing == candidate) {
            return candidate;
        }
    }
    format!("{base_stem}_custom")
}

/// Returns the 9 built-in creator Niche Packs defined in PRD Section 7.
///
/// Upgraded in Stage 5 / Step 5.1 to a dual-layer mixed ratio for `RadarMode::Outlier`
/// (`order=relevance`): 3 high-purity packaging sentence hooks + 3 medium-granularity sub-niche
/// topic terms per pack (strictly Zero-Emoji).
pub fn builtin_niche_packs() -> Vec<NichePack> {
    vec![
        NichePack {
            id: PACK_INDIE_SAAS.to_owned(),
            name_en: "Indie SaaS & Apps".to_owned(),
            name_zh: "独立开发与赚钱应用".to_owned(),
            icon: "Rocket".to_owned(),
            queries: vec![
                "how this simple app makes month".to_owned(),
                "boring app quietly makes month".to_owned(),
                "we studied apps making".to_owned(),
                "micro saas revenue breakdown".to_owned(),
                "indie app paywall onboarding".to_owned(),
                "solo developer saas case study".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 10,
        },
        NichePack {
            id: PACK_TECH_AI.to_owned(),
            name_en: "Tech, AI & Coding".to_owned(),
            name_zh: "科技 AI 与开源工程".to_owned(),
            icon: "Cpu".to_owned(),
            queries: vec![
                "why developers are switching to".to_owned(),
                "exposed the truth about vibe coding".to_owned(),
                "how this developer tool makes".to_owned(),
                "ai coding agent workflow".to_owned(),
                "open source github repo breakdown".to_owned(),
                "local llm developer setup".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 20,
        },
        NichePack {
            id: PACK_BIZ_FINANCE.to_owned(),
            name_en: "Business & Forensics".to_owned(),
            name_zh: "商业法医与财经纪录".to_owned(),
            icon: "Briefcase".to_owned(),
            queries: vec![
                "the hidden business model of".to_owned(),
                "why actually loses money".to_owned(),
                "quietly owns billion company".to_owned(),
                "startup unit economics breakdown".to_owned(),
                "pricing psychology case study".to_owned(),
                "bootstrapped company business breakdown".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 30,
        },
        NichePack {
            id: PACK_ENGLISH_LANG.to_owned(),
            name_en: "English & Languages".to_owned(),
            name_zh: "英语学习与语言习得".to_owned(),
            icon: "Languages".to_owned(),
            queries: vec![
                "how to actually become fluent in english".to_owned(),
                "stop learning english like this".to_owned(),
                "english speaking habit changed".to_owned(),
                "shadowing english pronunciation method".to_owned(),
                "comprehensible input language routine".to_owned(),
                "advanced english listening practice".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 40,
        },
        NichePack {
            id: PACK_TRAVEL_VLOG.to_owned(),
            name_en: "Travel & Cinematic".to_owned(),
            name_zh: "旅行探索与旅拍攻略".to_owned(),
            icon: "Compass".to_owned(),
            queries: vec![
                "things to know before visiting".to_owned(),
                "most underrated city in".to_owned(),
                "tourist traps to avoid in".to_owned(),
                "solo travel budget breakdown".to_owned(),
                "digital nomad cost of living".to_owned(),
                "backpacking itinerary honest guide".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 50,
        },
        NichePack {
            id: PACK_CYCLING_GEAR.to_owned(),
            name_en: "Cycling & Outdoors".to_owned(),
            name_zh: "骑行摩旅与户外装备".to_owned(),
            icon: "Bike".to_owned(),
            queries: vec![
                "cycling gear i wish i bought sooner".to_owned(),
                "why cyclists are switching to".to_owned(),
                "cheap vs expensive road bike".to_owned(),
                "bikepacking setup gear list".to_owned(),
                "gravel bike wheelset tire review".to_owned(),
                "endurance road bike fit guide".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 60,
        },
        NichePack {
            id: PACK_PETS_ANIMALS.to_owned(),
            name_en: "Pets & Animals".to_owned(),
            name_zh: "宠物科普与萌宠生活".to_owned(),
            icon: "PawPrint".to_owned(),
            queries: vec![
                "things dog owners do wrong".to_owned(),
                "living with dog honest".to_owned(),
                "what your cat is trying to tell you".to_owned(),
                "cat behavior body language science".to_owned(),
                "vet pet nutrition breakdown".to_owned(),
                "planted aquascape build guide".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 70,
        },
        NichePack {
            id: PACK_GAMING_DEV.to_owned(),
            name_en: "Gaming & Indie Dev".to_owned(),
            name_zh: "游戏深度解析与独游".to_owned(),
            icon: "Gamepad2".to_owned(),
            queries: vec![
                "million wishlists then the crash".to_owned(),
                "why game failed after hype".to_owned(),
                "how this indie game sold copies".to_owned(),
                "indie game steam launch postmortem".to_owned(),
                "roguelike game design breakdown".to_owned(),
                "solo game devlog architecture".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 80,
        },
        NichePack {
            id: PACK_PRODUCTIVITY.to_owned(),
            name_en: "Productivity & Life".to_owned(),
            name_zh: "效率系统与极简自律".to_owned(),
            icon: "Layers".to_owned(),
            queries: vec![
                "productivity system that actually works".to_owned(),
                "boring habits changed my life".to_owned(),
                "how i organize my entire life in".to_owned(),
                "obsidian second brain workflow".to_owned(),
                "deep work focus routine".to_owned(),
                "plain text note taking system".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: true,
            sort_order: 90,
        },
    ]
}

/// Finds a built-in pack by ID.
pub fn find_builtin_pack(pack_id: &str) -> Option<NichePack> {
    builtin_niche_packs().into_iter().find(|p| p.id == pack_id)
}

/// High-recall 1--3 word topic queries tailored for `order=viewCount` short-window scans in
/// `RadarMode::FreshBreakout` (`24h / 5d / 7d / 14d` across all 9 built-in Niche Packs).
///
/// Custom user-defined Niche Packs return `None` here and automatically fall back to their
/// own `pack.queries` via [`resolve_queries_for_pack_mode`] / [`effective_pack_for_mode`].
pub fn fresh_breakout_queries_for_pack(pack_id: &str) -> Option<&'static [&'static str]> {
    match pack_id {
        PACK_INDIE_SAAS => Some(FRESH_INDIE_SAAS_QUERIES),
        PACK_TECH_AI => Some(FRESH_TECH_AI_QUERIES),
        PACK_BIZ_FINANCE => Some(FRESH_BIZ_FINANCE_QUERIES),
        PACK_ENGLISH_LANG => Some(FRESH_ENGLISH_LANG_QUERIES),
        PACK_TRAVEL_VLOG => Some(FRESH_TRAVEL_VLOG_QUERIES),
        PACK_CYCLING_GEAR => Some(FRESH_CYCLING_GEAR_QUERIES),
        PACK_PETS_ANIMALS => Some(FRESH_PETS_ANIMALS_QUERIES),
        PACK_GAMING_DEV => Some(FRESH_GAMING_DEV_QUERIES),
        PACK_PRODUCTIVITY => Some(FRESH_PRODUCTIVITY_QUERIES),
        _ => None,
    }
}

/// Returns all configured seed queries (trimmed, non-empty, including paused ones) for `pack`
/// under `mode`, before filtering out `pack.disabled_queries`.
pub fn raw_queries_for_pack_mode(pack: &NichePack, mode: RadarMode) -> Vec<String> {
    if mode == RadarMode::FreshBreakout
        && pack.is_builtin
        && let Some(fresh) = fresh_breakout_queries_for_pack(&pack.id)
    {
        return fresh.iter().map(|q| (*q).to_owned()).collect();
    }
    pack.queries
        .iter()
        .map(|q| q.trim())
        .filter(|q| !q.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Resolves the active (non-paused) seed queries for `pack` under `mode`, switching built-in packs
/// to high-recall 1--3 word topic seeds in [`RadarMode::FreshBreakout`] while falling back cleanly
/// to `pack.queries` for custom or unconfigured packs and excluding `pack.disabled_queries`.
pub fn resolve_queries_for_pack_mode(pack: &NichePack, mode: RadarMode) -> Vec<String> {
    raw_queries_for_pack_mode(pack, mode)
        .into_iter()
        .filter(|q| !pack.is_query_disabled(q))
        .collect()
}

/// Returns a cloned [`NichePack`] with mode-resolved active `queries` (excluding `disabled_queries`)
/// while preserving `id`, names, icon, language, and subscriber defaults so results merge into the
/// same pack pool cleanly.
pub fn effective_pack_for_mode(pack: &NichePack, mode: RadarMode) -> NichePack {
    let mut resolved = pack.clone();
    resolved.queries = resolve_queries_for_pack_mode(pack, mode);
    resolved.disabled_queries.clear();
    resolved
}

const FRESH_INDIE_SAAS_QUERIES: &[&str] = &[
    "micro saas",
    "indie app",
    "solo developer app",
    "ios app revenue",
    "saas founder",
    "build an app",
];

const FRESH_TECH_AI_QUERIES: &[&str] = &[
    "ai coding",
    "ai agents",
    "open source ai",
    "llm benchmark",
    "software engineering",
    "developer tools",
];

const FRESH_BIZ_FINANCE_QUERIES: &[&str] = &[
    "business model",
    "startup breakdown",
    "company economics",
    "tech startup",
    "pricing strategy",
    "billion dollar company",
];

const FRESH_ENGLISH_LANG_QUERIES: &[&str] = &[
    "english fluency",
    "speak english",
    "language learning",
    "english pronunciation",
    "comprehensible input",
];

const FRESH_TRAVEL_VLOG_QUERIES: &[&str] = &[
    "travel guide",
    "solo travel",
    "cost of living",
    "underrated travel",
    "travel budget",
];

const FRESH_CYCLING_GEAR_QUERIES: &[&str] = &[
    "road bike",
    "gravel bike",
    "bikepacking gear",
    "cycling setup",
    "cycling review",
];

const FRESH_PETS_ANIMALS_QUERIES: &[&str] = &[
    "cat behavior",
    "dog training",
    "vet explains",
    "aquascape build",
    "pet care",
];

const FRESH_GAMING_DEV_QUERIES: &[&str] = &[
    "indie game",
    "game devlog",
    "game design",
    "steam launch",
    "solo gamedev",
];

const FRESH_PRODUCTIVITY_QUERIES: &[&str] = &[
    "productivity system",
    "obsidian workflow",
    "deep work",
    "note taking",
    "digital minimalism",
];

/// Curated high-signal starter templates focused on AI, Computer Science, Mobile/Indie Apps,
/// Startups, and Business Forensics for 1-click creation inside the Custom Niche Pack Builder.
/// All icons strictly belong to [`CURATED_PACK_ICONS`] and contain zero Unicode Emoji.
pub fn starter_niche_templates() -> Vec<NichePack> {
    vec![
        NichePack {
            id: "tpl_ai_agents_radar".to_owned(),
            name_en: "AI Agents & Coding Tools".to_owned(),
            name_zh: "AI 智能体与编程工具".to_owned(),
            icon: "Sparkles".to_owned(),
            queries: vec![
                "ai coding agent workflow tested".to_owned(),
                "claude OR cursor OR mcp real workflow".to_owned(),
                "new ai model benchmark breakdown".to_owned(),
                "local llm setup developer review".to_owned(),
                "ai automation tool makes money".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: false,
            sort_order: 110,
        },
        NichePack {
            id: "tpl_cs_systems_eng".to_owned(),
            name_en: "CS, Systems & Open Source".to_owned(),
            name_zh: "计算机底层与开源架构".to_owned(),
            icon: "Terminal".to_owned(),
            queries: vec![
                "software architecture breakdown explained".to_owned(),
                "why engineers rewrote in rust".to_owned(),
                "open source github repo blowing up".to_owned(),
                "database OR compiler internals explained".to_owned(),
                "system design real world breakdown".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: false,
            sort_order: 120,
        },
        NichePack {
            id: "tpl_mobile_indie_apps".to_owned(),
            name_en: "Mobile & Indie Apps".to_owned(),
            name_zh: "独立 App 与出海增长".to_owned(),
            icon: "Rocket".to_owned(),
            queries: vec![
                "ios app making month breakdown".to_owned(),
                "indie app growth marketing case study".to_owned(),
                "simple utility app revenue breakdown".to_owned(),
                "app store paywall onboarding teardown".to_owned(),
                "solo developer built viral app".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: false,
            sort_order: 130,
        },
        NichePack {
            id: "tpl_startup_founders".to_owned(),
            name_en: "Startups & Solo Founders".to_owned(),
            name_zh: "创业实战与一人公司".to_owned(),
            icon: "Radar".to_owned(),
            queries: vec![
                "bootstrapped founder million breakdown".to_owned(),
                "one person software business case study".to_owned(),
                "how startup got first customers".to_owned(),
                "micro saas acquisition exit math".to_owned(),
                "y combinator startup breakdown".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: false,
            sort_order: 140,
        },
        NichePack {
            id: "tpl_business_strategy".to_owned(),
            name_en: "Business Models & Tech Shifts".to_owned(),
            name_zh: "商业模式与科技变局".to_owned(),
            icon: "ChartColumn".to_owned(),
            queries: vec![
                "the hidden business model of".to_owned(),
                "tech giant strategy breakdown".to_owned(),
                "pricing psychology case study".to_owned(),
                "why company beat competitors explained".to_owned(),
                "unit economics breakdown startup".to_owned(),
            ],
            default_lang: "en".to_owned(),
            disabled_queries: Vec::new(),
            default_max_subs: 50_000,
            is_builtin: false,
            sort_order: 150,
        },
    ]
}

/// Returns domain-specific anchor terms for a built-in pack ID, or `None` for custom/unlocked packs.
pub fn domain_anchors_for_pack(pack_id: &str) -> Option<&'static [&'static str]> {
    match pack_id {
        PACK_INDIE_SAAS | PACK_TECH_AI | PACK_BIZ_FINANCE => Some(TECH_BIZ_ANCHORS),
        PACK_ENGLISH_LANG => Some(ENGLISH_LANG_ANCHORS),
        PACK_TRAVEL_VLOG => Some(TRAVEL_VLOG_ANCHORS),
        PACK_CYCLING_GEAR => Some(CYCLING_GEAR_ANCHORS),
        PACK_PETS_ANIMALS => Some(PETS_ANIMALS_ANCHORS),
        PACK_GAMING_DEV => Some(GAMING_DEV_ANCHORS),
        PACK_PRODUCTIVITY => Some(PRODUCTIVITY_ANCHORS),
        _ => None,
    }
}

/// Exact 1:1 domain anchor vocabulary from `outlier_hunter.py` (`TECH_BIZ_ANCHOR_RE`).
pub const TECH_BIZ_ANCHORS: &[&str] = &[
    "app",
    "apps",
    "saas",
    "software",
    "startup",
    "startups",
    "tech",
    "ai",
    "claude",
    "gpt",
    "gemini",
    "deepseek",
    "qwen",
    "llm",
    "agent",
    "agents",
    "code",
    "coding",
    "coder",
    "developer",
    "developers",
    "engineer",
    "engineers",
    "programming",
    "programmer",
    "github",
    "repo",
    "repos",
    "open-source",
    "open source",
    "linux",
    "macbook",
    "apple",
    "google",
    "adobe",
    "nvidia",
    "gpu",
    "chip",
    "gamedev",
    "game dev",
    "indie game",
    "roblox",
    "minecraft",
    "steam",
    "wishlist",
    "wishlists",
    "website",
    "websites",
    "chrome extension",
    "micro-saas",
    "micro saas",
    "founder",
    "business",
    "businesses",
    "company",
    "companies",
    "billion",
    "million",
    "money",
    "revenue",
    "profit",
    "profitable",
    "arr",
    "mrr",
    "pricing",
    "subscription",
    "credit card",
    "credit cards",
    "finance",
    "economy",
    "economics",
    "bankrupt",
    "wall street",
    "investor",
    "investors",
    "pinduoduo",
    "pdd",
    "shopee",
    "stripe",
    "shopify",
    "cursor",
    "mcp",
    "openai",
    "anthropic",
    "rust",
    "python",
    "typescript",
    "system design",
    "architecture",
    "database",
    "compiler",
    "algorithm",
    "ios",
    "android",
    "app store",
    "paywall",
    "bootstrapped",
    "indie hacker",
    "y combinator",
    "acquisition",
    "valuation",
    "benchmark",
    "model",
    "models",
    "reasoning",
    "workflow",
    "automation",
    "monetization",
    "growth",
];

const ENGLISH_LANG_ANCHORS: &[&str] = &[
    "english",
    "language",
    "languages",
    "fluent",
    "fluency",
    "speaking",
    "accent",
    "pronunciation",
    "vocabulary",
    "grammar",
    "shadowing",
    "listening",
    "ielts",
    "toefl",
    "spanish",
    "japanese",
    "french",
    "korean",
    "mandarin",
    "chinese",
    "polyglot",
    "learn",
    "learning",
];

const TRAVEL_VLOG_ANCHORS: &[&str] = &[
    "travel",
    "traveling",
    "travelling",
    "trip",
    "visit",
    "visiting",
    "city",
    "cities",
    "country",
    "countries",
    "tourist",
    "flight",
    "flights",
    "hotel",
    "hostel",
    "backpack",
    "backpacking",
    "solo travel",
    "itinerary",
    "budget",
    "japan",
    "tokyo",
    "europe",
    "asia",
    "island",
    "nomad",
    "abroad",
    "living in",
];

const CYCLING_GEAR_ANCHORS: &[&str] = &[
    "bike",
    "bikes",
    "bicycle",
    "cycling",
    "cyclist",
    "cyclists",
    "gravel",
    "road bike",
    "bikepacking",
    "mtb",
    "shimano",
    "sram",
    "tires",
    "tyres",
    "wheels",
    "wheelset",
    "saddle",
    "pedals",
    "helmet",
    "camping",
    "hiking",
    "ultralight",
    "trail",
    "outdoor",
    "outdoors",
    "gear",
    "ride",
    "riding",
];

const PETS_ANIMALS_ANCHORS: &[&str] = &[
    "cat",
    "cats",
    "kitten",
    "kittens",
    "dog",
    "dogs",
    "puppy",
    "puppies",
    "pet",
    "pets",
    "vet",
    "veterinarian",
    "animal",
    "animals",
    "aquarium",
    "aquascape",
    "fish",
    "tank",
    "bird",
    "parrot",
    "rabbit",
    "hamster",
    "reptile",
    "breed",
    "training",
    "leash",
    "kibble",
    "litter",
];

const GAMING_DEV_ANCHORS: &[&str] = &[
    "game",
    "games",
    "gaming",
    "gamer",
    "gamers",
    "gamedev",
    "game dev",
    "indie",
    "steam",
    "wishlist",
    "wishlists",
    "unity",
    "unreal",
    "godot",
    "devlog",
    "rpg",
    "roguelike",
    "nintendo",
    "playstation",
    "xbox",
    "minecraft",
    "roblox",
    "boss",
    "speedrun",
    "multiplayer",
    "gameplay",
];

const PRODUCTIVITY_ANCHORS: &[&str] = &[
    "productivity",
    "productive",
    "habit",
    "habits",
    "routine",
    "focus",
    "dopamine",
    "detox",
    "obsidian",
    "notion",
    "note",
    "notes",
    "journal",
    "journaling",
    "calendar",
    "time",
    "organize",
    "minimalism",
    "minimalist",
    "discipline",
    "study",
    "studying",
    "workflow",
    "system",
    "deep work",
    "schedule",
];
