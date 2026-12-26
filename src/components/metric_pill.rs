use crate::theme::{OutspikePalette, pill_radius, scaled_f32};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, StyledExt as _, Theme, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Hsla, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, px,
    rgb, rgba,
};
use outspike_core::i18n::{Locale, tr::radar};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillTone {
    /// Signature `#2563EB` electric cobalt blue outlier multiplier pill.
    CobaltOutlier,
    /// `#ff5226` mega outlier (`>= 100x`) pill.
    MegaOutlier,
    /// `#fbbf24` consistent winner (`STREAK`) pill.
    StreakWinner,
    /// Translucent dark overlay pill (`Views / Subs` ratio).
    DarkOverlay,
    /// Compact duration timestamp pill (`16:09`).
    Duration,
    /// Zero-extra-quota channel deep-mined sibling badge.
    Mined,
    /// Fresh `<48h` surging hourly velocity (`VPH`) badge (Zero-Green warm flame).
    VphSurge,
    /// Relative hourly velocity multiplier badge (`VPH` vs 15-upload baseline VPH, Zero-Green sky cyan).
    VelocityMult,
}

/// Pure vector tabular metric badge rendered over 16:9 video thumbnails (strictly zero Emoji).
#[derive(IntoElement)]
pub struct MetricPill {
    label: SharedString,
    icon: Option<IconName>,
    tone: PillTone,
    scale: f32,
}

impl MetricPill {
    #[must_use]
    pub const fn scale(mut self, scale: f32) -> Self {
        self.scale = scale.clamp(0.84, 1.2);
        self
    }

    pub fn outlier_primary(multiplier: f64, is_streak: bool, locale: Locale) -> Self {
        if is_streak && multiplier < 10.0 {
            Self {
                label: SharedString::new_static(radar::badge_streak(locale)),
                icon: Some(IconName::Flame),
                tone: PillTone::StreakWinner,
                scale: 1.0,
            }
        } else if multiplier >= 100.0 {
            let formatted = if multiplier >= 1000.0 {
                format!("{multiplier:.0}x")
            } else {
                format!("{multiplier:.1}x")
            };
            Self {
                label: formatted.into(),
                icon: Some(IconName::Zap),
                tone: PillTone::MegaOutlier,
                scale: 1.0,
            }
        } else {
            Self {
                label: format!("{multiplier:.1}x").into(),
                icon: Some(IconName::TrendingUp),
                tone: PillTone::CobaltOutlier,
                scale: 1.0,
            }
        }
    }

    pub fn views_to_subs(views_to_subs: f64, locale: Locale) -> Self {
        let suffix = radar::metric_views_to_subs(locale);
        let num = if views_to_subs >= 100.0 {
            format!("{views_to_subs:.0}x")
        } else {
            format!("{views_to_subs:.1}x")
        };
        Self {
            label: format!("{num} {suffix}").into(),
            icon: None,
            tone: PillTone::DarkOverlay,
            scale: 1.0,
        }
    }

    pub fn duration(duration_fmt: impl Into<SharedString>) -> Self {
        Self {
            label: duration_fmt.into(),
            icon: None,
            tone: PillTone::Duration,
            scale: 1.0,
        }
    }

    pub fn mined(locale: Locale) -> Self {
        Self {
            label: SharedString::new_static(radar::badge_mined(locale)),
            icon: None,
            tone: PillTone::Mined,
            scale: 1.0,
        }
    }

    pub fn vph_surge(views_per_hour: u64) -> Self {
        let formatted = outspike_core::scoring::format_compact_views(views_per_hour);
        Self {
            label: format!("{formatted}/h").into(),
            icon: Some(IconName::Flame),
            tone: PillTone::VphSurge,
            scale: 1.0,
        }
    }

    pub fn velocity_mult(vel_mult: f64) -> Self {
        let formatted = if vel_mult >= 100.0 {
            format!("{vel_mult:.0}x VPH")
        } else {
            format!("{vel_mult:.1}x VPH")
        };
        Self {
            label: formatted.into(),
            icon: Some(IconName::Activity),
            tone: PillTone::VelocityMult,
            scale: 1.0,
        }
    }
}

impl RenderOnce for MetricPill {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let s = self.scale;

        let (bg, fg, border): (Hsla, Hsla, Option<Hsla>) = match self.tone {
            PillTone::CobaltOutlier => (pal.spike_badge_bg, pal.spike_badge_fg, None),
            PillTone::MegaOutlier => (pal.mega_bg, rgb(0x00ff_ffff).into(), None),
            PillTone::StreakWinner => (pal.streak_bg, pal.streak_fg, None),
            PillTone::DarkOverlay => (
                pal.thumb_overlay_dark,
                rgb(0x00ff_ffff).into(),
                Some(pal.thumb_overlay_border),
            ),
            PillTone::Duration => (rgba(0x0000_00d4).into(), rgb(0x00ff_ffff).into(), None),
            PillTone::Mined => (
                rgba(0x0a0c_10e0).into(),
                rgb(0x0038_bdf8).into(),
                Some(rgba(0x38bd_f866).into()),
            ),
            PillTone::VphSurge => (
                rgba(0x0a0c_10e6).into(),
                pal.overlay_hot_fg,
                Some(pal.overlay_hot_fg.opacity(0.55)),
            ),
            PillTone::VelocityMult => (
                rgba(0x0a0c_10e6).into(),
                pal.overlay_cyan_fg,
                Some(pal.overlay_cyan_fg.opacity(0.55)),
            ),
        };

        let radius = pill_radius((4.0 * s).max(3.5), cx);
        let text_sz = scaled_f32(10.5 * s, cx);
        let icon_sz = scaled_f32(11.0 * s, cx);

        h_flex()
            .items_center()
            .gap(px((3.5 * s).round()))
            .px(px((6.5 * s).round()))
            .py(px((2.0 * s).max(1.5)))
            .rounded(radius)
            .bg(bg)
            .text_color(fg)
            .font_family(mono_font)
            .text_size(text_sz)
            .font_bold()
            .when_some(border, |el, b_col| el.border_1().border_color(b_col))
            .when_some(self.icon, |el, ic| {
                el.child(Icon::new(ic).size(icon_sz).text_color(fg))
            })
            .child(self.label)
    }
}
