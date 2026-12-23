use super::RadarGridView;
use crate::dialogs::{open_watchlist_batch_assign_dialog, watched_channels_from_videos};
use crate::states::GlobalStore;
use crate::theme::{OutspikePalette, control_radius, scaled_f32};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    briefing::{MAX_COMPARE_VIDEOS, MIN_COMPARE_VIDEOS},
    i18n::Locale,
    models::VideoOutlier,
};
use std::sync::Arc;

fn render_compare_dossier_row(
    ready: bool,
    fs_chip: Pixels,
    locale: Locale,
    pal: &OutspikePalette,
) -> impl IntoElement {
    // Tool-Agnostic Cross-Source Dossier 1-Click Copy / Export Row (Step 4.3, 0 Extra Quota)
    h_flex()
        .id("compare-dossier-row")
        .test_support()
        .w_full()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_1p5()
        .pt(px(4.0))
        .border_t_1()
        .border_color(pal.border)
        .child(
            h_flex()
                .items_center()
                .gap_1()
                .text_size(fs_chip)
                .font_semibold()
                .text_color(pal.text_sec)
                .child(Icon::new(IconName::Database).size(px(11.5)))
                .child(locale.pick(
                    "Cross-Source Dossier (Tool-Agnostic Facts)",
                    "跨源原始素材档案（工具无关事实包）",
                )),
        )
        .child(
            h_flex()
                .items_center()
                .flex_wrap()
                .gap_1p5()
                .child(
                    Button::new("btn-compare-dossier-copy-md")
                        .outline()
                        .xsmall()
                        .disabled(!ready)
                        .icon(IconName::Copy)
                        .label(locale.pick("Copy Dossier .md", "复制素材档案 MD"))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.copy_compare_source_dossier(false, cx);
                            });
                        }),
                )
                .child(
                    Button::new("btn-compare-dossier-copy-json")
                        .outline()
                        .xsmall()
                        .disabled(!ready)
                        .icon(IconName::Code)
                        .label(locale.pick("Copy Dossier .json", "复制素材档案 JSON"))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.copy_compare_source_dossier(true, cx);
                            });
                        }),
                )
                .child(
                    Button::new("btn-compare-dossier-export-md")
                        .outline()
                        .xsmall()
                        .disabled(!ready)
                        .icon(IconName::Download)
                        .label(locale.pick("Export Dossier .md", "导出素材档案 .md"))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.export_compare_source_dossier(false, cx);
                            });
                        }),
                )
                .child(
                    Button::new("btn-compare-dossier-export-json")
                        .outline()
                        .xsmall()
                        .disabled(!ready)
                        .icon(IconName::FileText)
                        .label(locale.pick("Export Dossier .json", "导出素材档案 .json"))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.export_compare_source_dossier(true, cx);
                            });
                        }),
                ),
        )
}

fn render_compare_selected_chip(
    idx: usize,
    v: &VideoOutlier,
    r_ctrl: Pixels,
    fs_chip: Pixels,
    pal: &OutspikePalette,
) -> impl IntoElement {
    let vid_remove = v.video_id.clone();
    let short_title: String = {
        let mut chars = v.title.chars();
        let head: String = chars.by_ref().take(28).collect();
        if chars.next().is_some() {
            format!("{head}...")
        } else {
            head
        }
    };

    h_flex()
        .id(ElementId::Name(
            format!("compare-chip-{}", v.video_id).into(),
        ))
        .test_support()
        .items_center()
        .gap_1()
        .px(px(7.0))
        .py(px(2.5))
        .rounded(r_ctrl)
        .bg(pal.bg_card)
        .border_1()
        .border_color(pal.border)
        .text_size(fs_chip)
        .text_color(pal.text)
        .cursor_pointer()
        .hover(|s| s.border_color(pal.accent))
        .on_click(move |_, _, cx| {
            let target = vid_remove.clone();
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.toggle_compare_video(&target, cx);
            });
        })
        .child(
            div()
                .font_bold()
                .text_color(pal.accent)
                .child(format!("#{}", idx + 1)),
        )
        .child(div().child(short_title))
        .child(
            div()
                .text_color(pal.text_muted)
                .child(format!("{:.1}x", v.outlier_multiplier)),
        )
}

impl RadarGridView {
    pub(super) fn render_compare_action_bar(
        selected_videos: &[Arc<VideoOutlier>],
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let count = selected_videos.len();
        let ready = (MIN_COMPARE_VIDEOS..=MAX_COMPARE_VIDEOS).contains(&count);
        let batch_channels = watched_channels_from_videos(selected_videos);
        let unique_ch_cnt = batch_channels.len();
        let r_ctrl = control_radius(cx);
        let fs_hdr = scaled_f32(11.5, cx);
        let fs_chip = scaled_f32(10.8, cx);

        let status_copy = if ready {
            locale.pick(
                "Topic Compare Ready · 0 extra quota (reuses local SQLite cache)",
                "横向对比就绪 · 0 额外配额（复用本地 SQLite 缓存字幕/热评/留存波峰）",
            )
        } else {
            locale.pick(
                "Select 1 more video (2--5) to unlock Topic Compare Brief & AI Differentiation Prompt",
                "再勾选 1 条同主题视频（2--5 条）即可生成横向对比简报与 AI 差异化定题指令",
            )
        };

        v_flex()
            .id("compare-action-bar")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .gap_1p5()
            .px_4()
            .py(px(8.0))
            .bg(pal.accent_soft)
            .border_b_1()
            .border_color(pal.accent)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.accent)
                                    .text_color(pal.accent_fg)
                                    .text_size(fs_hdr)
                                    .font_bold()
                                    .child(Icon::new(IconName::Layers).size(px(12.0)))
                                    .child(format!("{count}/{MAX_COMPARE_VIDEOS}")),
                            )
                            .child(
                                div()
                                    .text_size(fs_hdr)
                                    .font_semibold()
                                    .text_color(pal.text)
                                    .child(status_copy),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-compare-copy-ai")
                                    .xsmall()
                                    .when(ready, Button::primary)
                                    .when(!ready, Button::outline)
                                    .disabled(!ready)
                                    .icon(IconName::Sparkles)
                                    .label(
                                        locale.pick("Copy AI Topic Prompt", "复制 AI 差异化定题"),
                                    )
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_compare_ai_prompt(None, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-copy-md")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::Copy)
                                    .label(locale.pick("Copy Brief (.md)", "复制对比简报"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_compare_brief_markdown(cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-export-md")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::FileText)
                                    .label(locale.pick("Export .md", "导出 .md"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_compare_brief(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-export-json")
                                    .outline()
                                    .xsmall()
                                    .disabled(!ready)
                                    .icon(IconName::Code)
                                    .label(locale.pick("Export .json", "导出 .json"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_compare_brief(true, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-add-watchlist")
                                    .outline()
                                    .xsmall()
                                    .disabled(unique_ch_cnt == 0)
                                    .icon(IconName::UserPlus)
                                    .label(match locale {
                                        Locale::En => {
                                            format!("Add to Watchlist ({unique_ch_cnt})")
                                        }
                                        Locale::ZhCn => {
                                            format!("加入观察分组 ({unique_ch_cnt})")
                                        }
                                    })
                                    .tooltip(locale.pick(
                                        "Batch-add selected videos' channels into an existing or new Watchlist group (auto-deduplicated)",
                                        "将已勾选视频所属频道自动去重并批量归入已有或新建观察分组",
                                    ))
                                    .on_click(move |_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_watchlist_batch_assign_dialog(
                                                &batch_channels,
                                                count,
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            )
                            .child(
                                Button::new("btn-compare-clear")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Trash)
                                    .label(locale.pick("Clear", "清空"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.clear_compare_selection(cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(render_compare_dossier_row(ready, fs_chip, locale, pal))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .children(selected_videos.iter().enumerate().map(|(idx, v)| {
                        render_compare_selected_chip(idx, v, r_ctrl, fs_chip, pal)
                    })),
            )
    }
}
