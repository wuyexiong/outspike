use serde::{Deserialize, Serialize};

/// Primary keyboard shortcut modifier label (`"Cmd"` on macOS, `"Ctrl"` on Windows/Linux).
pub const PRIMARY_MOD: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

/// Concise platform-appropriate encrypted credential store name for user-facing UI guidance.
pub const fn os_credential_vault_name(locale: Locale) -> &'static str {
    if cfg!(target_os = "macos") {
        locale.pick("Local 0600 Vault", "本地 0600 加密库")
    } else if cfg!(target_os = "windows") {
        locale.pick("Windows Credential Manager", "Windows 凭据管理器")
    } else {
        locale.pick("OS Secret Service", "系统密钥环")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Locale {
    #[default]
    En,
    ZhCn,
}

impl Locale {
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::ZhCn,
            Self::ZhCn => Self::En,
        }
    }

    /// Matches exact locale keys in gpui-component/locales/ui.yml ("en" / "zh-CN").
    pub const fn gpui_code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
        }
    }

    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::En => "EN / 中",
            Self::ZhCn => "中 / EN",
        }
    }

    #[inline]
    pub const fn pick(self, en: &'static str, zh: &'static str) -> &'static str {
        match self {
            Self::En => en,
            Self::ZhCn => zh,
        }
    }

    pub fn from_code(code: &str) -> Self {
        let normalized = code.trim().to_ascii_lowercase();
        if normalized.starts_with("zh") {
            Self::ZhCn
        } else {
            Self::En
        }
    }

    pub const fn strings(self) -> &'static UiStrings {
        match self {
            Self::En => &EN_STRINGS,
            Self::ZhCn => &ZH_CN_STRINGS,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UiStrings {
    pub app_name: &'static str,
    pub search_placeholder: &'static str,
    pub quota_prefix: &'static str,
    pub quota_resets_in: &'static str,
    pub proxy_direct: &'static str,

    // Navigation & Sidebar
    pub nav_discover: &'static str,
    pub nav_radar_results: &'static str,
    pub nav_saved: &'static str,
    pub nav_watchlist: &'static str,
    pub nav_niche_packs: &'static str,
    pub action_new_pack: &'static str,
    pub action_edit_pack: &'static str,
    pub action_delete_pack: &'static str,

    // Radar Mode Switcher (Step 4.1)
    pub mode_outlier: &'static str,
    pub mode_fresh_breakout: &'static str,

    // Filter Bar
    pub filter_max_subs: &'static str,
    pub filter_min_multiplier: &'static str,
    pub filter_min_v2s: &'static str,
    pub filter_time_window: &'static str,
    pub filter_per_channel_cap: &'static str,
    pub filter_language: &'static str,
    pub filter_style: &'static str,
    pub filter_include_long: &'static str,
    pub filter_sort_by: &'static str,
    pub filter_keyword_placeholder: &'static str,
    pub filter_all: &'static str,
    pub filter_unlimited: &'static str,
    pub style_teardown: &'static str,
    pub style_vlog: &'static str,

    // Sort labels
    pub sort_teardown_priority: &'static str,
    pub sort_outlier_multiplier: &'static str,
    pub sort_velocity_multiplier: &'static str,
    pub sort_views_per_hour: &'static str,
    pub sort_views_to_subs: &'static str,
    pub sort_total_views: &'static str,
    pub sort_views_per_day: &'static str,
    pub sort_newest: &'static str,
    pub sort_lowest_subs: &'static str,

    // Card metrics & badges
    pub badge_streak: &'static str,
    pub badge_mined: &'static str,
    pub metric_views: &'static str,
    pub metric_channel_median: &'static str,
    pub metric_views_per_day: &'static str,
    pub metric_views_per_hour: &'static str,
    pub metric_velocity_multiplier: &'static str,
    pub metric_subs: &'static str,
    pub metric_views_to_subs: &'static str,

    // Right Teardown Inspector
    pub inspector_title: &'static str,
    pub thumb_full_hd: &'static str,
    pub thumb_180px_feed: &'static str,
    pub action_open_youtube: &'static str,
    pub action_save_video: &'static str,
    pub action_saved_video: &'static str,
    pub action_watch_channel: &'static str,
    pub action_watching_channel: &'static str,
    pub tab_outlier_math: &'static str,
    pub tab_hot_comments: &'static str,
    pub tab_transcript: &'static str,
    pub tab_prompt_studio: &'static str,
    pub chart_last_15_uploads: &'static str,
    pub transcript_golden_hook: &'static str,
    pub transcript_full_body: &'static str,
    pub prompt_target_niche_placeholder: &'static str,
    pub action_copy_prompt: &'static str,
    pub toast_prompt_copied: &'static str,

    // Prompt template titles
    pub prompt_full_forensic: &'static str,
    pub prompt_ctr_diagnosis: &'static str,
    pub prompt_hook_reverse: &'static str,
    pub prompt_cross_niche: &'static str,

    // Settings & Status
    pub settings_title: &'static str,
    pub settings_api_key: &'static str,
    pub settings_proxy_url: &'static str,
    pub settings_test_proxy: &'static str,
    pub settings_clear_cache: &'static str,
    pub action_save: &'static str,
    pub action_cancel: &'static str,
    pub status_ready: &'static str,
    pub status_scanning: &'static str,
    pub status_cache_hit_24h: &'static str,
    pub empty_no_outliers: &'static str,
}

pub const EN_STRINGS: UiStrings = UiStrings {
    app_name: "OUTSPIKE",
    search_placeholder: if cfg!(target_os = "macos") {
        "Search keyword, paste YouTube URL or @handle... (Cmd+K)"
    } else {
        "Search keyword, paste YouTube URL or @handle... (Ctrl+K)"
    },
    quota_prefix: "Quota",
    quota_resets_in: "Quota resets in",
    proxy_direct: "Direct",

    nav_discover: "DISCOVER",
    nav_radar_results: "Radar Results",
    nav_saved: "Saved",
    nav_watchlist: "Watchlist",
    nav_niche_packs: "NICHE PACKS",
    action_new_pack: "New Niche Pack",
    action_edit_pack: "Edit Niche Pack",
    action_delete_pack: "Delete Niche Pack",

    mode_outlier: "Outlier",
    mode_fresh_breakout: "Fresh Breakout",

    filter_max_subs: "Subs",
    filter_min_multiplier: "Mult",
    filter_min_v2s: "V/Sub",
    filter_time_window: "Window",
    filter_per_channel_cap: "Max/Ch",
    filter_language: "Lang",
    filter_style: "Style",
    filter_include_long: ">20m",
    filter_sort_by: "Sort",
    filter_keyword_placeholder: "Filter title or channel...",
    filter_all: "All",
    filter_unlimited: "Any",
    style_teardown: "Case Teardown",
    style_vlog: "Creator Vlog",

    sort_teardown_priority: "Teardown Score",
    sort_outlier_multiplier: "Outlier Multiplier",
    sort_velocity_multiplier: "Velocity Multiplier",
    sort_views_per_hour: "VPH Velocity",
    sort_views_to_subs: "Views / Subs",
    sort_total_views: "Total Views",
    sort_views_per_day: "Daily Velocity",
    sort_newest: "Newest First",
    sort_lowest_subs: "Lowest Subs",

    badge_streak: "STREAK",
    badge_mined: "MINED",
    metric_views: "Views",
    metric_channel_median: "Median",
    metric_views_per_day: "Velocity",
    metric_views_per_hour: "VPH",
    metric_velocity_multiplier: "Vel Mult",
    metric_subs: "subs",
    metric_views_to_subs: "Sub",

    inspector_title: "TEARDOWN INSPECTOR",
    thumb_full_hd: "Full HD",
    thumb_180px_feed: "180px Feed",
    action_open_youtube: "YouTube",
    action_save_video: "Save",
    action_saved_video: "Saved",
    action_watch_channel: "+ Watchlist",
    action_watching_channel: "Watching",
    tab_outlier_math: "Math",
    tab_hot_comments: "Hot (20)",
    tab_transcript: "Script",
    tab_prompt_studio: "Prompt",
    chart_last_15_uploads: "Channel Last 15 Long-Form Uploads",
    transcript_golden_hook: "00:00 - 00:45 OPENING HOOK ZONE",
    transcript_full_body: "Full Timeline Transcript",
    prompt_target_niche_placeholder: "Target niche or topic for adaptation...",
    action_copy_prompt: "Copy Forensic Prompt",
    toast_prompt_copied: "Forensic prompt copied to clipboard",

    prompt_full_forensic: "Full Forensic Outlier Teardown",
    prompt_ctr_diagnosis: "Cover x Title CTR Gap Diagnosis",
    prompt_hook_reverse: "First 45s Retention Hook Reverse",
    prompt_cross_niche: "Cross-Niche Structural Adaptation",

    settings_title: "Settings",
    settings_api_key: "YouTube Data API v3 Key",
    settings_proxy_url: "HTTP / SOCKS5 Proxy",
    settings_test_proxy: "Test Proxy",
    settings_clear_cache: "Clear 24h Cache",
    action_save: "Save",
    action_cancel: "Cancel",
    status_ready: "Ready",
    status_scanning: "Scanning YouTube outliers...",
    status_cache_hit_24h: "Cache hit: 24h",
    empty_no_outliers: "No outliers match current filters. Try relaxing thresholds.",
};

pub const ZH_CN_STRINGS: UiStrings = UiStrings {
    app_name: "OUTSPIKE",
    search_placeholder: if cfg!(target_os = "macos") {
        "搜关键词，或粘贴 YouTube 链接 / @handle 秒拆... (Cmd+K)"
    } else {
        "搜关键词，或粘贴 YouTube 链接 / @handle 秒拆... (Ctrl+K)"
    },
    quota_prefix: "今日配额",
    quota_resets_in: "距离配额重置",
    proxy_direct: "直连",

    nav_discover: "发现工作台",
    nav_radar_results: "雷达结果",
    nav_saved: "已收藏视频",
    nav_watchlist: "黑马号观察",
    nav_niche_packs: "精选赛道包",
    action_new_pack: "新建自定义赛道包",
    action_edit_pack: "编辑赛道包",
    action_delete_pack: "删除赛道包",

    mode_outlier: "低粉黑马",
    mode_fresh_breakout: "最新爆款",

    filter_max_subs: "订阅上限",
    filter_min_multiplier: "均值倍数",
    filter_min_v2s: "播粉比",
    filter_time_window: "发布窗口",
    filter_per_channel_cap: "同号限流",
    filter_language: "目标语种",
    filter_style: "内容形态",
    filter_include_long: "含>20分",
    filter_sort_by: "排序方式",
    filter_keyword_placeholder: "搜索标题或频道关键词...",
    filter_all: "全部",
    filter_unlimited: "不限",
    style_teardown: "商业/案例拆解",
    style_vlog: "个人经验/Vlog",

    sort_teardown_priority: "拆解综合优先度",
    sort_outlier_multiplier: "中位数异常倍数",
    sort_velocity_multiplier: "相对流速倍数",
    sort_views_per_hour: "小时飙升 (VPH)",
    sort_views_to_subs: "播粉比 (播放/订阅)",
    sort_total_views: "单条总播放量",
    sort_views_per_day: "日均播放增速",
    sort_newest: "最新发布优先",
    sort_lowest_subs: "极低订阅优先",

    badge_streak: "连爆号",
    badge_mined: "顺藤摸瓜",
    metric_views: "该片总播放",
    metric_channel_median: "平时长片中位数",
    metric_views_per_day: "日均增速",
    metric_views_per_hour: "小时增速",
    metric_velocity_multiplier: "流速倍数",
    metric_subs: "订",
    metric_views_to_subs: "播粉比",

    inspector_title: "法医拆解工作台",
    thumb_full_hd: "高清原图",
    thumb_180px_feed: "180px 缩略验字",
    action_open_youtube: "YouTube",
    action_save_video: "收藏",
    action_saved_video: "已收藏",
    action_watch_channel: "+ 关注号",
    action_watching_channel: "已关注",
    tab_outlier_math: "异常图谱",
    tab_hot_comments: "热评(20)",
    tab_transcript: "逐字稿",
    tab_prompt_studio: "AI 指令",
    chart_last_15_uploads: "该频道近 15 期长视频播放对比",
    transcript_golden_hook: "00:00 - 00:45 OPENING HOOK ZONE · 黄金开场钩子区",
    transcript_full_body: "完整时间轴逐字稿",
    prompt_target_niche_placeholder: "输入你的目标改编赛道或选题方向...",
    action_copy_prompt: "一键复制完整拆解 Prompt",
    toast_prompt_copied: "已将完整拆解 Prompt 复制到剪贴板",

    prompt_full_forensic: "全维爆款基因法医解剖",
    prompt_ctr_diagnosis: "封面 x 标题 CTR 好奇缺口诊断",
    prompt_hook_reverse: "前 45 秒黄金留存钩子逐句逆向",
    prompt_cross_niche: "跨赛道借骨还魂改编蓝图",

    settings_title: "系统设置",
    settings_api_key: "YouTube Data API v3 密钥",
    settings_proxy_url: "HTTP / SOCKS5 本地代理",
    settings_test_proxy: "测试代理延迟",
    settings_clear_cache: "清空 24h 缓存",
    action_save: "保存",
    action_cancel: "取消",
    status_ready: "就绪",
    status_scanning: "正在穿透扫描 YouTube 低粉黑马爆款...",
    status_cache_hit_24h: "24h 缓存命中 (0 配额)",
    empty_no_outliers: "当前筛选条件下暂无结果，请尝试放宽筛选阈值。",
};
