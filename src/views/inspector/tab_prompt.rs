use super::InspectorView;
use super::render_shell::{InspectorRenderTheme, InspectorVideoSnapshot};
use crate::states::{CommentsLoadState, ForensicsLoadState, GlobalStore, TranscriptLoadState};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, PRIMARY_CTA_HEIGHT, fixed_height_input, full_width_select_box,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState, Textarea},
    notification::NotificationType,
    select::{Select, SelectItem},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClipboardItem, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, TestSupportExt as _, Window, div, px,
};
use outspike_core::{
    forensics::{extract_comment_insights, parse_description_chapters},
    i18n::Locale,
    models::PromptTemplateKind,
    prompt_builder::{PromptContext, TranscriptBudget, build_forensic_prompt},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TemplateSelectOption {
    label: SharedString,
    value: PromptTemplateKind,
}

impl SelectItem for TemplateSelectOption {
    type Value = PromptTemplateKind;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

pub(super) fn build_prompt_template_options(locale: Locale) -> Vec<TemplateSelectOption> {
    PromptTemplateKind::ALL
        .into_iter()
        .map(|kind| TemplateSelectOption {
            label: kind.title(locale).into(),
            value: kind,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PromptSyncSignature {
    video_id: String,
    materials_revision: u64,
    study_notes_revision: u64,
    kind: PromptTemplateKind,
    transcript_budget: TranscriptBudget,
    target_niche: String,
    locale: Locale,
}

impl InspectorView {
    pub const fn target_niche_state(&self) -> &Entity<InputState> {
        &self.target_niche_input
    }

    pub const fn prompt_kind(&self) -> PromptTemplateKind {
        self.prompt_kind
    }

    pub const fn transcript_budget(&self) -> TranscriptBudget {
        self.transcript_budget
    }

    pub fn set_transcript_budget(
        &mut self,
        budget: TranscriptBudget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transcript_budget == budget {
            return;
        }
        self.transcript_budget = budget;
        self.sync_prompt_preview(window, cx);
        cx.notify();
    }

    pub fn set_prompt_template(
        &mut self,
        kind: PromptTemplateKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_kind = kind;
        self.prompt_template_select.update(cx, |s, cx| {
            s.set_selected_value(&kind, window, cx);
        });
        self.sync_prompt_preview(window, cx);
        cx.notify();
    }

    pub fn set_target_niche(
        &mut self,
        niche: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let val: SharedString = niche.into();
        self.target_niche_input.update(cx, |s, cx| {
            s.set_value(val, window, cx);
        });
        self.sync_prompt_preview(window, cx);
        cx.notify();
    }

    /// Assembles the live Markdown forensic prompt for the currently selected outlier.
    pub fn build_current_forensic_prompt(&self, cx: &App) -> String {
        let store = cx.global::<GlobalStore>().read(cx);
        let Some(ref video) = store.selected_video else {
            return String::new();
        };
        let target_niche = self.target_niche_input.read(cx).value();
        let mut prompt_ctx =
            PromptContext::new(video, store.locale).with_transcript_budget(self.transcript_budget);
        if let Some(ref mats) = store.active_materials
            && mats.video_id == video.video_id
        {
            prompt_ctx = prompt_ctx.with_materials(mats.as_ref());
        }
        if let Some(ref ext) = store.active_forensics
            && ext.video_id == video.video_id
        {
            prompt_ctx = prompt_ctx.with_forensics(ext.as_ref());
        }
        if let Some(note) = store.study_note_for(&video.video_id) {
            prompt_ctx = prompt_ctx.with_study_note(note);
        }
        if !target_niche.trim().is_empty() {
            prompt_ctx = prompt_ctx.with_target_niche(target_niche.as_ref());
        }
        build_forensic_prompt(self.prompt_kind, &prompt_ctx)
    }

    pub(super) fn sync_prompt_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (opt_vid, materials_revision, study_notes_revision, locale) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.selected_video.as_ref().map(|v| v.video_id.clone()),
                store.materials_revision,
                store.study_notes_revision,
                store.locale,
            )
        };

        let Some(video_id) = opt_vid else {
            if self.last_prompt_sig.take().is_some() {
                self.prompt_preview_state.update(cx, |s, cx| {
                    s.set_value(SharedString::default(), window, cx);
                });
            }
            return;
        };

        let target_niche = self.target_niche_input.read(cx).value().to_string();
        let next_sig = PromptSyncSignature {
            video_id,
            materials_revision,
            study_notes_revision,
            kind: self.prompt_kind,
            transcript_budget: self.transcript_budget,
            target_niche,
            locale,
        };

        if self.last_prompt_sig.as_ref() == Some(&next_sig) {
            return;
        }

        let markdown = self.build_current_forensic_prompt(cx);
        self.last_prompt_sig = Some(next_sig);
        self.prompt_preview_state.update(cx, |s, cx| {
            s.set_value(markdown, window, cx);
        });
    }

    // ── Tab 4 · Prompt (4 Bilingual Perspectives + Target Niche + Live Markdown Preview + Toast Copy, §6.10) ──

    pub(super) fn render_prompt_tab(
        &self,
        snap: &InspectorVideoSnapshot<'_>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = snap.video;
        let comments_state = snap.comments_state;
        let transcript_state = snap.transcript_state;
        let forensics_state = snap.forensics_state;
        let materials = snap.materials;
        let forensics = snap.forensics;
        let has_api_key = rt.has_api_key;
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let s = locale.strings();
        let comment_cnt = materials.map_or(0, |m| m.comments.len());
        let transcript_cnt = materials.map_or(0, |m| m.transcript.len());
        let comments_ready = matches!(comments_state, CommentsLoadState::Loaded { .. });
        let comments_loading = matches!(comments_state, CommentsLoadState::Loading);
        let transcript_ready =
            matches!(transcript_state, TranscriptLoadState::Loaded { .. }) && transcript_cnt > 0;
        let chapters_cnt = {
            let parsed = parse_description_chapters(&video.description, Some(video.duration_sec));
            if parsed.is_empty() {
                forensics.map_or(0, |f| f.chapters.len())
            } else {
                parsed.len()
            }
        };
        let comment_insights = extract_comment_insights(
            materials.map_or(&[], |m| m.comments.as_slice()),
            Some(video.duration_sec),
        );
        let signal_cnt =
            comment_insights.timestamp_anchors.len() + comment_insights.demand_signals.len();
        let retention_peak_cnt = forensics
            .and_then(|f| f.heatmap.as_ref())
            .map_or(0, |h| h.peak_windows.len());
        let forensics_loading = matches!(forensics_state, ForensicsLoadState::Loading);
        let forensics_not_loaded = matches!(forensics_state, ForensicsLoadState::NotLoaded);
        let has_pacing = forensics.and_then(|f| f.pacing.as_ref()).is_some() || transcript_ready;
        let has_sponsor = forensics.is_some_and(|f| !f.sponsor_segments.is_empty());
        let budget = self.transcript_budget;

        v_flex()
            .w_full()
            .gap_3()
            .p_3p5()
            .child(
                // 1. Forensic Perspective Template Dropdown (4 Bilingual Templates)
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_size(rt.fs(11.2))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(locale.pick(
                                "Forensic Teardown Perspective (4 Templates)",
                                "专业法医拆解视角模板（4 套双语母版）",
                            )),
                    )
                    .child(full_width_select_box(
                        rt.sp(FILTER_CONTROL_HEIGHT),
                        Select::new(&self.prompt_template_select)
                            .id("inspector-prompt-template-select")
                            .w_full()
                            .h(rt.sp(FILTER_CONTROL_HEIGHT)),
                    )),
            )
            .child(
                // 2. Target Adaptation Niche Optional Input
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_size(rt.fs(11.2))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(locale.pick(
                                "My Target Adaptation Niche (Optional)",
                                "我的目标改编赛道（可选）",
                            )),
                    )
                    .child(
                        div()
                            .id("inspector-target-niche-box")
                            .w_full()
                            .h(rt.sp(FILTER_CONTROL_HEIGHT))
                            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                if this.target_niche_input.focus_handle(cx).is_focused(window) {
                                    window.blur(cx);
                                }
                            }))
                            .child(fixed_height_input(
                                Input::new(&self.target_niche_input)
                                    .id("inspector-target-niche")
                                    .cleanable(true)
                                    .prefix(Icon::new(IconName::Crosshair).size(px(13.5))),
                                rt.sp(FILTER_CONTROL_HEIGHT),
                            )),
                    ),
            )
            .child(
                // 3. Bundled Evidence Status Bar (with 1-click Hot Comments loader if not yet loaded)
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_sec)
                            .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.status_ok))
                            .child(locale.pick("15-Upload Math", "15期基线数据")),
                    )
                    .child(if comments_ready {
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_sec)
                            .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.status_ok))
                            .child(format!(
                                "{} ({comment_cnt})",
                                locale.pick("Hot Comments", "热评")
                            ))
                            .into_any_element()
                    } else if has_api_key {
                        Button::new("prompt-quick-load-comments")
                            .outline()
                            .xsmall()
                            .loading(comments_loading)
                            .icon(IconName::MessageSquare)
                            .label(locale.pick("+ Load Hot 20 (1 unit)", "+ 拉取热评 (1点)"))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.fetch_hot_comments_for_selected(false, cx);
                                });
                            })
                            .into_any_element()
                    } else {
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_muted)
                            .child(locale.pick("Comments: Unloaded", "热评: 未加载"))
                            .into_any_element()
                    })
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(if transcript_ready {
                                pal.text_sec
                            } else {
                                pal.text_muted
                            })
                            .child(
                                div()
                                    .size(px(5.5))
                                    .rounded(px(99.0))
                                    .bg(if transcript_ready {
                                        pal.status_ok
                                    } else {
                                        pal.text_muted
                                    }),
                            )
                            .child(if transcript_ready {
                                format!(
                                    "{} ({transcript_cnt})",
                                    locale.pick("Hook+Script", "钩子+字幕")
                                )
                            } else {
                                locale
                                    .pick("No Captions (Degraded)", "无字幕 (已平滑降级)")
                                    .to_owned()
                            }),
                    )
                    .when(chapters_cnt > 0, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.cyan))
                                .child(format!(
                                    "{} ({chapters_cnt})",
                                    locale.pick("Chapters", "官方章节")
                                )),
                        )
                    })
                    .when(signal_cnt > 0, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.hot))
                                .child(format!(
                                    "{} ({signal_cnt})",
                                    locale.pick("Comment Signals", "评论矿脉")
                                )),
                        )
                    })
                    .when(retention_peak_cnt > 0, |el| {
                        el.child(
                            h_flex()
                                .id("prompt-evidence-retention-peaks")
                                .test_support()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.hot))
                                .child(format!(
                                    "{} ({retention_peak_cnt})",
                                    locale.pick("Retention Peaks", "留存波峰")
                                )),
                        )
                    })
                    .when(
                        retention_peak_cnt == 0 && (forensics_not_loaded || forensics_loading),
                        |el| {
                            el.child(
                                Button::new("prompt-quick-load-forensics")
                                    .outline()
                                    .xsmall()
                                    .loading(forensics_loading)
                                    .icon(IconName::Flame)
                                    .label(locale.pick(
                                        "+ Load Retention (0 Quota)",
                                        "+ 提取留存波峰 (0配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.fetch_forensics_for_selected(false, cx);
                                        });
                                    }),
                            )
                        },
                    )
                    .when(has_pacing, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.cyan))
                                .child(locale.pick("Pacing Ref", "语速参考")),
                        )
                    })
                    .when(has_sponsor, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.streak_bg))
                                .child("SponsorBlock"),
                        )
                    }),
            )
            .child(
                // 3b. Transcript Context Budget Toggle (Full Script vs Compact 12K)
                h_flex()
                    .id("inspector-transcript-budget-row")
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(rt.fs(11.0))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(locale.pick("Transcript Context", "逐字稿注入长度")),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("btn-prompt-budget-full")
                                    .xsmall()
                                    .when(budget == TranscriptBudget::Full, Button::primary)
                                    .when(budget != TranscriptBudget::Full, Button::outline)
                                    .label(TranscriptBudget::Full.label(locale))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_transcript_budget(
                                            TranscriptBudget::Full,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("btn-prompt-budget-compact")
                                    .xsmall()
                                    .when(budget == TranscriptBudget::Compact12k, Button::primary)
                                    .when(budget != TranscriptBudget::Compact12k, Button::outline)
                                    .label(TranscriptBudget::Compact12k.label(locale))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_transcript_budget(
                                            TranscriptBudget::Compact12k,
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            .child(
                // 4. Primary CTA: Write to System Clipboard + Push Notification (§6.10)
                // Placed immediately below controls & evidence pills so 1-click copy requires zero extra scroll.
                Button::new("btn-copy-forensic-prompt")
                    .primary()
                    .w_full()
                    .h(rt.sp(PRIMARY_CTA_HEIGHT))
                    .icon(IconName::Copy)
                    .label(s.action_copy_prompt)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let prompt_markdown = this.build_current_forensic_prompt(cx);
                        let toast_msg = cx
                            .global::<GlobalStore>()
                            .read(cx)
                            .locale
                            .strings()
                            .toast_prompt_copied;
                        cx.write_to_clipboard(ClipboardItem::new_string(prompt_markdown));
                        window.push_notification((NotificationType::Success, toast_msg), cx);
                    })),
            )
            .child(
                // 4b. Tool-Agnostic Source Dossier 1-Click Copy / Export Strip (Step 4.3, 0 Extra Quota)
                v_flex()
                    .id("inspector-source-dossier-strip")
                    .test_support()
                    .w_full()
                    .gap_1p5()
                    .p_2()
                    .rounded(rt.r_box(7.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .text_size(rt.fs(10.8))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(Icon::new(IconName::Database).size(px(11.5)))
                                    .child(locale.pick(
                                        "Source Dossier (Tool-Agnostic)",
                                        "原始素材档案（工具无关事实包）",
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(9.8))
                                    .text_color(pal.text_muted)
                                    .child("0 quota"),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new("btn-insp-dossier-copy-md")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Copy)
                                    .label(locale.pick("Copy MD", "复制 MD"))
                                    .tooltip(locale.pick(
                                        "Copy tool-agnostic Source Dossier (Markdown, 0 quota)",
                                        "复制工具无关原始素材档案 (Markdown，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_selected_source_dossier(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-insp-dossier-copy-json")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Code)
                                    .label(locale.pick("Copy JSON", "复制 JSON"))
                                    .tooltip(locale.pick(
                                        "Copy tool-agnostic Source Dossier (JSON, 0 quota)",
                                        "复制工具无关原始素材档案 (JSON，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_selected_source_dossier(true, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-insp-dossier-export-md")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Download)
                                    .label(locale.pick("Export .md", "导出 .md"))
                                    .tooltip(locale.pick(
                                        "Export tool-agnostic Source Dossier (.md to Downloads, 0 quota)",
                                        "导出工具无关原始素材档案 (.md 至下载目录，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_selected_source_dossier(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-insp-dossier-export-json")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::FileText)
                                    .label(locale.pick("Export .json", "导出 .json"))
                                    .tooltip(locale.pick(
                                        "Export tool-agnostic Source Dossier (.json to Downloads, 0 quota)",
                                        "导出工具无关原始素材档案 (.json 至下载目录，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_selected_source_dossier(true, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                // 5. Live Structured Markdown Preview Box (auto-grows inside unified inspector scroll — zero nested scroll trap)
                v_flex()
                    .id("inspector-prompt-preview-box")
                    .w_full()
                    .gap_1()
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        if this
                            .prompt_preview_state
                            .focus_handle(cx)
                            .is_focused(window)
                        {
                            window.blur(cx);
                        }
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(rt.fs(11.2))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(locale.pick(
                                        "Assembled Markdown Prompt Preview",
                                        "实时组装 Markdown 拆解指令预览",
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.2))
                                    .text_color(pal.text_muted)
                                    .child("Claude / GPT / Gemini"),
                            ),
                    )
                    .child(
                        Textarea::new(&self.prompt_preview_state)
                            .accessibility_id("inspector-prompt-preview")
                            .readonly(true)
                            .bg(pal.bg_app)
                            .font_family(mono_font)
                            .text_size(rt.fs(11.3)),
                    ),
            )
    }
}
