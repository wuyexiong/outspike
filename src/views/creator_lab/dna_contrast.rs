use super::CreatorLabView;
use crate::theme::{OutspikePalette, card_radius, control_radius, scaled_f32};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    App, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _,
    TestSupportExt as _, div, px,
};
use outspike_core::{
    creator_lab::{
        ChannelDnaProfile, ChannelSelfComparison, CohortMetrics, MIN_CONTRAST_SAMPLE_COUNT,
    },
    i18n::Locale,
    scoring::{format_compact_views, format_duration},
};

impl CreatorLabView {
    pub(super) fn kpi_chip(
        label: &'static str,
        value: String,
        value_color: Hsla,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        v_flex()
            .flex_1()
            .min_w(px(110.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(control_radius(cx))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .gap(px(2.0))
            .child(
                div()
                    .text_size(scaled_f32(10.2, cx))
                    .text_color(pal.text_muted)
                    .truncate()
                    .child(label),
            )
            .child(
                div()
                    .font_family(mono_font.clone())
                    .text_size(scaled_f32(14.0, cx))
                    .font_bold()
                    .text_color(value_color)
                    .truncate()
                    .child(value),
            )
    }

    pub(super) fn render_cleaning_strip(
        profile: &ChannelDnaProfile,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let c = &profile.contrast.cleaning;
        let summary = match locale {
            Locale::En => format!(
                "Sample Hygiene: fetched {} uploads -> {} matured long-form (excluded {} Shorts <180s · {} cold-start <7d · {} paid-ad <0.15% like/view · {} on wall)",
                c.total_fetched,
                c.matured_sample_count,
                c.dropped_shorts,
                c.dropped_cold_start,
                c.dropped_paid_ad,
                c.organic_longform_count
            ),
            Locale::ZhCn => format!(
                "样本清洗透明度：拉取 {} 期 -> 保留 {} 期成熟长片用于对照（剔除 {} 条 Shorts <180s · {} 条 <7天冷启动 · {} 条疑似投流 <0.15% 赞播比 · 视觉墙展示 {} 期）",
                c.total_fetched,
                c.matured_sample_count,
                c.dropped_shorts,
                c.dropped_cold_start,
                c.dropped_paid_ad,
                c.organic_longform_count
            ),
        };

        h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(7.0))
            .rounded(control_radius(cx))
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
            .font_family(mono_font.clone())
            .text_size(scaled_f32(10.8, cx))
            .text_color(pal.text_sec)
            .child(
                Icon::new(IconName::ShieldCheck)
                    .size(px(13.0))
                    .text_color(pal.cyan),
            )
            .child(div().flex_1().child(summary))
    }

    pub(super) fn render_self_comparison_card(
        profile: &ChannelDnaProfile,
        cmp: &ChannelSelfComparison,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let dur_sign = if cmp.duration_delta_sec >= 0 {
            "+"
        } else {
            "-"
        };
        let dur_abs = u32::try_from(cmp.duration_delta_sec.unsigned_abs()).unwrap_or(0);
        let dur_delta_str = format!("{dur_sign}{}", format_duration(dur_abs));
        let cadence_sign = if cmp.cadence_delta_days >= 0.0 {
            "+"
        } else {
            ""
        };
        let br_sign = if cmp.breakout_rate_delta_pct >= 0.0 {
            "+"
        } else {
            ""
        };

        v_flex()
            .id("creator-lab-self-comparison")
            .test_support()
            .w_full()
            .gap_2()
            .p_3()
            .rounded(card_radius(cx))
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.accent)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(scaled_f32(12.2, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::UserCheck)
                                    .size(px(14.0))
                                    .text_color(pal.accent),
                            )
                            .child(match locale {
                                Locale::En => {
                                    format!("Benchmark vs My Channel ({})", cmp.self_channel_handle)
                                }
                                Locale::ZhCn => {
                                    format!("与「我的频道」横向对标 ({})", cmp.self_channel_handle)
                                }
                            }),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(scaled_f32(10.8, cx))
                            .text_color(pal.text_muted)
                            .child(format!(
                                "{} {} · {} {}",
                                format_compact_views(cmp.self_subs),
                                locale.strings().metric_subs,
                                locale.strings().metric_channel_median,
                                format_compact_views(cmp.self_median_views)
                            )),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::kpi_chip(
                        locale.pick("Peer / My Subs", "同行 / 我的订阅比"),
                        format!(
                            "{:.2}x ({} vs {})",
                            cmp.subs_ratio,
                            format_compact_views(profile.subs),
                            format_compact_views(cmp.self_subs)
                        ),
                        pal.text,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Peer / My Median", "同行 / 我的中位播放比"),
                        format!(
                            "{:.2}x ({} vs {})",
                            cmp.median_views_ratio,
                            format_compact_views(profile.median_views),
                            format_compact_views(cmp.self_median_views)
                        ),
                        pal.accent,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Duration Gap", "平均时长差"),
                        format!(
                            "{dur_delta_str} ({} vs {})",
                            format_duration(profile.contrast.avg_duration_sec),
                            format_duration(cmp.self_avg_duration_sec)
                        ),
                        pal.cyan,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Cadence & >2x Rate", "更新节奏与爆款率差"),
                        format!(
                            "{cadence_sign}{:.1}d · {br_sign}{:.1}%",
                            cmp.cadence_delta_days, cmp.breakout_rate_delta_pct
                        ),
                        pal.text,
                        pal,
                        mono_font,
                        cx,
                    )),
            )
    }

    fn render_contrast_row(
        metric: &'static str,
        top_val: String,
        bottom_val: String,
        delta: String,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        h_flex()
            .w_full()
            .items_center()
            .py(px(5.0))
            .px_2()
            .border_t_1()
            .border_color(pal.border)
            .text_size(scaled_f32(11.5, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(140.0))
                    .text_color(pal.text_sec)
                    .child(metric),
            )
            .child(
                div()
                    .w(px(110.0))
                    .font_family(mono_font.clone())
                    .font_bold()
                    .text_color(pal.accent)
                    .child(top_val),
            )
            .child(
                div()
                    .w(px(110.0))
                    .font_family(mono_font.clone())
                    .text_color(pal.text_muted)
                    .child(bottom_val),
            )
            .child(
                div()
                    .w(px(100.0))
                    .font_family(mono_font.clone())
                    .font_semibold()
                    .text_color(pal.cyan)
                    .child(delta),
            )
    }

    pub(super) fn render_contrast_matrix(
        profile: &ChannelDnaProfile,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let r_card = card_radius(cx);
        let (Some(top), Some(bot)) = (&profile.contrast.top_20, &profile.contrast.bottom_20) else {
            return v_flex()
                .id("creator-lab-contrast-card")
                .test_support()
                .w_full()
                .gap_1p5()
                .p_3()
                .rounded(r_card)
                .bg(pal.bg_panel)
                .border_1()
                .border_color(pal.border)
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .text_size(scaled_f32(12.5, cx))
                        .font_bold()
                        .text_color(pal.text)
                        .child(Icon::new(IconName::ChartColumn).size(px(14.0)))
                        .child(locale.pick(
                            "Top 20% vs Bottom 20% Controlled Contrast",
                            "Top 20% 爆款 vs Bottom 20% 扑街控制变量对照",
                        )),
                )
                .child(
                    div()
                        .text_size(scaled_f32(11.8, cx))
                        .text_color(pal.text_sec)
                        .child(match locale {
                            Locale::En => format!(
                                "Requires at least {MIN_CONTRAST_SAMPLE_COUNT} matured long-form uploads (>= 180s, >= 7d old) for reliable cohort contrast (currently {}).",
                                profile.sample_count
                            ),
                            Locale::ZhCn => format!(
                                "需至少 {MIN_CONTRAST_SAMPLE_COUNT} 期成熟长片（>= 180 秒且发布 >= 7 天）才计算高低分位对照，当前有效样本仅 {} 期（诚实呈现，拒绝小样本硬凑）。",
                                profile.sample_count
                            ),
                        }),
                );
        };

        let fmt_pct_delta = |a: f64, b: f64| -> String {
            let diff = a - b;
            if diff >= 0.0 {
                format!("+{diff:.1}%")
            } else {
                format!("{diff:.1}%")
            }
        };
        let dur_diff = i64::from(top.avg_duration_sec) - i64::from(bot.avg_duration_sec);
        let dur_delta = format!(
            "{}{}",
            if dur_diff >= 0 { "+" } else { "-" },
            format_duration(u32::try_from(dur_diff.unsigned_abs()).unwrap_or(0))
        );
        let views_ratio = if bot.median_views > 0 {
            format!("{:.1}x", top.median_views as f64 / bot.median_views as f64)
        } else {
            "-".to_owned()
        };
        let char_diff = top.title_style.avg_title_chars - bot.title_style.avg_title_chars;
        let char_delta = format!(
            "{}{:.1}",
            if char_diff >= 0.0 { "+" } else { "" },
            char_diff
        );
        let gap_delta = if top.avg_upload_gap_days > 0.0 && bot.avg_upload_gap_days > 0.0 {
            let d = top.avg_upload_gap_days - bot.avg_upload_gap_days;
            format!("{}{d:.1}d", if d >= 0.0 { "+" } else { "" })
        } else {
            "-".to_owned()
        };

        let render_cohort_header = |t: &CohortMetrics, b: &CohortMetrics| {
            h_flex()
                .w_full()
                .items_center()
                .py(px(4.0))
                .px_2()
                .text_size(scaled_f32(10.5, cx))
                .font_bold()
                .text_color(pal.text_muted)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(140.0))
                        .child(locale.pick("SIGNAL DIMENSION", "对照维度")),
                )
                .child(div().w(px(110.0)).text_color(pal.accent).child(format!(
                    "{} ({})",
                    locale.pick("TOP 20%", "前 20% 赢家"),
                    t.video_count
                )))
                .child(div().w(px(110.0)).child(format!(
                    "{} ({})",
                    locale.pick("BOTTOM 20%", "后 20% 扑街"),
                    b.video_count
                )))
                .child(
                    div()
                        .w(px(100.0))
                        .child(locale.pick("DELTA", "差值 / 倍数")),
                )
        };

        v_flex()
            .id("creator-lab-contrast-card")
            .test_support()
            .w_full()
            .gap_1()
            .p_3()
            .rounded(r_card)
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .pb_1()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(scaled_f32(12.5, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::ChartColumn)
                                    .size(px(14.0))
                                    .text_color(pal.accent),
                            )
                            .child(locale.pick(
                                "Top 20% vs Bottom 20% Controlled Contrast",
                                "Top 20% 爆款 vs Bottom 20% 扑街控制变量对照",
                            )),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(scaled_f32(10.5, cx))
                            .text_color(pal.text_muted)
                            .child(format!("n = {}", profile.sample_count)),
                    ),
            )
            .child(render_cohort_header(top, bot))
            .child(Self::render_contrast_row(
                locale.pick("Median Views", "中位播放量"),
                format_compact_views(top.median_views),
                format_compact_views(bot.median_views),
                views_ratio,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Avg Duration (Sweet Spot)", "平均时长甜点"),
                format_duration(top.avg_duration_sec),
                format_duration(bot.avg_duration_sec),
                dur_delta,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Avg Upload Gap", "发片间隔天数"),
                if top.avg_upload_gap_days > 0.0 {
                    format!("{:.1}d", top.avg_upload_gap_days)
                } else {
                    "-".to_owned()
                },
                if bot.avg_upload_gap_days > 0.0 {
                    format!("{:.1}d", bot.avg_upload_gap_days)
                } else {
                    "-".to_owned()
                },
                gap_delta,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Avg Title Length (chars)", "标题平均字数"),
                format!("{:.1}", top.title_style.avg_title_chars),
                format!("{:.1}", bot.title_style.avg_title_chars),
                char_delta,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Contains Number / $", "标题含数字 / 金额"),
                format!("{:.0}%", top.title_style.has_number_pct),
                format!("{:.0}%", bot.title_style.has_number_pct),
                fmt_pct_delta(
                    top.title_style.has_number_pct,
                    bot.title_style.has_number_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Contains Question (?)", "标题含反问 / 问号"),
                format!("{:.0}%", top.title_style.has_question_pct),
                format!("{:.0}%", bot.title_style.has_question_pct),
                fmt_pct_delta(
                    top.title_style.has_question_pct,
                    bot.title_style.has_question_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Negative / Warning Cue", "标题含否定 / 警示词"),
                format!("{:.0}%", top.title_style.has_negative_warning_pct),
                format!("{:.0}%", bot.title_style.has_negative_warning_pct),
                fmt_pct_delta(
                    top.title_style.has_negative_warning_pct,
                    bot.title_style.has_negative_warning_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Brackets () / []", "标题含括号补充说明"),
                format!("{:.0}%", top.title_style.has_brackets_pct),
                format!("{:.0}%", bot.title_style.has_brackets_pct),
                fmt_pct_delta(
                    top.title_style.has_brackets_pct,
                    bot.title_style.has_brackets_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
    }
}
