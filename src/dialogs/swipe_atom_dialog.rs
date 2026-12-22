use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, control_radius,
    fixed_height_input, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    notification::NotificationType,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use outspike_core::{
    i18n::Locale,
    models::{SwipeAtom, SwipeAtomKind},
    scoring::format_duration,
};
use std::cell::Cell;

/// Re-entrant-safe (`BC-07`) form entity mounted inside [`open_swipe_atom_dialog`].
pub struct SwipeAtomEditorFormView {
    locale: Locale,
    base_atom: SwipeAtom,
    selected_kind: SwipeAtomKind,
    title_input: Entity<InputState>,
    body_input: Entity<TextareaState>,
    note_input: Entity<InputState>,
    tags_input: Entity<InputState>,
    validation_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl SwipeAtomEditorFormView {
    #[expect(
        clippy::too_many_arguments,
        reason = "BC-07 requires pre-creating all InputState and TextareaState entities outside open_dialog."
    )]
    fn new(
        locale: Locale,
        base_atom: SwipeAtom,
        title_input: Entity<InputState>,
        body_input: Entity<TextareaState>,
        note_input: Entity<InputState>,
        tags_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subs = Vec::with_capacity(4);
        for inp in [&title_input, &note_input, &tags_input] {
            subs.push(
                cx.subscribe_in(inp, window, |this, _, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::Change) && this.validation_error.is_some() {
                        this.validation_error = None;
                        cx.notify();
                    }
                }),
            );
        }
        subs.push(
            cx.subscribe_in(&body_input, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) && this.validation_error.is_some() {
                    this.validation_error = None;
                    cx.notify();
                }
            }),
        );

        let selected_kind = base_atom.atom_kind;
        Self {
            locale,
            base_atom,
            selected_kind,
            title_input,
            body_input,
            note_input,
            tags_input,
            validation_error: None,
            _subscriptions: subs,
        }
    }

    pub const fn title_input_state(&self) -> &Entity<InputState> {
        &self.title_input
    }

    pub const fn body_input_state(&self) -> &Entity<TextareaState> {
        &self.body_input
    }

    pub const fn note_input_state(&self) -> &Entity<InputState> {
        &self.note_input
    }

    pub const fn tags_input_state(&self) -> &Entity<InputState> {
        &self.tags_input
    }

    pub fn set_kind(&mut self, kind: SwipeAtomKind, cx: &mut Context<Self>) {
        if self.selected_kind != kind {
            self.selected_kind = kind;
            cx.notify();
        }
    }

    pub fn set_validation_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.validation_error = Some(msg.into());
        cx.notify();
    }

    pub fn build_atom(&self, cx: &App) -> SwipeAtom {
        let raw_tags = self.tags_input.read(cx).value();
        let tags: Vec<String> = raw_tags
            .split([',', '，', ';', '；'])
            .map(|t| t.trim().trim_start_matches('#').to_owned())
            .filter(|t| !t.is_empty())
            .collect();

        let mut next = self.base_atom.clone();
        next.atom_kind = self.selected_kind;
        self.title_input
            .read(cx)
            .value()
            .trim()
            .clone_into(&mut next.title_or_template);
        self.body_input
            .read(cx)
            .value()
            .trim()
            .clone_into(&mut next.content_body);
        self.note_input
            .read(cx)
            .value()
            .trim()
            .clone_into(&mut next.takeaway_note);
        next.tags = tags;
        next
    }
}

impl Render for SwipeAtomEditorFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let locale = self.locale;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let kind_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);

        let context_meta = self.base_atom.source_video_id.as_ref().map(|vid| {
            let mut parts = vec![format!("video:{vid}")];
            if let Some(ref ch) = self.base_atom.source_channel
                && !ch.trim().is_empty()
            {
                parts.push(ch.clone());
            }
            if let Some(mult) = self.base_atom.outlier_multiplier {
                parts.push(format!("{mult:.1}x"));
            }
            if let (Some(start), Some(end)) = (self.base_atom.start_sec, self.base_atom.end_sec) {
                parts.push(format!(
                    "{} - {}",
                    format_duration(start.max(0.0).floor() as u32),
                    format_duration(end.max(0.0).ceil() as u32)
                ));
            }
            parts.join(" · ")
        });

        let kind_buttons: [(SwipeAtomKind, &'static str); 4] = [
            (SwipeAtomKind::Hook, "swipe-dlg-kind-hook"),
            (SwipeAtomKind::TitleFormula, "swipe-dlg-kind-title"),
            (SwipeAtomKind::ThumbnailFrame, "swipe-dlg-kind-thumbnail"),
            (SwipeAtomKind::PeakClip, "swipe-dlg-kind-peak"),
        ];

        v_flex()
            .id("swipe-atom-editor-form")
            .w_full()
            .gap_3()
            .when_some(context_meta, |el, meta| {
                el.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_1p5()
                        .px(px(9.0))
                        .py(px(5.0))
                        .rounded(r_ctrl)
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .font_family(mono_font)
                        .text_size(scaled_f32(10.8, cx))
                        .text_color(pal.text_sec)
                        .child(
                            Icon::new(IconName::Video)
                                .size(px(12.0))
                                .text_color(pal.accent),
                        )
                        .child(div().truncate().child(meta)),
                )
            })
            .child(
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(scaled_f32(11.5, cx))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(locale.pick("Atom Type", "元件类型")),
                    )
                    .child(h_flex().w_full().flex_wrap().gap_1p5().children(
                        kind_buttons.into_iter().map(|(kind, btn_id)| {
                            let active = self.selected_kind == kind;
                            Button::new(btn_id)
                                .h(kind_h)
                                .px(px(9.0))
                                .when(active, Button::primary)
                                .when(!active, Button::outline)
                                .label(kind.label(locale))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_kind(kind, cx);
                                }))
                        }),
                    )),
            )
            .child(
                Form::new()
                    .gap_2p5()
                    .child(
                        Field::new()
                            .label(locale.pick("Headline / Formula Template", "标题 / 填空母版"))
                            .required(true)
                            .child(fixed_height_input(
                                Input::new(&self.title_input)
                                    .id("swipe-dlg-title")
                                    .cleanable(true),
                                ctrl_h,
                            )),
                    )
                    .child(
                        Field::new()
                            .label(
                                locale
                                    .pick("Excerpt / Structure Body", "原话摘录 / 视觉与结构正文"),
                            )
                            .child(Textarea::new(&self.body_input).w_full().h(px(108.0))),
                    )
                    .child(
                        Field::new()
                            .label(locale.pick("Personal Takeaway Note", "为什么好用（复盘要点）"))
                            .child(fixed_height_input(
                                Input::new(&self.note_input)
                                    .id("swipe-dlg-note")
                                    .cleanable(true),
                                ctrl_h,
                            )),
                    )
                    .child(
                        Field::new()
                            .label(locale.pick(
                                "Tags (comma-separated, e.g. contrast, saas, proof)",
                                "标签（逗号分隔，例如：反常识, 商业拆解, 数据冲击）",
                            ))
                            .child(fixed_height_input(
                                Input::new(&self.tags_input)
                                    .id("swipe-dlg-tags")
                                    .cleanable(true),
                                ctrl_h,
                            )),
                    ),
            )
            .when_some(self.validation_error.clone(), |el, err_msg| {
                el.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_1p5()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(r_pill)
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.hot)
                        .text_size(scaled_f32(11.4, cx))
                        .text_color(pal.hot)
                        .child(Icon::new(IconName::TriangleAlert).size(px(13.0)))
                        .child(err_msg),
                )
            })
    }
}

/// Opens the Atomic Swipe Library create/clip/edit modal (`BC-07` re-entrant-safe).
pub fn open_swipe_atom_dialog(
    prefill: SwipeAtom,
    is_edit: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SwipeAtomEditorFormView> {
    let locale = cx.global::<GlobalStore>().read(cx).locale;
    let initial_title = prefill.title_or_template.clone();
    let initial_body = prefill.content_body.clone();
    let initial_note = prefill.takeaway_note.clone();
    let initial_tags = prefill.tags.join(", ");

    let title_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial_title)
            .placeholder(locale.pick(
                "e.g. I Tested [N] Tools in [N] Days -- Here's the Brutal Truth",
                "例如：我用 [N] 天实测了 [工具]，结果完全出乎意料",
            ))
            .clean_on_escape()
    });
    let body_input = cx.new(|cx| {
        TextareaState::new(window, cx)
            .default_value(initial_body)
            .placeholder(locale.pick(
                "Spoken opening lines, thumbnail composition rules, or retention peak breakdown...",
                "粘贴开场原话、封面构图拆解、或高留存时间窗手法...",
            ))
    });
    let note_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial_note)
            .placeholder(locale.pick(
                "Why it worked & how to adapt it to my next video...",
                "它为什么奏效、下期我打算怎么借壳改编...",
            ))
            .clean_on_escape()
    });
    let tags_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial_tags)
            .placeholder(locale.pick("hook, data-proof, contrast", "开头钩子, 数据实证, 反常识"))
            .clean_on_escape()
    });

    let form_view = cx.new(|cx| {
        SwipeAtomEditorFormView::new(
            locale,
            prefill,
            title_input.clone(),
            body_input,
            note_input,
            tags_input,
            window,
            cx,
        )
    });

    let focus_done = Cell::new(false);
    let form_for_body = form_view.clone();
    let form_for_save = form_view.clone();
    let s = locale.strings();
    let title_str = if is_edit {
        locale.pick("Edit Swipe Atom", "编辑爆款元件")
    } else {
        locale.pick("Clip to Atomic Swipe Library", "剪藏到原子级爆款元件库")
    };

    window.open_dialog(cx, move |dialog, window, cx| {
        if !focus_done.replace(true) {
            title_input.focus_handle(cx).focus(window, cx);
        }
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let save_form = form_for_save.clone();

        dialog
            .title(title_str)
            .width(px(560.0))
            .child(form_for_body.clone())
            .footer(
                DialogFooter::new()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("swipe-dlg-cancel")
                            .outline()
                            .h(ctrl_h)
                            .label(s.action_cancel)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("swipe-dlg-save")
                            .primary()
                            .h(ctrl_h)
                            .icon(IconName::Check)
                            .label(locale.pick("Save Atom", "保存元件"))
                            .on_click(move |_, window, cx| {
                                let built = save_form.read(cx).build_atom(cx);
                                let res = GlobalStore::get(cx)
                                    .update(cx, |store, cx| store.save_swipe_atom(built, true, cx));
                                match res {
                                    Ok(_) => {
                                        window.close_dialog(cx);
                                    }
                                    Err(err_msg) => {
                                        save_form.update(cx, |form, cx| {
                                            form.set_validation_error(err_msg.clone(), cx);
                                        });
                                        window.push_notification(
                                            (NotificationType::Warning, err_msg),
                                            cx,
                                        );
                                    }
                                }
                            }),
                    ),
            )
    });

    form_view
}
