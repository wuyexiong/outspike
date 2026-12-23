use crate::components::DialogErrorBanner;
use crate::states::GlobalStore;
use crate::theme::{
    FORM_CONTROL_HEIGHT, OutspikePalette, control_radius, fixed_height_input, pill_radius,
    scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Sizable as _, StyledExt as _, WindowExt as _,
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
    App, AppContext as _, Context, ElementId, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription,
    TestSupportExt as _, Window, div, px,
};
use outspike_core::{i18n::Locale, models::WatchedChannel, scoring::format_compact_views};
use std::cell::Cell;

use super::{deduplicate_channel_list, suggested_curated_groups};

/// Re-entrant-safe (`BC-07`) form entity mounted inside [`open_watchlist_batch_assign_dialog`].
pub struct WatchlistBatchAssignFormView {
    locale: Locale,
    channels: Vec<WatchedChannel>,
    source_video_count: usize,
    group_input: Entity<InputState>,
    validation_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl WatchlistBatchAssignFormView {
    fn new(
        locale: Locale,
        channels: Vec<WatchedChannel>,
        source_video_count: usize,
        group_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sub = cx.subscribe_in(&group_input, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) && this.validation_error.is_some() {
                this.validation_error = None;
                cx.notify();
            }
        });
        Self {
            locale,
            channels,
            source_video_count,
            group_input,
            validation_error: None,
            _subscriptions: vec![sub],
        }
    }

    pub const fn group_input_state(&self) -> &Entity<InputState> {
        &self.group_input
    }

    pub const fn deduplicated_channel_count(&self) -> usize {
        self.channels.len()
    }

    pub fn target_channels(&self) -> &[WatchedChannel] {
        &self.channels
    }

    pub fn current_group_value(&self, cx: &App) -> String {
        self.group_input.read(cx).value().trim().to_owned()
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

    pub fn set_validation_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.validation_error = Some(msg.into());
        cx.notify();
    }
}

impl Render for WatchlistBatchAssignFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let locale = self.locale;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);

        let (existing_groups, existing_channel_groups) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let (groups, _) = store.watchlist_groups_summary();
            let ch_groups: Vec<Option<String>> = self
                .channels
                .iter()
                .map(|target| {
                    store
                        .watched_channels
                        .iter()
                        .find(|w| {
                            w.matches_id_or_handle(&target.channel_id, &target.channel_handle)
                        })
                        .map(|w| w.normalized_group().to_owned())
                })
                .collect();
            (groups, ch_groups)
        };

        let suggested_groups = suggested_curated_groups(&existing_groups);

        let ch_cnt = self.channels.len();
        let src_cnt = self.source_video_count.max(ch_cnt);
        let header_summary: SharedString = match (locale, src_cnt > ch_cnt) {
            (Locale::En, true) => format!(
                "{ch_cnt} unique channel(s) (auto-deduplicated from {src_cnt} selected videos)"
            )
            .into(),
            (Locale::En, false) => format!("{ch_cnt} channel(s) ready to add / group").into(),
            (Locale::ZhCn, true) => {
                format!("已自动去重为 {ch_cnt} 个独立频道（来自所选 {src_cnt} 条视频）").into()
            }
            (Locale::ZhCn, false) => format!("待加入 / 归组的 {ch_cnt} 个目标频道").into(),
        };

        v_flex()
            .id("watchlist-batch-assign-form")
            .test_support()
            .w_full()
            .gap_3()
            .child(
                v_flex()
                    .id("wl-assign-channels-preview")
                    .test_support()
                    .w_full()
                    .gap_1p5()
                    .p_2p5()
                    .rounded(r_ctrl)
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        div()
                            .text_size(scaled_f32(11.2, cx))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(header_summary),
                    )
                    .child(h_flex().w_full().flex_wrap().gap_1p5().children(
                        self.channels.iter().enumerate().map(|(ix, ch)| {
                            let existing_grp =
                                existing_channel_groups.get(ix).cloned().flatten();
                            let chip_meta = match existing_grp.as_deref() {
                                Some("") => {
                                    locale.pick("Tracked · Ungrouped", "已关注 · 未分组").to_owned()
                                }
                                Some(g) => format!(
                                    "{} · {g}",
                                    locale.pick("Tracked", "已关注")
                                ),
                                None if ch.subs > 0 => format!(
                                    "{} {}",
                                    format_compact_views(ch.subs),
                                    locale.strings().metric_subs
                                ),
                                None => ch.channel_handle.clone(),
                            };
                            h_flex()
                                .id(ElementId::Name(
                                    format!("wl-assign-chip-{}", ch.channel_id).into(),
                                ))
                                .test_support()
                                .items_center()
                                .gap_1()
                                .px(px(7.5))
                                .py(px(3.0))
                                .rounded(r_pill)
                                .bg(pal.bg_card)
                                .border_1()
                                .border_color(pal.border)
                                .text_size(scaled_f32(11.0, cx))
                                .child(
                                    div()
                                        .font_bold()
                                        .text_color(pal.text)
                                        .child(ch.channel_title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(scaled_f32(10.2, cx))
                                        .text_color(pal.accent)
                                        .child(format!("[{chip_meta}]")),
                                )
                        }),
                    )),
            )
            .child(
                Form::new().gap_2().child(
                    Field::new()
                        .label(locale.pick(
                            "Target Watchlist Group (choose existing or type new; blank = Ungrouped)",
                            "目标观察分组（选择已有分组或输入新分组名；留空归入「未分组」）",
                        ))
                        .child(fixed_height_input(
                            Input::new(&self.group_input)
                                .id("wl-assign-group-input")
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
                            .text_size(scaled_f32(10.8, cx))
                            .text_color(pal.text_muted)
                            .child(locale.pick("Existing Groups:", "已有分组：")),
                    )
                    .child(
                        Button::new("wl-assign-pick-ungrouped")
                            .xsmall()
                            .outline()
                            .label(locale.pick("Ungrouped", "未分组"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_group_input_text(String::new(), window, cx);
                            })),
                    )
                    .children(
                        existing_groups
                            .iter()
                            .enumerate()
                            .map(|(idx, (name, cnt))| {
                                let pick = name.clone();
                                Button::new(SharedString::from(format!(
                                    "wl-assign-pick-{idx}"
                                )))
                                .xsmall()
                                .outline()
                                .label(format!("{name} ({cnt})"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_group_input_text(pick.clone(), window, cx);
                                }))
                            }),
                    ),
            )
            .when(!suggested_groups.is_empty(), |el| {
                el.child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .text_size(scaled_f32(10.8, cx))
                                .text_color(pal.text_muted)
                                .child(locale.pick("Suggested:", "推荐分组：")),
                        )
                        .children(suggested_groups.into_iter().enumerate().map(|(idx, sug)| {
                            let pick = sug.to_owned();
                            Button::new(SharedString::from(format!(
                                "wl-assign-suggest-{idx}"
                            )))
                            .xsmall()
                            .ghost()
                            .label(sug)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_group_input_text(pick.clone(), window, cx);
                            }))
                        })),
                )
            })
            .when_some(self.validation_error.clone(), |el, err_msg| {
                el.child(DialogErrorBanner::new(err_msg).id("wl-assign-error-banner"))
            })
    }
}

/// Opens the `BC-07` re-entrant-safe Batch Add / Assign Watchlist Group dialog from either
/// a center `OutlierCard` action button or the multi-select `compare-action-bar`.
pub fn open_watchlist_batch_assign_dialog(
    raw_channels: &[WatchedChannel],
    source_video_count: usize,
    window: &mut Window,
    cx: &mut App,
) -> Entity<WatchlistBatchAssignFormView> {
    let deduped = deduplicate_channel_list(raw_channels);
    let (locale, initial_group) = {
        let store = cx.global::<GlobalStore>().read(cx);
        let active_filter_grp = store
            .watchlist_group_filter
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(ToOwned::to_owned);
        let existing_shared_grp = if deduped.len() == 1 {
            store
                .watched_channels
                .iter()
                .find(|w| {
                    w.matches_id_or_handle(&deduped[0].channel_id, &deduped[0].channel_handle)
                })
                .map(|w| w.normalized_group().to_owned())
                .filter(|g| !g.is_empty())
        } else {
            None
        };
        (
            store.locale,
            active_filter_grp
                .or(existing_shared_grp)
                .unwrap_or_default(),
        )
    };

    let group_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(initial_group)
            .placeholder(locale.pick(
                "e.g. AI & Agents, Indie App & SaaS (blank = Ungrouped)",
                "例如：AI & Agents、独立 App（留空归入未分组）",
            ))
            .clean_on_escape()
    });

    let form_view = cx.new(|cx| {
        WatchlistBatchAssignFormView::new(
            locale,
            deduped,
            source_video_count,
            group_input.clone(),
            window,
            cx,
        )
    });

    let focus_done = Cell::new(false);
    let form_for_body = form_view.clone();
    let form_for_submit = form_view.clone();
    let s = locale.strings();
    let title_str = locale.pick("Add Channels to Watchlist Group", "加入观察列表并分配分组");

    window.open_dialog(cx, move |dialog, window, cx| {
        if !focus_done.replace(true) {
            group_input.focus_handle(cx).focus(window, cx);
        }
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let submit_form = form_for_submit.clone();

        dialog
            .title(title_str)
            .width(px(560.0))
            .child(form_for_body.clone())
            .footer(
                DialogFooter::new()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("wl-assign-cancel")
                            .outline()
                            .h(ctrl_h)
                            .label(s.action_cancel)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("wl-assign-submit")
                            .primary()
                            .h(ctrl_h)
                            .icon(IconName::UserCheck)
                            .label(locale.pick("Save to Watchlist", "确认加入观察分组"))
                            .on_click(move |_, window, cx| {
                                let (targets, group_val) = {
                                    let form = submit_form.read(cx);
                                    (
                                        form.target_channels().to_vec(),
                                        form.current_group_value(cx),
                                    )
                                };
                                let res = GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.batch_assign_channels_to_watchlist_group(
                                        &targets, &group_val, cx,
                                    )
                                });
                                match res {
                                    Ok(_) => {
                                        window.close_dialog(cx);
                                    }
                                    Err(err_msg) => {
                                        submit_form.update(cx, |form, cx| {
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
