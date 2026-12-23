use super::InspectorView;
use super::render_shell::{InspectorRenderTheme, InspectorVideoSnapshot};
use crate::states::GlobalStore;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _, button::Button, h_flex,
    notification::NotificationType, v_flex,
};
use gpui_kit::{
    ClipboardItem, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    briefing::{
        InspectDataSources, StoryBlueprint, build_story_blueprint, build_video_inspect_report,
    },
    i18n::tr::inspector,
    scoring::format_duration,
};

/// Capability #5: Pure helper building an exact-second YouTube watch URL (`?t={sec}s`).
#[must_use]
pub fn youtube_url_at_seconds(video_id: &str, sec: u32) -> String {
    format!(
        "https://www.youtube.com/watch?v={}&t={sec}s",
        video_id.trim()
    )
}

impl InspectorView {
    pub(super) fn assemble_live_story_blueprint(
        snap: &InspectorVideoSnapshot<'_>,
        rt: &InspectorRenderTheme<'_>,
        cx: &Context<Self>,
    ) -> StoryBlueprint {
        let study_note = cx
            .global::<GlobalStore>()
            .read(cx)
            .study_note_for(&snap.video.video_id)
            .cloned();
        let report = build_video_inspect_report(
            snap.video.clone(),
            snap.materials,
            snap.forensics,
            study_note,
            InspectDataSources::default(),
            0,
        );
        build_story_blueprint(&report, rt.locale)
    }

    /// Capability #2a: Left-column `StoryBlueprint` multi-act narrative arc inside Tab 3 (`316px`).
    /// Fuses official chapters (or auto-derived retention/arc acts on unchaptered uploads) with
    /// psychological `ActIntentKind`, duration share `%`, `Most Replayed` peak intensity, and
    /// recommended `VisualCarrierKind`s. Clicking any act locates the corresponding transcript window.
    pub(super) fn render_story_blueprint_sidebar(
        snap: &InspectorVideoSnapshot<'_>,
        transcript_loaded: bool,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let blueprint = Self::assemble_live_story_blueprint(snap, rt, cx);
        let act_cnt = blueprint.acts.len();

        v_flex()
            .id("inspector-story-blueprint-box")
            .test_support()
            .w(px(316.0))
            .flex_shrink_0()
            .gap_2()
            .p_3()
            .rounded(rt.r_box(9.0))
            .bg(pal.bg_app)
            .border_1()
            .border_color(pal.border)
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
                            .min_w_0()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(11.0))
                            .font_bold()
                            .text_color(pal.cyan)
                            .child(Icon::new(IconName::BookOpen).size(px(12.5)))
                            .child(
                                div()
                                    .truncate()
                                    .child(inspector::story_blueprint_header(locale, act_cnt)),
                            ),
                    )
                    .child(
                        Button::new("btn-script-copy-blueprint")
                            .outline()
                            .xsmall()
                            .icon(IconName::Copy)
                            .label(inspector::btn_copy_blueprint_short(locale))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.copy_selected_story_blueprint(cx);
                                });
                            }),
                    ),
            )
            .children(blueprint.acts.into_iter().enumerate().map(|(ix, act)| {
                let start_ts = format_duration(act.start_sec);
                let dur_sec = act.end_sec.saturating_sub(act.start_sec).max(1);
                let dur_lbl = format_duration(dur_sec);
                let pct_lbl = format!("{:.0}% · {dur_lbl}", act.duration_budget_pct);
                let peak_pct = act.retention_peak_intensity_pct;
                let is_peak = peak_pct.is_some();

                let mut intent_line =
                    inspector::bp_act_intent_prefix(locale, act.intent_kind.label(locale));
                if let Some(pct) = peak_pct {
                    intent_line.push_str(&inspector::bp_act_peak_badge(locale, pct));
                }

                let carriers_joined: String = act
                    .visual_carriers
                    .iter()
                    .map(|c| c.label(locale))
                    .collect::<Vec<_>>()
                    .join(" + ");
                let carrier_line = inspector::bp_act_carrier_prefix(locale, carriers_joined);

                let jump_ts = start_ts.clone();
                let copy_fallback = format!("[{start_ts}] {} -- {intent_line}", act.label);

                v_flex()
                    .id(ElementId::Name(format!("blueprint-act-card-{ix}").into()))
                    .test_support()
                    .w_full()
                    .gap_1()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(rt.r_box(7.0))
                    .bg(pal.bg_card)
                    .border_1()
                    .border_color(if is_peak { pal.hot } else { pal.border })
                    .cursor_pointer()
                    .hover(|h| h.border_color(pal.accent))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if transcript_loaded {
                            this.jump_to_script_timestamp(&jump_ts, window, cx);
                        } else {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_fallback.clone()));
                            window.push_notification(
                                (
                                    NotificationType::Success,
                                    inspector::toast_chapter_ts_copied(locale),
                                ),
                                cx,
                            );
                        }
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(11.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_bold()
                                    .text_color(if is_peak { pal.hot } else { pal.cyan })
                                    .child(format!("[{start_ts}] {}", act.label)),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(rt.fs(10.4))
                                    .text_color(pal.text_muted)
                                    .child(pct_lbl),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(rt.fs(11.4))
                            .font_bold()
                            .text_color(if is_peak { pal.hot } else { pal.text })
                            .child(intent_line),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(rt.fs(10.5))
                            .text_color(pal.text_muted)
                            .child(carrier_line),
                    )
            }))
    }
}
