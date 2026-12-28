mod anchors;

pub use anchors::{TECH_BIZ_ANCHORS, domain_anchors_for_pack};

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

/// Factory-default pinned built-in Niche Packs shown in the center top Niche Scope Pill Bar.
pub const DEFAULT_PINNED_BUILTIN_PACKS: &[&str] =
    &[PACK_INDIE_SAAS, PACK_TECH_AI, PACK_BIZ_FINANCE];

/// Returns `true` if `pack_id` is pinned to the top Niche Scope Pill Bar by factory default.
pub fn is_default_pinned_builtin_pack(pack_id: &str) -> bool {
    DEFAULT_PINNED_BUILTIN_PACKS
        .iter()
        .any(|id| id.eq_ignore_ascii_case(pack_id.trim()))
}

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

fn slice_to_owned_vec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

static BUILTIN_NICHE_PACKS: std::sync::LazyLock<Vec<NichePack>> =
    std::sync::LazyLock::new(build_builtin_niche_packs);

static STARTER_NICHE_TEMPLATES: std::sync::LazyLock<Vec<NichePack>> =
    std::sync::LazyLock::new(build_starter_niche_templates);

/// Returns a zero-allocation static slice of the 9 built-in creator Niche Packs.
pub fn builtin_niche_packs_slice() -> &'static [NichePack] {
    BUILTIN_NICHE_PACKS.as_slice()
}

/// Returns a borrowed reference to a built-in pack by ID without cloning the remaining 8 packs.
pub fn find_builtin_pack_ref(pack_id: &str) -> Option<&'static NichePack> {
    builtin_niche_packs_slice().iter().find(|p| p.id == pack_id)
}

/// Returns the 9 built-in creator Niche Packs defined in PRD Section 7 with explicit
/// dual-track seeds (`queries` for `RadarMode::Outlier` + `fresh_queries` for `RadarMode::FreshBreakout`)
/// and default top-bar `is_pinned` flags.
pub fn builtin_niche_packs() -> Vec<NichePack> {
    BUILTIN_NICHE_PACKS.clone()
}

fn build_builtin_niche_packs() -> Vec<NichePack> {
    vec![
        NichePack {
            id: PACK_INDIE_SAAS.to_owned(),
            name_en: "Indie SaaS & Apps".to_owned(),
            name_zh: "独立开发与赚钱应用".to_owned(),
            icon: "Rocket".to_owned(),
            queries: vec![
                "solo developer app million".to_owned(),
                "micro saas OR ai wrapper makes month".to_owned(),
                "we studied apps making".to_owned(),
                "built profitable app with cursor OR claude".to_owned(),
                "solo founder built profitable saas OR app".to_owned(),
                "how this simple app makes month OR mrr".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_INDIE_SAAS_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_INDIE_SAAS),
            sort_order: 10,
        },
        NichePack {
            id: PACK_TECH_AI.to_owned(),
            name_en: "Tech, AI & Coding".to_owned(),
            name_zh: "科技 AI 与开源工程".to_owned(),
            icon: "Cpu".to_owned(),
            queries: vec![
                "local llm ollama OR mac mini".to_owned(),
                "github repos blowing up".to_owned(),
                "claude OR cursor OR mcp real workflow".to_owned(),
                "exposed the truth about vibe coding".to_owned(),
                "ai coding agent workflow".to_owned(),
                "why developers are switching to".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_TECH_AI_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_TECH_AI),
            sort_order: 20,
        },
        NichePack {
            id: PACK_BIZ_FINANCE.to_owned(),
            name_en: "Business & Forensics".to_owned(),
            name_zh: "商业法医与财经纪录".to_owned(),
            icon: "Briefcase".to_owned(),
            queries: vec![
                "billion dollar fraud OR scam".to_owned(),
                "insane economics of how makes money".to_owned(),
                "quietly owns billion company".to_owned(),
                "how make money even if".to_owned(),
                "economics of billion industry".to_owned(),
                "shocking collapse OR rise and fall company".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_BIZ_FINANCE_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_BIZ_FINANCE),
            sort_order: 30,
        },
        NichePack {
            id: PACK_ENGLISH_LANG.to_owned(),
            name_en: "English & Languages".to_owned(),
            name_zh: "英语学习与语言习得".to_owned(),
            icon: "Languages".to_owned(),
            queries: vec![
                "how i learned a language fluent months".to_owned(),
                "how to actually become fluent in english".to_owned(),
                "english speaking habit changed".to_owned(),
                "stop learning english like this".to_owned(),
                "comprehensible input spanish OR japanese OR english".to_owned(),
                "shadowing english speaking fluency".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_ENGLISH_LANG_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_ENGLISH_LANG),
            sort_order: 40,
        },
        NichePack {
            id: PACK_TRAVEL_VLOG.to_owned(),
            name_en: "Travel & Cinematic".to_owned(),
            name_zh: "旅行探索与旅拍攻略".to_owned(),
            icon: "Compass".to_owned(),
            queries: vec![
                "solo travel cinematic vlog".to_owned(),
                "most dangerous OR underrated country visited".to_owned(),
                "living abroad cost of living honest".to_owned(),
                "overnight train OR sleeper train travel".to_owned(),
                "backpacking itinerary honest guide".to_owned(),
                "solo trip japan OR europe budget".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_TRAVEL_VLOG_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_TRAVEL_VLOG),
            sort_order: 50,
        },
        NichePack {
            id: PACK_CYCLING_GEAR.to_owned(),
            name_en: "Cycling & Outdoors".to_owned(),
            name_zh: "骑行摩旅与户外装备".to_owned(),
            icon: "Bike".to_owned(),
            queries: vec![
                "gravel bike setup honest review".to_owned(),
                "bikepacking setup mistakes".to_owned(),
                "cheap vs expensive road bike".to_owned(),
                "bikepacking OR motorcycle camping gear setup".to_owned(),
                "cycling gear i wish i bought sooner".to_owned(),
                "camping gear i wish i bought sooner".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_CYCLING_GEAR_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_CYCLING_GEAR),
            sort_order: 60,
        },
        NichePack {
            id: PACK_PETS_ANIMALS.to_owned(),
            name_en: "Pets & Animals".to_owned(),
            name_zh: "宠物科普与萌宠生活".to_owned(),
            icon: "PawPrint".to_owned(),
            queries: vec![
                "before you get a dog OR cat honest".to_owned(),
                "no filter aquarium OR ecosystem tank".to_owned(),
                "things cat owners do wrong".to_owned(),
                "living with dog honest".to_owned(),
                "things dog owners do wrong".to_owned(),
                "what your cat is trying to tell you".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_PETS_ANIMALS_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_PETS_ANIMALS),
            sort_order: 70,
        },
        NichePack {
            id: PACK_GAMING_DEV.to_owned(),
            name_en: "Gaming & Indie Dev".to_owned(),
            name_zh: "游戏深度解析与独游".to_owned(),
            icon: "Gamepad2".to_owned(),
            queries: vec![
                "months of solo game dev in minutes".to_owned(),
                "i spent months making an indie game".to_owned(),
                "how this indie game sold copies".to_owned(),
                "indie game steam revenue OR wishlists".to_owned(),
                "the genius game design of".to_owned(),
                "roguelike game design breakdown".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_GAMING_DEV_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_GAMING_DEV),
            sort_order: 80,
        },
        NichePack {
            id: PACK_PRODUCTIVITY.to_owned(),
            name_en: "Productivity & Life".to_owned(),
            name_zh: "效率系统与极简自律".to_owned(),
            icon: "Layers".to_owned(),
            queries: vec![
                "obsidian OR notion setup changed my life".to_owned(),
                "apple notes OR notion workflow setup".to_owned(),
                "obsidian second brain workflow".to_owned(),
                "note taking system that actually works".to_owned(),
                "boring habits changed my life".to_owned(),
                "productivity system that actually works".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(FRESH_PRODUCTIVITY_QUERIES),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: true,
            is_pinned: is_default_pinned_builtin_pack(PACK_PRODUCTIVITY),
            sort_order: 90,
        },
    ]
}

/// Finds a built-in pack by ID.
pub fn find_builtin_pack(pack_id: &str) -> Option<NichePack> {
    find_builtin_pack_ref(pack_id).cloned()
}

/// High-recall 1--3 word factory topic queries tailored for `order=viewCount` short-window scans in
/// `RadarMode::FreshBreakout` across all 9 built-in Niche Packs.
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

/// Returns `true` when `enabled_queries` exactly matches the factory-default seed track of
/// built-in `pack_id` under `mode`.
pub fn factory_queries_match_for_mode(
    pack_id: &str,
    mode: RadarMode,
    enabled_queries: &[String],
) -> bool {
    let Some(factory) = find_builtin_pack_ref(pack_id) else {
        return false;
    };
    let expected = match mode {
        RadarMode::Outlier => &factory.queries,
        RadarMode::FreshBreakout => &factory.fresh_queries,
    };
    expected.len() == enabled_queries.len()
        && expected
            .iter()
            .zip(enabled_queries.iter())
            .all(|(a, b)| a.trim().eq_ignore_ascii_case(b.trim()))
}

fn clean_query_list(items: &[String]) -> Vec<String> {
    items
        .iter()
        .map(|q| q.trim())
        .filter(|q| !q.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Selects which track (`Outlier` vs `FreshBreakout`) supplies `pack`'s configured seeds for `mode`,
/// returning `(raw_track_queries, use_fresh_disabled_set)` with automatic cross-track fallback
/// whenever one track is left empty.
fn select_track_for_pack_mode(pack: &NichePack, mode: RadarMode) -> (Vec<String>, bool) {
    let outlier_raw = clean_query_list(&pack.queries);
    let fresh_raw = clean_query_list(&pack.fresh_queries);
    match mode {
        RadarMode::Outlier => {
            if outlier_raw.is_empty() {
                (fresh_raw, true)
            } else {
                (outlier_raw, false)
            }
        }
        RadarMode::FreshBreakout => {
            if fresh_raw.is_empty() {
                (outlier_raw, false)
            } else {
                (fresh_raw, true)
            }
        }
    }
}

/// Returns all configured seed queries (trimmed, non-empty, including paused ones) for `pack`
/// under `mode`, before filtering out the track's disabled seeds.
pub fn raw_queries_for_pack_mode(pack: &NichePack, mode: RadarMode) -> Vec<String> {
    select_track_for_pack_mode(pack, mode).0
}

/// Resolves the active (non-paused) seed queries for `pack` under `mode`:
/// - `RadarMode::Outlier`: reads `pack.queries` (minus `pack.disabled_queries`), falling back to `pack.fresh_queries` if empty;
/// - `RadarMode::FreshBreakout`: reads `pack.fresh_queries` (minus `pack.disabled_fresh_queries`), falling back to `pack.queries` if empty.
pub fn resolve_queries_for_pack_mode(pack: &NichePack, mode: RadarMode) -> Vec<String> {
    let (raw, is_fresh_track) = select_track_for_pack_mode(pack, mode);
    raw.into_iter()
        .filter(|q| {
            if is_fresh_track {
                !pack.is_fresh_query_disabled(q)
            } else {
                !pack.is_query_disabled(q)
            }
        })
        .collect()
}

/// Returns a cloned [`NichePack`] with mode-resolved active `queries` (excluding paused seeds)
/// while preserving `id`, names, icon, language, and subscriber defaults.
pub fn effective_pack_for_mode(pack: &NichePack, mode: RadarMode) -> NichePack {
    let mut resolved = pack.clone();
    resolved.queries = resolve_queries_for_pack_mode(pack, mode);
    resolved.disabled_queries.clear();
    resolved.fresh_queries.clear();
    resolved.disabled_fresh_queries.clear();
    resolved
}

const FRESH_INDIE_SAAS_QUERIES: &[&str] = &[
    "micro saas",
    "solo developer",
    "claude code",
    "cursor ai",
    "ios app",
    "saas revenue",
];

const FRESH_TECH_AI_QUERIES: &[&str] = &[
    "ai coding",
    "ai agents",
    "claude code",
    "open source ai",
    "local llm",
    "mcp server",
];

const FRESH_BIZ_FINANCE_QUERIES: &[&str] = &[
    "business model",
    "company collapse",
    "billion fraud",
    "economics explained",
    "stock market",
    "how money works",
];

const FRESH_ENGLISH_LANG_QUERIES: &[&str] = &[
    "english fluency",
    "comprehensible input",
    "english pronunciation",
    "learn spanish",
    "learn japanese",
];

const FRESH_TRAVEL_VLOG_QUERIES: &[&str] = &[
    "solo travel",
    "cinematic vlog",
    "cost of living",
    "sleeper train",
    "japan travel",
];

const FRESH_CYCLING_GEAR_QUERIES: &[&str] = &[
    "road bike",
    "gravel bike",
    "bikepacking",
    "ultralight backpacking",
    "camping gear",
];

const FRESH_PETS_ANIMALS_QUERIES: &[&str] = &[
    "cat behavior",
    "dog training",
    "dog breeds",
    "ecosystem aquarium",
    "aquascape",
];

const FRESH_GAMING_DEV_QUERIES: &[&str] = &[
    "indie game",
    "game design",
    "game devlog",
    "godot game",
    "steam game",
];

const FRESH_PRODUCTIVITY_QUERIES: &[&str] = &[
    "productivity system",
    "obsidian",
    "apple notes",
    "notion setup",
    "deep work",
];

/// Curated high-signal starter templates with explicit dual-track seeds (`queries` + `fresh_queries`)
/// for 1-click creation inside the Custom Niche Pack Builder.
pub fn starter_niche_templates() -> Vec<NichePack> {
    STARTER_NICHE_TEMPLATES.clone()
}

fn build_starter_niche_templates() -> Vec<NichePack> {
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
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "ai agents",
                "cursor ai",
                "claude code",
                "local llm",
                "mcp server",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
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
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "rust programming",
                "system design",
                "open source",
                "database internals",
                "linux kernel",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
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
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "ios app",
                "indie hacker",
                "app store revenue",
                "mobile app marketing",
                "swiftui app",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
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
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "solo founder",
                "bootstrapped startup",
                "y combinator",
                "micro saas",
                "saas growth",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
            sort_order: 140,
        },
        NichePack {
            id: "tpl_business_strategy".to_owned(),
            name_en: "Business Models & Tech Shifts".to_owned(),
            name_zh: "商业模式与科技变局".to_owned(),
            icon: "ChartColumn".to_owned(),
            queries: vec![
                "billion dollar fraud OR scam".to_owned(),
                "insane economics of how makes money".to_owned(),
                "quietly owns billion company".to_owned(),
                "shocking collapse OR rise and fall company".to_owned(),
                "economics of billion industry".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "business strategy",
                "company collapse",
                "billion fraud",
                "market monopoly",
                "how money works",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
            sort_order: 150,
        },
        NichePack {
            id: "tpl_camera_filmmaking".to_owned(),
            name_en: "Camera, Gear & Filmmaking".to_owned(),
            name_zh: "影像器材与电影感创作".to_owned(),
            icon: "Camera".to_owned(),
            queries: vec![
                "camera gear i wish i bought sooner".to_owned(),
                "cheap lens vs expensive lens".to_owned(),
                "how i film cinematic videos".to_owned(),
                "davinci resolve color grading workflow".to_owned(),
                "lighting setup cinematic video".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "camera review",
                "cinematography",
                "davinci resolve",
                "camera lens",
                "filmmaking gear",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
            sort_order: 160,
        },
        NichePack {
            id: "tpl_science_video_essay".to_owned(),
            name_en: "Science & Video Essays".to_owned(),
            name_zh: "科普工程与深度长片".to_owned(),
            icon: "BookOpen".to_owned(),
            queries: vec![
                "the engineering behind how works".to_owned(),
                "how actually works explained".to_owned(),
                "the genius design of explained".to_owned(),
                "why nobody can solve paradox".to_owned(),
                "rise and fall documentary explained".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "video essay",
                "engineering explained",
                "science documentary",
                "history explained",
                "how it works",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
            sort_order: 170,
        },
        NichePack {
            id: "tpl_fitness_longevity".to_owned(),
            name_en: "Fitness & 30-Day Experiments".to_owned(),
            name_zh: "科学健身与自律挑战".to_owned(),
            icon: "Dumbbell".to_owned(),
            queries: vec![
                "i tried workout OR diet for 30 days".to_owned(),
                "exercises i stopped doing physical therapist".to_owned(),
                "workout routine that changed my body".to_owned(),
                "mobility routine fixed my back OR knee".to_owned(),
                "honest truth about building muscle natural".to_owned(),
            ],
            disabled_queries: Vec::new(),
            fresh_queries: slice_to_owned_vec(&[
                "workout routine",
                "calisthenics",
                "mobility routine",
                "fat loss",
                "longevity",
            ]),
            disabled_fresh_queries: Vec::new(),
            default_lang: "en".to_owned(),
            default_max_subs: 50_000,
            is_builtin: false,
            is_pinned: true,
            sort_order: 180,
        },
    ]
}
