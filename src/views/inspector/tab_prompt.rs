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
    AnyElement, App, ClipboardItem, Context, Entity, Focusable as _, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, Styled as _, TestSupportExt as _, Window, div,
    px,
};
use outspike_core::{
    dossier::extract_description_references_for_video,
    forensics::{extract_comment_insights, parse_description_chapters},
    i18n::{Locale, active_ui_locale, tr::inspector},
    models::PromptTemplateKind,
    prompt_builder::{PromptContext, TranscriptBudget, build_forensic_prompt},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TemplateSelectOption {
    kind: PromptTemplateKind,
}

impl SelectItem for TemplateSelectOption {
    type Value = PromptTemplateKind;

    fn title(&self) -> SharedString {
        self.kind.title(active_ui_locale()).into()
    }

    fn value(&self) -> &Self::Value {
        &self.kind
    }
}

pub(super) fn build_prompt_template_options() -> Vec<TemplateSelectOption> {
    PromptTemplateKind::ALL
        .into_iter()
        .map(|kind| TemplateSelectOption { kind })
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
        // Skip generating & shaping 50-150 KB full-transcript Markdown into the 2,000-line
        // `TextareaState` while `InspectorView` is hidden or another tab is active; `switch_tab`
        // and `InspectorView::render` invoke `sync_prompt_preview` immediately when Tab 4 opens.
        if self.active_tab != super::InspectorTab::Prompt
            || !cx.global::<GlobalStore>().read(cx).is_video_detail_open()
        {
            return;
        }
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

    fn render_evidence_chip(
        id: Option<&'static str>,
        dot_color: Option<Hsla>,
        text: impl Into<SharedString>,
        muted_text: bool,
        rt: &InspectorRenderTheme<'_>,
    ) -> AnyElement {
        let pal = rt.pal;
        let chip = h_flex()
            .items_center()
            .gap_1()
            .px(px(7.0))
            .py(px(2.5))
            .rounded(rt.r_pill(4.5))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .font_family(rt.mono_font.clone())
            .text_size(rt.fs(10.0))
            .text_color(if muted_text {
                pal.text_muted
            } else {
                pal.text_sec
            })
            .when_some(dot_color, |el, col| {
                el.child(div().size(px(5.5)).rounded(px(99.0)).bg(col))
            })
            .child(text.into());
        match id {
            Some(elem_id) => chip.id(elem_id).test_support().into_any_element(),
            None => chip.into_any_element(),
        }
    }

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
        let blueprint_act_cnt = Self::assemble_live_story_blueprint(snap, rt, cx).acts.len();
        let desc_ref_cnt =
            extract_description_references_for_video(&video.description, Some(&video.video_id))
                .len();
        let budget = self.transcript_budget;

        v_flex()
            .id("inspector-prompt-studio-card")
            .test_support()
            .w_full()
            .p(px(18.0))
            .rounded(rt.r_card)
            .bg(pal.bg_card)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .id("inspector-prompt-split")
                    .test_support()
                    .w_full()
                    .items_start()
                    .gap(px(18.0))
                    .child(
                        v_flex()
                            .w(px(380.0))
                            .flex_shrink_0()
                            .gap_3p5()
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
                                            .child(inspector::prompt_perspective_label(locale)),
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
                                            .child(inspector::prompt_target_niche_label(locale)),
                                    )
                                    .child(
                                        div()
                                            .id("inspector-target-niche-box")
                                            .w_full()
                                            .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                            .on_mouse_down_out(cx.listener(
                                                |this, _, window, cx| {
                                                    if this
                                                        .target_niche_input
                                                        .focus_handle(cx)
                                                        .is_focused(window)
                                                    {
                                                        window.blur(cx);
                                                    }
                                                },
                                            ))
                                            .child(fixed_height_input(
                                                Input::new(&self.target_niche_input)
                                                    .id("inspector-target-niche")
                                                    .cleanable(true)
                                                    .prefix(
                                                        Icon::new(IconName::Crosshair)
                                                            .size(px(13.5)),
                                                    ),
                                                rt.sp(FILTER_CONTROL_HEIGHT),
                                            )),
                                    ),
                            )
                            .child(
                                // 3. Bundled Evidence Status Bar
                                h_flex()
                                    .w_full()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_1p5()
                                    .child(Self::render_evidence_chip(
                                        None,
                                        Some(pal.status_ok),
                                        inspector::pill_15_upload_math(locale),
                                        false,
                                        rt,
                                    ))
                                    .child(if comments_ready {
                                        Self::render_evidence_chip(
                                            None,
                                            Some(pal.status_ok),
                                            format!(
                                                "{} ({comment_cnt})",
                                                inspector::pill_hot_comments(locale)
                                            ),
                                            false,
                                            rt,
                                        )
                                    } else if has_api_key {
                                        Button::new("prompt-quick-load-comments")
                                            .outline()
                                            .xsmall()
                                            .loading(comments_loading)
                                            .icon(IconName::MessageSquare)
                                            .label(inspector::btn_quick_load_comments(locale))
                                            .on_click(|_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store
                                                        .fetch_hot_comments_for_selected(false, cx);
                                                });
                                            })
                                            .into_any_element()
                                    } else {
                                        Self::render_evidence_chip(
                                            None,
                                            None,
                                            inspector::pill_comments_unloaded(locale),
                                            true,
                                            rt,
                                        )
                                    })
                                    .child(if transcript_ready {
                                        Self::render_evidence_chip(
                                            None,
                                            Some(pal.status_ok),
                                            format!(
                                                "{} ({transcript_cnt})",
                                                inspector::pill_hook_plus_script(locale)
                                            ),
                                            false,
                                            rt,
                                        )
                                    } else {
                                        Self::render_evidence_chip(
                                            None,
                                            Some(pal.text_muted),
                                            inspector::pill_no_captions_degraded(locale),
                                            true,
                                            rt,
                                        )
                                    })
                                    .when(blueprint_act_cnt > 0, |el| {
                                        el.child(Self::render_evidence_chip(
                                            Some("prompt-evidence-story-blueprint"),
                                            Some(pal.cyan),
                                            inspector::pill_story_blueprint(
                                                locale,
                                                blueprint_act_cnt,
                                            ),
                                            false,
                                            rt,
                                        ))
                                    })
                                    .when(desc_ref_cnt > 0, |el| {
                                        el.child(Self::render_evidence_chip(
                                            Some("prompt-evidence-desc-refs"),
                                            Some(pal.status_ok),
                                            inspector::pill_desc_refs(locale, desc_ref_cnt),
                                            false,
                                            rt,
                                        ))
                                    })
                                    .when(chapters_cnt > 0, |el| {
                                        el.child(Self::render_evidence_chip(
                                            None,
                                            Some(pal.cyan),
                                            format!(
                                                "{} ({chapters_cnt})",
                                                inspector::pill_chapters(locale)
                                            ),
                                            false,
                                            rt,
                                        ))
                                    })
                                    .when(signal_cnt > 0, |el| {
                                        el.child(Self::render_evidence_chip(
                                            None,
                                            Some(pal.hot),
                                            format!(
                                                "{} ({signal_cnt})",
                                                inspector::pill_comment_signals(locale)
                                            ),
                                            false,
                                            rt,
                                        ))
                                    })
                                    .when(retention_peak_cnt > 0, |el| {
                                        el.child(Self::render_evidence_chip(
                                            Some("prompt-evidence-retention-peaks"),
                                            Some(pal.hot),
                                            format!(
                                                "{} ({retention_peak_cnt})",
                                                inspector::pill_retention_peaks(locale)
                                            ),
                                            false,
                                            rt,
                                        ))
                                    })
                                    .when(
                                        retention_peak_cnt == 0
                                            && (forensics_not_loaded || forensics_loading),
                                        |el| {
                                            el.child(
                                                Button::new("prompt-quick-load-forensics")
                                                    .outline()
                                                    .xsmall()
                                                    .loading(forensics_loading)
                                                    .icon(IconName::Flame)
                                                    .label(inspector::btn_quick_load_retention(
                                                        locale,
                                                    ))
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.fetch_forensics_for_selected(
                                                                    false, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                            )
                                        },
                                    )
                                    .when(has_pacing, |el| {
                                        el.child(Self::render_evidence_chip(
                                            None,
                                            Some(pal.cyan),
                                            inspector::pill_pacing_ref(locale),
                                            false,
                                            rt,
                                        ))
                                    })
                                    .when(has_sponsor, |el| {
                                        el.child(Self::render_evidence_chip(
                                            None,
                                            Some(pal.streak_bg),
                                            "SponsorBlock",
                                            false,
                                            rt,
                                        ))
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
                                            .child(inspector::transcript_context_label(locale)),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                Button::new("btn-prompt-budget-full")
                                                    .xsmall()
                                                    .when(
                                                        budget == TranscriptBudget::Full,
                                                        Button::primary,
                                                    )
                                                    .when(
                                                        budget != TranscriptBudget::Full,
                                                        Button::outline,
                                                    )
                                                    .label(TranscriptBudget::Full.label(locale))
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.set_transcript_budget(
                                                                TranscriptBudget::Full,
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("btn-prompt-budget-compact")
                                                    .xsmall()
                                                    .when(
                                                        budget == TranscriptBudget::Compact12k,
                                                        Button::primary,
                                                    )
                                                    .when(
                                                        budget != TranscriptBudget::Compact12k,
                                                        Button::outline,
                                                    )
                                                    .label(
                                                        TranscriptBudget::Compact12k.label(locale),
                                                    )
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.set_transcript_budget(
                                                                TranscriptBudget::Compact12k,
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                // 4. Primary CTA: Write to System Clipboard + Push Notification (§6.10)
                                Button::new("btn-copy-forensic-prompt")
                                    .primary()
                                    .w_full()
                                    .h(rt.sp(PRIMARY_CTA_HEIGHT))
                                    .icon(IconName::Copy)
                                    .label(inspector::action_copy_prompt(locale))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let prompt_markdown =
                                            this.build_current_forensic_prompt(cx);
                                        let active_loc = cx.global::<GlobalStore>().read(cx).locale;
                                        let toast_msg = inspector::toast_prompt_copied(active_loc);
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            prompt_markdown,
                                        ));
                                        window.push_notification(
                                            (NotificationType::Success, toast_msg),
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                // 4b. Tool-Agnostic Source Dossier & StoryBlueprint 1-Click Copy / Export Strip (0 Extra Quota)
                                v_flex()
                                    .id("inspector-source-dossier-strip")
                                    .test_support()
                                    .w_full()
                                    .gap_2()
                                    .p_3()
                                    .rounded(rt.r_box(8.0))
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
                                                    .gap_1p5()
                                                    .text_size(rt.fs(11.0))
                                                    .font_bold()
                                                    .text_color(pal.text_sec)
                                                    .child(
                                                        Icon::new(IconName::Database)
                                                            .size(px(12.0)),
                                                    )
                                                    .child(inspector::dossier_blueprint_box_title(
                                                        locale,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(9.8))
                                                    .text_color(pal.text_muted)
                                                    .child(inspector::zero_extra_quota(locale)),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                Button::new("btn-prompt-copy-blueprint")
                                                    .outline()
                                                    .xsmall()
                                                    .icon(IconName::BookOpen)
                                                    .label(inspector::btn_copy_story_blueprint(
                                                        locale,
                                                    ))
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .copy_selected_story_blueprint(
                                                                        cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("btn-insp-dossier-copy-md")
                                                    .outline()
                                                    .xsmall()
                                                    .icon(IconName::Copy)
                                                    .label(inspector::btn_copy_md(locale))
                                                    .tooltip(inspector::tooltip_dossier_copy_md(
                                                        locale,
                                                    ))
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.copy_selected_source_dossier(
                                                                    false, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("btn-insp-dossier-copy-json")
                                                    .outline()
                                                    .xsmall()
                                                    .icon(IconName::Code)
                                                    .label(inspector::btn_copy_json(locale))
                                                    .tooltip(inspector::tooltip_dossier_copy_json(
                                                        locale,
                                                    ))
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.copy_selected_source_dossier(
                                                                    true, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("btn-insp-dossier-export-md")
                                                    .outline()
                                                    .xsmall()
                                                    .icon(IconName::Download)
                                                    .label(inspector::btn_export_md(locale))
                                                    .tooltip(inspector::tooltip_dossier_export_md(
                                                        locale,
                                                    ))
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .export_selected_source_dossier(
                                                                        false, cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("btn-insp-dossier-export-json")
                                                    .outline()
                                                    .xsmall()
                                                    .icon(IconName::FileText)
                                                    .label(inspector::btn_export_json(locale))
                                                    .tooltip(
                                                        inspector::tooltip_dossier_export_json(
                                                            locale,
                                                        ),
                                                    )
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .export_selected_source_dossier(
                                                                        true, cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        // 5. Right Column: Live Structured Markdown Preview Box
                        v_flex()
                            .id("inspector-prompt-preview-box")
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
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
                                            .text_size(rt.fs(11.4))
                                            .font_bold()
                                            .text_color(pal.text_sec)
                                            .child(inspector::prompt_preview_header(locale)),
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
                                    .min_h(px(420.0))
                                    .bg(pal.bg_app)
                                    .font_family(mono_font)
                                    .text_size(rt.fs(11.3)),
                            ),
                    ),
            )
    }
}
