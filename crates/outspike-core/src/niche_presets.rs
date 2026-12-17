use crate::models::NichePack;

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
pub fn builtin_niche_packs() -> Vec<NichePack> {
    vec![
        NichePack {
            id: PACK_INDIE_SAAS.to_owned(),
            name_en: "Indie SaaS & Apps".to_owned(),
            name_zh: "独立开发与赚钱应用".to_owned(),
            icon: "Rocket".to_owned(),
            queries: vec![
                "how this simple app makes month".to_owned(),
                "boring app makes month".to_owned(),
                "we studied apps making".to_owned(),
                "solo developer app million".to_owned(),
                "app quietly makes month".to_owned(),
                "micro saas makes month breakdown".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "github repos blowing up".to_owned(),
                "exposed the truth about vibe coding".to_owned(),
                "open source makes millions".to_owned(),
                "ai wrapper makes month breakdown".to_owned(),
                "how this developer tool makes".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "how make money even if".to_owned(),
                "the hidden business model of".to_owned(),
                "why actually loses money".to_owned(),
                "quietly owns billion company".to_owned(),
                "unit economics of app OR software".to_owned(),
                "the real math behind startup".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "shadowing english method results".to_owned(),
                "english speaking habit changed".to_owned(),
                "comprehensible input language results".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "solo travel budget breakdown".to_owned(),
                "tourist traps to avoid in".to_owned(),
                "honest cost of living in".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "cheap vs expensive road bike".to_owned(),
                "bikepacking setup mistakes".to_owned(),
                "why cyclists are switching to".to_owned(),
                "gravel bike setup honest review".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "cat behavior explained".to_owned(),
                "things dog owners do wrong".to_owned(),
                "vet explains pet food".to_owned(),
                "aquascape build from scratch".to_owned(),
                "living with dog honest".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "months of solo game dev in minutes".to_owned(),
                "the dark side of game".to_owned(),
                "how this indie game sold copies".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
                "dopamine detox honest results".to_owned(),
                "obsidian workflow that actually works".to_owned(),
            ],
            default_lang: "en".to_owned(),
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
