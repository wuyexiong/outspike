use crate::components::DialogErrorBanner;
use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, control_radius,
    fixed_height_input, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    h_flex,
    input::{Input, InputEvent, InputState},
    notification::NotificationType,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window, div, px,
};
use outspike_core::i18n::{
    Locale,
    tr::{common, watchlist},
};
use std::cell::Cell;

/// Re-entrant-safe (`BC-07`) form entity mounted inside [`open_watchlist_group_dialog`].
pub struct WatchlistGroupEditorFormView {
    locale: Locale,
    selected_channel_id: Option<String>,
    selected_rename_source: Option<String>,
    group_input: Entity<InputState>,
    rename_input: Entity<InputState>,
    validation_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl WatchlistGroupEditorFormView {
    fn new(
        locale: Locale,
        selected_channel_id: Option<String>,
        selected_rename_source: Option<String>,
        group_input: Entity<InputState>,
        rename_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subs = Vec::with_capacity(2);
        for inp in [&group_input, &rename_input] {
            subs.push(
                cx.subscribe_in(inp, window, |this, _, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::Change) && this.validation_error.is_some() {
                        this.validation_error = None;
                        cx.notify();
                    }
                }),
            );
        }

        Self {
            locale,
            selected_channel_id,
            selected_rename_source,
            group_input,
            rename_input,
            validation_error: None,
            _subscriptions: subs,
        }
    }

    pub const fn group_input_state(&self) -> &Entity<InputState> {
        &self.group_input
    }

    pub const fn rename_input_state(&self) -> &Entity<InputState> {
        &self.rename_input
    }

    pub fn selected_channel_id(&self) -> Option<&str> {
        self.selected_channel_id.as_deref()
    }

    pub fn select_channel(
        &mut self,
        channel_id: String,
        current_group: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_channel_id = Some(channel_id);
        self.validation_error = None;
        let val = current_group.trim().to_owned();
        self.group_input.update(cx, |inp, cx| {
            inp.set_value(val, window, cx);
        });
        cx.notify();
    }

    pub fn set_group_input_text(
        &mut self,
        group_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.validation_error = None;
        self.group_input.update(cx, |inp, cx| {
            inp.set_value(group_name, window, cx);
        });
        cx.notify();
    }

    pub fn select_rename_source(
        &mut self,
        group_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_rename_source = Some(group_name.clone());
        self.validation_error = None;
        self.rename_input.update(cx, |inp, cx| {
            inp.set_value(group_name, window, cx);
        });
        cx.notify();
    }

    pub fn set_validation_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.validation_error = Some(msg.into());
        cx.notify();
    }

    pub fn current_group_value(&self, cx: &App) -> String {
        self.group_input.read(cx).value().trim().to_owned()
    }
}

impl Render for WatchlistGroupEditorFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let locale = self.locale;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let pill_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);

        let (watched_channels, existing_groups) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let (groups, _) = store.watchlist_groups_summary();
            (store.watched_channels.clone(), groups)
        };

        let active_cid = self
            .selected_channel_id
            .clone()
            .or_else(|| watched_channels.first().map(|ch| ch.channel_id.clone()));
        let active_rename_src = self
            .selected_rename_source
            .clone()
            .or_else(|| existing_groups.first().map(|(name, _)| name.clone()));

        v_flex()
            .id("watchlist-group-editor-form")
            .w_full()
            .gap_3()
            .child(
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(scaled_f32(11.5, cx))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(watchlist::grp_step1_select_channel(locale)),
                    )
                    .child(
                        div()
                            .id("wl-grp-channel-scroll")
                            .test_support()
                            .w_full()
                            .max_h(scaled_px(px(168.0), cx))
                            .overflow_y_scroll()
                            .p_2()
                            .rounded(r_ctrl)
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .child(h_flex().w_full().flex_wrap().gap_1p5().children(
                                watched_channels.iter().enumerate().map(|(idx, ch)| {
                                    let is_sel =
                                        active_cid.as_deref() == Some(ch.channel_id.as_str());
                                    let cid = ch.channel_id.clone();
                                    let grp = ch.group_name.clone();
                                    let label = if grp.trim().is_empty() {
                                        ch.channel_title.clone()
                                    } else {
                                        format!("{} [{}]", ch.channel_title, grp.trim())
                                    };
                                    Button::new(SharedString::from(format!("wl-grp-ch-{idx}")))
                                        .h(pill_h)
                                        .px(px(9.0))
                                        .when(is_sel, Button::primary)
                                        .when(!is_sel, Button::outline)
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.select_channel(cid.clone(), &grp, window, cx);
                                        }))
                                }),
                            )),
                    ),
            )
            .child(
                Form::new().gap_2().child(
                    Field::new()
                        .label(watchlist::grp_field_group_name(locale))
                        .child(fixed_height_input(
                            Input::new(&self.group_input)
                                .id("wl-grp-input")
                                .cleanable(true),
                            ctrl_h,
                        )),
                ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(scaled_f32(11.0, cx))
                            .text_color(pal.text_muted)
                            .child(watchlist::grp_quick_pick(locale)),
                    )
                    .child(
                        Button::new("wl-grp-clear")
                            .h(pill_h)
                            .px(px(9.0))
                            .outline()
                            .label(watchlist::group_ungrouped(locale))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_group_input_text(String::new(), window, cx);
                            })),
                    )
                    .children(
                        existing_groups
                            .iter()
                            .enumerate()
                            .map(|(idx, (name, cnt))| {
                                let pick_name = name.clone();
                                Button::new(SharedString::from(format!("wl-grp-pick-{idx}")))
                                    .h(pill_h)
                                    .px(px(9.0))
                                    .outline()
                                    .label(format!("{name} ({cnt})"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_group_input_text(pick_name.clone(), window, cx);
                                    }))
                            }),
                    ),
            )
            .when(!existing_groups.is_empty(), |el| {
                let rename_src_for_apply = active_rename_src.clone();
                el.child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .p_3()
                        .rounded(r_ctrl)
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .child(
                            div()
                                .text_size(scaled_f32(11.5, cx))
                                .font_semibold()
                                .text_color(pal.text_sec)
                                .child(watchlist::grp_step2_rename_group(locale)),
                        )
                        .child(
                            h_flex().w_full().flex_wrap().gap_1p5().children(
                                existing_groups
                                    .iter()
                                    .enumerate()
                                    .map(|(idx, (name, cnt))| {
                                        let is_sel =
                                            active_rename_src.as_deref() == Some(name.as_str());
                                        let src = name.clone();
                                        Button::new(SharedString::from(format!(
                                            "wl-grp-rename-src-{idx}"
                                        )))
                                        .h(pill_h)
                                        .px(px(9.0))
                                        .when(is_sel, Button::primary)
                                        .when(!is_sel, Button::outline)
                                        .label(format!("{name} ({cnt})"))
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                this.select_rename_source(src.clone(), window, cx);
                                            }),
                                        )
                                    }),
                            ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(
                                    div().flex_1().child(fixed_height_input(
                                        Input::new(&self.rename_input)
                                            .id("wl-grp-rename-input")
                                            .cleanable(true),
                                        ctrl_h,
                                    )),
                                )
                                .child(
                                    Button::new("wl-grp-rename-apply")
                                        .outline()
                                        .h(pill_h)
                                        .icon(IconName::Pencil)
                                        .label(watchlist::grp_btn_rename(locale))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            let Some(old_grp) = rename_src_for_apply.clone() else {
                                                return;
                                            };
                                            let next_grp = this
                                                .rename_input
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_owned();
                                            let res =
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.rename_watchlist_group(
                                                        &old_grp, &next_grp, cx,
                                                    )
                                                });
                                            match res {
                                                Ok(_) => {
                                                    this.selected_rename_source =
                                                        if next_grp.is_empty() {
                                                            None
                                                        } else {
                                                            Some(next_grp.clone())
                                                        };
                                                    if this.current_group_value(cx) == old_grp {
                                                        this.set_group_input_text(
                                                            next_grp, window, cx,
                                                        );
                                                    }
                                                    cx.notify();
                                                }
                                                Err(err_msg) => {
                                                    this.set_validation_error(err_msg, cx);
                                                }
                                            }
                                        })),
                                ),
                        ),
                )
            })
            .when_some(self.validation_error.clone(), |el, err_msg| {
                el.child(DialogErrorBanner::new(err_msg))
            })
    }
}

/// Opens the Watchlist Channel Group Editor modal (`BC-07` re-entrant-safe).
pub fn open_watchlist_group_dialog(
    initial_channel_id: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<WatchlistGroupEditorFormView> {
    let (locale, selected_cid, initial_group, initial_rename_src) = {
        let store = cx.global::<GlobalStore>().read(cx);
        let chosen = initial_channel_id
            .and_then(|cid| store.watched_channels.iter().find(|c| c.channel_id == cid))
            .or_else(|| store.watched_channels.first());
        let (groups, _) = store.watchlist_groups_summary();
        (
            store.locale,
            chosen.map(|c| c.channel_id.clone()),
            chosen.map_or_default(|c| c.group_name.clone()),
            groups.first().map(|(name, _)| name.clone()),
        )
    };

    let group_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial_group)
            .placeholder(watchlist::grp_input_placeholder(locale))
            .clean_on_escape()
    });
    let rename_initial = initial_rename_src.clone().unwrap_or_default();
    let rename_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(rename_initial)
            .placeholder(watchlist::grp_rename_placeholder(locale))
            .clean_on_escape()
    });

    let form_view = cx.new(|cx| {
        WatchlistGroupEditorFormView::new(
            locale,
            selected_cid,
            initial_rename_src,
            group_input.clone(),
            rename_input,
            window,
            cx,
        )
    });

    let focus_done = Cell::new(false);
    let form_for_body = form_view.clone();
    let form_for_save = form_view.clone();
    let title_str = watchlist::grp_dialog_title(locale);

    window.open_dialog(cx, move |dialog, window, cx| {
        if !focus_done.replace(true) {
            group_input.focus_handle(cx).focus(window, cx);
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
                        Button::new("wl-grp-cancel")
                            .outline()
                            .h(ctrl_h)
                            .label(common::action_cancel(locale))
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("wl-grp-save")
                            .primary()
                            .h(ctrl_h)
                            .icon(IconName::Check)
                            .label(watchlist::grp_btn_save(locale))
                            .on_click(move |_, window, cx| {
                                let (target_cid, group_val) = {
                                    let form = save_form.read(cx);
                                    let fallback_cid = cx
                                        .global::<GlobalStore>()
                                        .read(cx)
                                        .watched_channels
                                        .first()
                                        .map(|c| c.channel_id.clone());
                                    (
                                        form.selected_channel_id()
                                            .map(ToOwned::to_owned)
                                            .or(fallback_cid),
                                        form.current_group_value(cx),
                                    )
                                };
                                let Some(cid) = target_cid else {
                                    window.close_dialog(cx);
                                    return;
                                };
                                let res = GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.update_watched_channel_group(&cid, &group_val, cx)
                                });
                                match res {
                                    Ok(()) => {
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
