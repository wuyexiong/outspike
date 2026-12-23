use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

/// Compile-time generated 5-locale (`en`, `zh_cn`, `zh_tw`, `ja`, `ko`) domain string accessors.
pub mod tr {
    include!(concat!(env!("OUT_DIR"), "/i18n_catalog.rs"));
}

/// Primary keyboard shortcut modifier label (`"Cmd"` on macOS, `"Ctrl"` on Windows/Linux).
pub const PRIMARY_MOD: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

/// Concise platform-appropriate encrypted credential store name for user-facing UI guidance.
#[must_use]
pub const fn os_credential_vault_name(locale: Locale) -> &'static str {
    if cfg!(target_os = "macos") {
        tr::common::vault_macos(locale)
    } else if cfg!(target_os = "windows") {
        tr::common::vault_windows(locale)
    } else {
        tr::common::vault_linux(locale)
    }
}

/// Concise platform-appropriate desktop file manager name (`Finder` / `Explorer` / `File Manager`).
#[must_use]
pub const fn os_file_manager_name(locale: Locale) -> &'static str {
    if cfg!(target_os = "macos") {
        tr::common::file_manager_macos(locale)
    } else if cfg!(target_os = "windows") {
        tr::common::file_manager_windows(locale)
    } else {
        tr::common::file_manager_linux(locale)
    }
}

/// Process-wide lock-free mirror of the active GUI locale used by trait callbacks that do not
/// receive `&App` (such as `gpui_component::select::SelectItem::title(&self)`).
///
/// Domain functions in `outspike-core` and `outspike-cli` continue passing `locale: Locale` explicitly.
static ACTIVE_UI_LOCALE: AtomicU8 = AtomicU8::new(Locale::En as u8);

/// Reads the currently active GUI [`Locale`] (`Ordering::Relaxed`, zero locking).
#[inline]
#[must_use]
pub fn active_ui_locale() -> Locale {
    Locale::from_u8(ACTIVE_UI_LOCALE.load(Ordering::Relaxed))
}

/// Updates the lock-free active GUI [`Locale`] mirror.
#[inline]
pub fn set_active_ui_locale(locale: Locale) {
    ACTIVE_UI_LOCALE.store(locale as u8, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Locale {
    #[default]
    #[serde(alias = "en_us", alias = "en-US")]
    En = 0,
    #[serde(alias = "zh_cn", alias = "zh-CN", alias = "zh", alias = "zh-Hans")]
    ZhCn = 1,
    #[serde(
        alias = "zh_tw",
        alias = "zh-TW",
        alias = "zh-HK",
        alias = "zh_hk",
        alias = "zh-Hant"
    )]
    ZhTw = 2,
    #[serde(alias = "ja_jp", alias = "ja-JP", alias = "jp")]
    Ja = 3,
    #[serde(alias = "ko_kr", alias = "ko-KR", alias = "kr")]
    Ko = 4,
}

impl Locale {
    pub const ALL: [Self; 5] = [Self::En, Self::ZhCn, Self::ZhTw, Self::Ja, Self::Ko];

    #[inline]
    #[must_use]
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::ZhCn,
            2 => Self::ZhTw,
            3 => Self::Ja,
            4 => Self::Ko,
            _ => Self::En,
        }
    }

    /// Default paired locale for `Cmd+L / Ctrl+L` quick two-language toggling when no prior
    /// alternate locale has been recorded yet.
    #[must_use]
    pub const fn default_alternate(self) -> Self {
        match self {
            Self::En => Self::ZhCn,
            Self::ZhCn | Self::ZhTw | Self::Ja | Self::Ko => Self::En,
        }
    }

    /// Cycles sequentially across [`Self::ALL`] (`En -> ZhCn -> ZhTw -> Ja -> Ko -> En`).
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::ZhCn,
            Self::ZhCn => Self::ZhTw,
            Self::ZhTw => Self::Ja,
            Self::Ja => Self::Ko,
            Self::Ko => Self::En,
        }
    }

    /// Canonical BCP-47 identifier (`"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`, `"ko"`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    /// Matches exact locale keys bundled in `gpui-component/locales/ui.yml`.
    /// Note: `gpui-component 1.0.0` bundles `en`, `zh-CN`, `zh-TW`, and `ja`, but not `ko`
    /// (which cleanly falls back to `"en"` for internal framework widgets).
    #[must_use]
    pub const fn gpui_code(self) -> &'static str {
        match self {
            Self::En | Self::Ko => "en",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::Ja => "ja",
        }
    }

    /// Endonym / native display name always shown in language pickers regardless of current UI locale.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }

    /// Compact 1-2 character badge rendered inside the 30px topbar language trigger button.
    #[must_use]
    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::ZhCn => "简",
            Self::ZhTw => "繁",
            Self::Ja => "JA",
            Self::Ko => "KO",
        }
    }

    #[must_use]
    pub const fn badge_label(self) -> &'static str {
        self.short_badge()
    }

    /// Preferred 2-letter YouTube caption language hint when fetching localized transcripts.
    #[must_use]
    pub const fn preferred_caption_lang(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn | Self::ZhTw => "zh",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    #[must_use]
    pub const fn is_chinese(self) -> bool {
        matches!(self, Self::ZhCn | Self::ZhTw)
    }

    #[must_use]
    pub const fn is_cjk(self) -> bool {
        !matches!(self, Self::En)
    }

    /// Negotiates an arbitrary OS / BCP-47 / POSIX locale tag (e.g. `"zh-Hant-HK"`, `"zh_TW.UTF-8"`,
    /// `"zh-Hans-SG"`, `"ja-JP"`, `"ko_KR"`) onto one of Outspike's 5 shipped [`Locale`]s.
    #[must_use]
    pub fn negotiate_bcp47(raw: &str) -> Option<Self> {
        let base = raw.trim().split(['.', '@']).next().unwrap_or("").trim();
        if base.is_empty() {
            return None;
        }
        let normalized = base.replace('_', "-").to_ascii_lowercase();
        let mut parts = normalized.split('-').filter(|s| !s.is_empty());
        let primary = parts.next()?;

        match primary {
            "en" => Some(Self::En),
            "ja" | "jp" => Some(Self::Ja),
            "ko" | "kr" => Some(Self::Ko),
            "tw" | "hk" | "mo" | "hant" => Some(Self::ZhTw),
            "cn" | "hans" => Some(Self::ZhCn),
            "zh" => {
                let mut saw_hant = false;
                for sub in parts {
                    match sub {
                        // Explicit Simplified script or Mainland/SG region resolves to `ZhCn`.
                        "hans" | "cn" | "sg" => return Some(Self::ZhCn),
                        "hant" | "tw" | "hk" | "mo" => saw_hant = true,
                        _ => {}
                    }
                }
                if saw_hant {
                    Some(Self::ZhTw)
                } else {
                    Some(Self::ZhCn)
                }
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Self {
        Self::negotiate_bcp47(code).unwrap_or(Self::En)
    }

    /// Strict parser for CLI `--lang <code-or-tag>` flags.
    #[must_use]
    pub fn parse_cli_lang(raw: &str) -> Option<Self> {
        Self::negotiate_bcp47(raw)
    }
}
