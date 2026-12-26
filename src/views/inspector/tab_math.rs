use super::render_shell::InspectorRenderTheme;
use super::{InspectorTab, InspectorView};
use crate::states::GlobalStore;
use gpui_kit::component::{
    Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    chart::BarChart,
    clipboard::Clipboard,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Corners, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div, px,
};
use outspike_core::{
    forensics::parse_description_chapters,
    i18n::{Locale, tr::inspector},
    models::{ChannelRecentUpload, SourceMode, TeardownMaterials, VideoOutlier},
    retention::{VideoForensicsExt, extract_production_hints, summarize_sponsor_segments},
    scoring::format_compact_views,
};

/// Datum rendered by the `gpui-kit 1.0.0` `BarChart` in Tab 1 (`Math`).
#[derive(Clone, Debug, PartialEq)]
pub struct UploadBarDatum {
    pub slot_label: SharedString,
    pub video_id: Option<SharedString>,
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
                slot_label: inspector::chart_slot_median(locale).into(),
                video_id: None,
                title: inspector::chart_title_channel_median(locale).into(),
                views: video.median_views as f64,
                is_target_outlier: false,
            },
            UploadBarDatum {
                slot_label: inspector::chart_slot_outlier(locale).into(),
                video_id: (!video.video_id.trim().is_empty())
                    .then(|| SharedString::from(video.video_id.clone())),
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
            let vid_opt =
                (!u.video_id.trim().is_empty()).then(|| SharedString::from(u.video_id.clone()));
            let tooltip_header = if u.published_at.is_empty() {
                u.title
            } else {
                let short_date = u.published_at.get(..10).unwrap_or(&u.published_at);
                format!("[{short_date}] {}", u.title)
            };
            UploadBarDatum {
                slot_label: format!("#{}", ix + 1).into(),
                video_id: vid_opt,
                title: tooltip_header.into(),
                views: views as f64,
                is_target_outlier: is_target,
            }
        })
        .collect()
}

impl InspectorView {
    // ── Tab 1 · Outlier Math (220px Clickable 15-Upload BarChart + 2-Col 11-Metric Grid + Description Refs) ──

    fn render_kv_metric_row(
        label: &str,
        value: String,
        value_color: Hsla,
        trailing: Option<AnyElement>,
        rt: &InspectorRenderTheme<'_>,
    ) -> AnyElement {
        let pal = rt.pal;
        h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_between()
            .gap_2p5()
            .px(px(13.0))
            .py(px(9.0))
            .rounded(rt.r_box(7.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .text_size(rt.fs(12.6))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(pal.text_sec)
                    .child(label.to_owned()),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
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
            .into_any_element()
    }

    pub(super) fn render_math_tab(
        &self,
        video: &VideoOutlier,
        materials: Option<&TeardownMaterials>,
        forensics: Option<&VideoForensicsExt>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let bars = build_upload_chart_bars(video, locale);
        let clickable_bars = bars.clone();
        let has_clickable_siblings = clickable_bars
            .iter()
            .any(|b| !b.is_target_outlier && b.video_id.is_some());

        let spike_fill = pal.hot;
        let baseline_fill: Hsla = pal.bar_base;
        let bar_top_r = rt.r_pill(3.5);
        let top_rounded = Corners {
            top_left: bar_top_r,
            top_right: bar_top_r,
            bottom_right: px(0.0),
            bottom_left: px(0.0),
        };
        let video_key: SharedString = video.video_id.clone().into();
        let series_name: SharedString = inspector::metric_views(locale).into();

        let (like_status_label, like_color) = if video.likes == 0 {
            (
                inspector::likes_hidden_audited(locale).to_owned(),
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
                        inspector::likes_organic_verified(locale)
                    ),
                    pal.status_ok,
                )
            } else {
                (
                    format!("{like_pct:.2}% ({})", inspector::likes_paid_ad_risk(locale)),
                    pal.hot,
                )
            }
        };

        let seed_display = if video.source_mode == SourceMode::Mined {
            format!(
                "{} ({})",
                video.matched_query,
                inspector::badge_mined(locale)
            )
        } else {
            video.matched_query.clone()
        };
        let copy_seed_el =
            Clipboard::new(SharedString::from(format!("copy-seed-{}", video.video_id)))
                .value(video.matched_query.clone())
                .into_any_element();

        // Assemble 2-column symmetric forensic metric cells (items 1..=10) + full-width item #11
        let mut cells: Vec<AnyElement> = Vec::with_capacity(10);
        cells.push(Self::render_kv_metric_row(
            inspector::math_row_baseline_median(locale),
            format!(
                "{} ({} {})",
                format_compact_views(video.median_views),
                video.recent_longform_count.max(1),
                inspector::math_uploads_unit(locale)
            ),
            pal.text,
            None,
            rt,
        ));
        cells.push(Self::render_kv_metric_row(
            inspector::math_row_outlier_multiplier(locale),
            format!(
                "{:.1}x ({} vs {})",
                video.outlier_multiplier,
                format_compact_views(video.views),
                format_compact_views(video.median_views)
            ),
            pal.hot,
            None,
            rt,
        ));
        {
            let vel_mult = video.effective_velocity_multiplier();
            let vph = video.effective_views_per_hour();
            let is_fresh = video.is_fresh_hot_video();
            cells.push(
                div()
                    .id("inspector-velocity-multiplier-row")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .child(Self::render_kv_metric_row(
                        inspector::math_row_velocity_multiplier(locale),
                        format!(
                            "{vel_mult:.1}x ({}/{} {})",
                            format_compact_views(vph),
                            inspector::unit_hour_short(locale),
                            inspector::vs_15_upload_vph(locale)
                        ),
                        if is_fresh || vel_mult >= 3.0 {
                            pal.hot
                        } else {
                            pal.cyan
                        },
                        None,
                        rt,
                    ))
                    .into_any_element(),
            );
        }
        cells.push(Self::render_kv_metric_row(
            inspector::math_row_views_to_subs(locale),
            format!(
                "{:.1}x ({} {})",
                video.views_to_subs,
                format_compact_views(video.subs),
                inspector::metric_subs(locale)
            ),
            pal.text,
            None,
            rt,
        ));
        {
            let age_h = video.effective_age_hours();
            let vph = video.effective_views_per_hour();
            let is_fresh = video.is_fresh_hot_video();
            let age_fmt = if age_h < 48.0 {
                format!("{age_h:.1}h")
            } else {
                format!("{:.0}d", video.age_days)
            };
            cells.push(Self::render_kv_metric_row(
                inspector::math_row_hourly_velocity(locale),
                format!(
                    "{} / {} ({age_fmt})",
                    format_compact_views(vph),
                    inspector::unit_hour_short(locale)
                ),
                if is_fresh { pal.hot } else { pal.cyan },
                None,
                rt,
            ));
        }
        cells.push(Self::render_kv_metric_row(
            inspector::math_row_daily_velocity(locale),
            format!(
                "{} / {} ({})",
                format_compact_views(video.views_per_day),
                inspector::unit_day_short(locale),
                if video.effective_age_hours() < 48.0 {
                    format!("{:.1}h", video.effective_age_hours())
                } else {
                    format!("{:.0}d", video.age_days)
                }
            ),
            pal.text,
            None,
            rt,
        ));
        cells.push(Self::render_kv_metric_row(
            inspector::math_row_organic_check(locale),
            like_status_label,
            like_color,
            None,
            rt,
        ));
        cells.push(Self::render_kv_metric_row(
            inspector::math_row_matched_seed(locale),
            seed_display,
            pal.cyan,
            Some(copy_seed_el),
            rt,
        ));

        if let Some(peak1) = forensics
            .and_then(|f| f.heatmap.as_ref())
            .and_then(|h| h.peak_windows.first())
            .cloned()
        {
            let peak_ts = peak1.peak_timestamp_label();
            let has_transcript = materials.is_some_and(|m| !m.transcript.is_empty());
            let jump_btn = Button::new("btn-math-jump-retention")
                .ghost()
                .xsmall()
                .label(inspector::math_jump_script_btn(locale))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if has_transcript {
                        this.jump_to_script_timestamp(&peak_ts, window, cx);
                    } else {
                        this.switch_tab(InspectorTab::Script, window, cx);
                    }
                }))
                .into_any_element();
            cells.push(Self::render_kv_metric_row(
                inspector::math_row_most_replayed_1(locale),
                format!(
                    "[{}] ({}%)",
                    peak1.time_range_label(),
                    peak1.intensity_pct()
                ),
                pal.hot,
                Some(jump_btn),
                rt,
            ));
        }

        if let Some(sb) = forensics
            .and_then(|f| summarize_sponsor_segments(&f.sponsor_segments, video.duration_sec))
        {
            let cut_in = sb
                .first_sponsor_timestamp_label()
                .unwrap_or_else(|| "-".to_owned());
            let ratio_str = sb
                .effective_content_ratio_pct
                .map_or_else(|| "-".to_owned(), |pct| format!("{pct:.1}%"));
            cells.push(Self::render_kv_metric_row(
                inspector::math_row_sponsorblock_purity(locale),
                format!(
                    "{ratio_str} ({} {cut_in})",
                    inspector::math_sb_cut_in(locale)
                ),
                pal.cyan,
                None,
                rt,
            ));
        }

        let mut paired_rows: Vec<AnyElement> = Vec::with_capacity(6);
        let mut iter = cells.into_iter();
        while let Some(first) = iter.next() {
            if let Some(second) = iter.next() {
                paired_rows.push(
                    h_flex()
                        .w_full()
                        .gap_2p5()
                        .child(first)
                        .child(second)
                        .into_any_element(),
                );
            } else {
                paired_rows.push(h_flex().w_full().child(first).into_any_element());
            }
        }

        let chapters = {
            let parsed = parse_description_chapters(&video.description, Some(video.duration_sec));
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
        if !hints.is_empty() {
            let labels: Vec<&str> = hints.iter().map(|h| h.label(locale)).collect();
            paired_rows.push(
                h_flex()
                    .w_full()
                    .child(Self::render_kv_metric_row(
                        inspector::math_row_format_hints(locale),
                        labels.join(" · "),
                        pal.text_sec,
                        None,
                        rt,
                    ))
                    .into_any_element(),
            );
        }

        v_flex()
            .w_full()
            .gap_4()
            .child(
                // Section Card 1: 220px 15-Upload BarChart + 2-Column 11-Metric Forensic Matrix
                v_flex()
                    .w_full()
                    .gap_3p5()
                    .p(px(18.0))
                    .rounded(rt.r_card)
                    .bg(pal.bg_card)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(rt.fs(12.5))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(if has_clickable_siblings {
                                        inspector::chart_click_bar_hint(locale)
                                    } else {
                                        inspector::chart_last_15_uploads(locale)
                                    }),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(12.8))
                                    .font_bold()
                                    .text_color(pal.hot)
                                    .child(format!(
                                        "{:.1}x {}",
                                        video.outlier_multiplier,
                                        inspector::vs_median_suffix(locale)
                                    )),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap_2()
                            .p_3()
                            .rounded(rt.r_box(9.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .w_full()
                                    .h(px(220.0))
                                    .child(
                                        BarChart::new(bars)
                                            .id("channel-15-uploads-bar-chart")
                                            .appear_key(video_key)
                                            .band(|d| d.slot_label.clone())
                                            .value(|d| d.views)
                                            .min_length(5.0)
                                            .name(series_name)
                                            .tooltip_title(|d| d.title.clone())
                                            .tooltip_value(|_d, v| {
                                                format_compact_views(v as u64).into()
                                            })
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
                            .when(has_clickable_siblings, |el| {
                                // Capability #6d: Clickable #1..#15 historical upload bar selector strip
                                el.child(
                                    h_flex()
                                        .id("upload-bars-click-strip")
                                        .test_support()
                                        .w_full()
                                        .items_center()
                                        .gap_1()
                                        .children(clickable_bars.into_iter().enumerate().map(
                                            |(ix, datum)| {
                                                let is_target = datum.is_target_outlier;
                                                let vid_opt = datum.video_id.clone();
                                                let can_click = !is_target && vid_opt.is_some();
                                                let slot_id = ElementId::Name(
                                                    format!("upload-bar-slot-{ix}").into(),
                                                );
                                                div()
                                                    .id(slot_id)
                                                    .test_support()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .py(px(3.0))
                                                    .rounded(rt.r_pill(4.0))
                                                    .bg(if is_target {
                                                        pal.hot
                                                    } else {
                                                        pal.bg_elevated
                                                    })
                                                    .border_1()
                                                    .border_color(if is_target {
                                                        pal.hot
                                                    } else {
                                                        pal.border
                                                    })
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(10.2))
                                                    .font_bold()
                                                    .text_center()
                                                    .text_color(if is_target {
                                                        pal.hot_badge_fg
                                                    } else {
                                                        pal.text_sec
                                                    })
                                                    .when(can_click, |btn| {
                                                        btn.cursor_pointer()
                                                            .hover(|h| {
                                                                h.border_color(pal.accent)
                                                                    .text_color(pal.accent)
                                                            })
                                                            .on_click(move |_, _, cx| {
                                                                if let Some(ref target_vid) =
                                                                    vid_opt
                                                                {
                                                                    let id_str =
                                                                        target_vid.to_string();
                                                                    GlobalStore::get(cx).update(
                                                                        cx,
                                                                        |store, cx| {
                                                                            store
                                                                                .inspect_channel_upload_bar(
                                                                                    &id_str, cx,
                                                                                );
                                                                        },
                                                                    );
                                                                }
                                                            })
                                                    })
                                                    .child(datum.slot_label)
                                            },
                                        )),
                                )
                            })
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .font_family(mono_font)
                                    .text_size(rt.fs(11.4))
                                    .text_color(pal.text_muted)
                                    .child(format!(
                                        "{}: {}",
                                        inspector::chart_footer_baseline_median(locale),
                                        format_compact_views(video.median_views)
                                    ))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .size(px(7.0))
                                                    .rounded(rt.r_pill(2.0))
                                                    .bg(pal.hot),
                                            )
                                            .child(format!(
                                                "{}: {}",
                                                inspector::chart_footer_this_outlier(locale),
                                                format_compact_views(video.views)
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("inspector-math-kv-grid")
                            .test_support()
                            .w_full()
                            .gap_2()
                            .children(paired_rows),
                    ),
            )
            .child(self.render_description_references_card(video, rt, cx))
    }
}
