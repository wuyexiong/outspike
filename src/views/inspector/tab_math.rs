use super::render_shell::InspectorRenderTheme;
use super::{InspectorTab, InspectorView};
use gpui_kit::component::{
    Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    chart::BarChart,
    clipboard::Clipboard,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Corners, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    forensics::parse_description_chapters,
    i18n::Locale,
    models::{ChannelRecentUpload, SourceMode, TeardownMaterials, VideoOutlier},
    retention::{VideoForensicsExt, extract_production_hints, summarize_sponsor_segments},
    scoring::format_compact_views,
};

/// Datum rendered by the `gpui-kit 1.0.0` `BarChart` in Tab 1 (`Math`).
#[derive(Clone, Debug, PartialEq)]
pub struct UploadBarDatum {
    pub slot_label: SharedString,
    pub title: SharedString,
    pub views: f64,
    pub is_target_outlier: bool,
}

/// Builds up to 15 chronological long-form upload bars for a channel, guaranteeing
/// the selected outlier video is present and flagged with `is_target_outlier = true`.
pub fn build_upload_chart_bars(video: &VideoOutlier, locale: Locale) -> Vec<UploadBarDatum> {
    if video.recent_uploads.is_empty() {
        return vec![
            UploadBarDatum {
                slot_label: locale.pick("Median", "基线").into(),
                title: locale
                    .pick("Channel Long-Form Median", "频道长视频平时中位数")
                    .into(),
                views: video.median_views as f64,
                is_target_outlier: false,
            },
            UploadBarDatum {
                slot_label: locale.pick("Outlier", "爆款").into(),
                title: video.title.clone().into(),
                views: video.views as f64,
                is_target_outlier: true,
            },
        ];
    }

    let mut items: Vec<ChannelRecentUpload> =
        video.recent_uploads.iter().take(15).cloned().collect();
    let contains_target = items.iter().any(|u| u.video_id == video.video_id);
    if !contains_target {
        if items.len() >= 15 {
            items.pop();
        }
        items.push(ChannelRecentUpload {
            video_id: video.video_id.clone(),
            title: video.title.clone(),
            views: video.views,
            duration_sec: video.duration_sec,
            published_at: video.published_at.clone(),
        });
    }

    // `playlistItems.list` returns newest-first; reverse or sort by `published_at` ascending
    // so time flows naturally left-to-right (#1 oldest .. #N newest).
    items.reverse();
    items.sort_by(|a, b| a.published_at.cmp(&b.published_at));

    items
        .into_iter()
        .enumerate()
        .map(|(ix, u)| {
            let is_target = u.video_id == video.video_id;
            let views = if is_target {
                video.views.max(u.views)
            } else {
                u.views
            };
            let tooltip_header = if u.published_at.is_empty() {
                u.title
            } else {
                let short_date = u.published_at.get(..10).unwrap_or(&u.published_at);
                format!("[{short_date}] {}", u.title)
            };
            UploadBarDatum {
                slot_label: format!("#{}", ix + 1).into(),
                title: tooltip_header.into(),
                views: views as f64,
                is_target_outlier: is_target,
            }
        })
        .collect()
}

impl InspectorView {
    // ── Tab 1 · Math (15-Upload BarChart + Tabular Metric Cards, §6.7) ──

    fn render_kv_metric_row(
        label: &str,
        value: String,
        value_color: Hsla,
        trailing: Option<gpui_kit::AnyElement>,
        rt: &InspectorRenderTheme<'_>,
    ) -> impl IntoElement {
        let pal = rt.pal;
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .px(px(10.0))
            .py(px(6.5))
            .rounded(rt.r_ctrl)
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .text_size(rt.fs(12.0))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(pal.text_sec)
                    .child(label.to_owned()),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_family(rt.mono_font.clone())
                            .font_bold()
                            .text_color(value_color)
                            .truncate()
                            .child(value),
                    )
                    .when_some(trailing, gpui_kit::ParentElement::child),
            )
    }

    pub(super) fn render_math_tab(
        video: &VideoOutlier,
        materials: Option<&TeardownMaterials>,
        forensics: Option<&VideoForensicsExt>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let s = locale.strings();
        let bars = build_upload_chart_bars(video, locale);
        let spike_fill = pal.hot;
        // TI-BC-03: neutral baseline bar color sourced from active OutspikePalette
        let baseline_fill: Hsla = pal.bar_base;
        let bar_top_r = rt.r_pill(3.5);
        let top_rounded = Corners {
            top_left: bar_top_r,
            top_right: bar_top_r,
            bottom_right: px(0.0),
            bottom_left: px(0.0),
        };
        let video_key: SharedString = video.video_id.clone().into();
        let series_name: SharedString = s.metric_views.into();

        let (like_status_label, like_color) = if video.likes == 0 {
            (
                locale
                    .pick("Likes Hidden (Views Audited)", "作者隐藏点赞 (播放已验真)")
                    .to_owned(),
                pal.text_sec,
            )
        } else {
            let like_pct = if video.views > 0 {
                (video.likes as f64 / video.views as f64) * 100.0
            } else {
                0.0
            };
            if like_pct >= 0.15 {
                (
                    format!(
                        "{like_pct:.2}% ({})",
                        locale.pick("Organic Verified", "自然推荐验真")
                    ),
                    pal.status_ok,
                )
            } else {
                (
                    format!(
                        "{like_pct:.2}% ({})",
                        locale.pick("<0.15% Paid-Ad Risk", "<0.15% 疑似投流")
                    ),
                    pal.hot,
                )
            }
        };

        let seed_display = if video.source_mode == SourceMode::Mined {
            format!("{} ({})", video.matched_query, s.badge_mined)
        } else {
            video.matched_query.clone()
        };
        let copy_seed_el =
            Clipboard::new(SharedString::from(format!("copy-seed-{}", video.video_id)))
                .value(video.matched_query.clone())
                .into_any_element();

        v_flex()
            .w_full()
            .gap_3()
            .p_3p5()
            .child(
                // 15-Upload BarChart Card
                v_flex()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(rt.r_box(8.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(rt.fs(11.5))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(s.chart_last_15_uploads),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(11.5))
                                    .font_bold()
                                    .text_color(pal.hot)
                                    .child(format!(
                                        "{:.1}x {}",
                                        video.outlier_multiplier,
                                        locale.pick("vs Median", "均值倍数")
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(176.0))
                            .p_1p5()
                            .rounded(rt.r_box(6.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                BarChart::new(bars)
                                    .id("channel-15-uploads-bar-chart")
                                    .appear_key(video_key)
                                    .band(|d| d.slot_label.clone())
                                    .value(|d| d.views)
                                    .min_length(5.0)
                                    .name(series_name)
                                    .tooltip_title(|d| d.title.clone())
                                    .tooltip_value(|_d, v| format_compact_views(v as u64).into())
                                    .fill(move |d, _bar_bounds, _chart_bounds, _align| {
                                        if d.is_target_outlier {
                                            spike_fill
                                        } else {
                                            baseline_fill
                                        }
                                    })
                                    .corner_radii(top_rounded)
                                    .padding_inner(0.32)
                                    .tick_margin(2)
                                    .value_axis(true)
                                    .value_tick_count(3)
                                    .value_tick_format(|v| format_compact_views(v as u64))
                                    .grid_dashed(true),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(11.0))
                            .text_color(pal.text_muted)
                            .child(format!(
                                "{}: {}",
                                locale.pick("Baseline Median", "频道平时中位数"),
                                format_compact_views(video.median_views)
                            ))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(div().size(px(7.0)).rounded(rt.r_pill(2.0)).bg(pal.hot))
                                    .child(format!(
                                        "{}: {}",
                                        locale.pick("This Outlier", "当前爆款"),
                                        format_compact_views(video.views)
                                    )),
                            ),
                    ),
            )
            .child(
                // Tabular Forensic Metric Cards
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(Self::render_kv_metric_row(
                        locale.pick("Baseline Median", "平时长片中位数"),
                        format!(
                            "{} ({} {})",
                            format_compact_views(video.median_views),
                            video.recent_longform_count.max(1),
                            locale.pick("uploads", "期样本")
                        ),
                        pal.text,
                        None,
                        rt,
                    ))
                    .child(Self::render_kv_metric_row(
                        locale.pick("Outlier Multiplier", "中位数异常倍数"),
                        format!(
                            "{:.1}x ({} vs {})",
                            video.outlier_multiplier,
                            format_compact_views(video.views),
                            format_compact_views(video.median_views)
                        ),
                        pal.hot,
                        None,
                        rt,
                    ))
                    .child({
                        let vel_mult = video.effective_velocity_multiplier();
                        let vph = video.effective_views_per_hour();
                        let is_fresh = video.is_fresh_hot_video();
                        div()
                            .id("inspector-velocity-multiplier-row")
                            .test_support()
                            .w_full()
                            .child(Self::render_kv_metric_row(
                                locale.pick("Velocity Multiplier", "相对流速倍数"),
                                format!(
                                    "{vel_mult:.1}x ({}/{} {})",
                                    format_compact_views(vph),
                                    locale.pick("hr", "时"),
                                    locale.pick("vs 15-upload VPH", "对比近15期流速")
                                ),
                                if is_fresh || vel_mult >= 3.0 {
                                    pal.hot
                                } else {
                                    pal.cyan
                                },
                                None,
                                rt,
                            ))
                    })
                    .child(Self::render_kv_metric_row(
                        locale.pick("Views / Subs Ratio", "播粉比 (播放/订阅)"),
                        format!(
                            "{:.1}x ({} {})",
                            video.views_to_subs,
                            format_compact_views(video.subs),
                            s.metric_subs
                        ),
                        pal.text,
                        None,
                        rt,
                    ))
                    .child({
                        let age_h = video.effective_age_hours();
                        let vph = video.effective_views_per_hour();
                        let is_fresh = video.is_fresh_hot_video();
                        let age_fmt = if age_h < 48.0 {
                            format!("{age_h:.1}h")
                        } else {
                            format!("{:.0}d", video.age_days)
                        };
                        Self::render_kv_metric_row(
                            locale.pick("Hourly Velocity (VPH)", "小时增速 (VPH)"),
                            format!(
                                "{} / {} ({age_fmt})",
                                format_compact_views(vph),
                                locale.pick("hr", "时")
                            ),
                            if is_fresh { pal.hot } else { pal.cyan },
                            None,
                            rt,
                        )
                    })
                    .child(Self::render_kv_metric_row(
                        locale.pick("Daily Velocity", "日均自然增速"),
                        format!(
                            "{} / {} ({})",
                            format_compact_views(video.views_per_day),
                            locale.pick("day", "天"),
                            if video.effective_age_hours() < 48.0 {
                                format!("{:.1}h", video.effective_age_hours())
                            } else {
                                format!("{:.0}d", video.age_days)
                            }
                        ),
                        pal.text,
                        None,
                        rt,
                    ))
                    .child(Self::render_kv_metric_row(
                        locale.pick("Organic / Ad Check", "有机推荐健康度核验"),
                        like_status_label,
                        like_color,
                        None,
                        rt,
                    ))
                    .child(Self::render_kv_metric_row(
                        locale.pick("Matched Seed Phrase", "命中的种子搜索词"),
                        seed_display,
                        pal.cyan,
                        Some(copy_seed_el),
                        rt,
                    ))
                    .when_some(
                        forensics
                            .and_then(|f| f.heatmap.as_ref())
                            .and_then(|h| h.peak_windows.first())
                            .cloned(),
                        |el, peak1| {
                            let jump_btn = Button::new("btn-math-jump-retention")
                                .ghost()
                                .xsmall()
                                .label(locale.pick("Script ->", "看原话 ->"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.switch_tab(InspectorTab::Script, window, cx);
                                }))
                                .into_any_element();
                            el.child(Self::render_kv_metric_row(
                                locale.pick("Most Replayed #1", "真实留存波峰 #1"),
                                format!(
                                    "[{}] ({}%)",
                                    peak1.time_range_label(),
                                    peak1.intensity_pct()
                                ),
                                pal.hot,
                                Some(jump_btn),
                                rt,
                            ))
                        },
                    )
                    .when_some(
                        forensics.and_then(|f| {
                            summarize_sponsor_segments(&f.sponsor_segments, video.duration_sec)
                        }),
                        |el, sb| {
                            let cut_in = sb
                                .first_sponsor_timestamp_label()
                                .unwrap_or_else(|| "-".to_owned());
                            let ratio_str = sb
                                .effective_content_ratio_pct
                                .map_or_else(|| "-".to_owned(), |pct| format!("{pct:.1}%"));
                            el.child(Self::render_kv_metric_row(
                                locale.pick("SponsorBlock Purity", "SponsorBlock 干货占比"),
                                format!("{ratio_str} ({} {cut_in})", locale.pick("cut-in", "切入")),
                                pal.cyan,
                                None,
                                rt,
                            ))
                        },
                    )
                    .map(|el| {
                        let chapters = {
                            let parsed = parse_description_chapters(
                                &video.description,
                                Some(video.duration_sec),
                            );
                            if parsed.is_empty() {
                                forensics.map_or_else(Vec::new, |f| f.chapters.clone())
                            } else {
                                parsed
                            }
                        };
                        let transcript = materials.map_or(&[][..], |m| m.transcript.as_slice());
                        let hints = forensics
                            .filter(|f| !f.production_hints.is_empty())
                            .map_or_else(
                                || extract_production_hints(video, &chapters, transcript),
                                |f| f.production_hints.clone(),
                            );
                        if hints.is_empty() {
                            el
                        } else {
                            let labels: Vec<&str> = hints.iter().map(|h| h.label(locale)).collect();
                            el.child(Self::render_kv_metric_row(
                                locale.pick("Format Hints", "制作形态参考"),
                                labels.join(" · "),
                                pal.text_sec,
                                None,
                                rt,
                            ))
                        }
                    }),
            )
    }
}
