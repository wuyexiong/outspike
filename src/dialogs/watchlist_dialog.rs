use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, control_radius,
    fixed_height_input, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _,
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
    ParentElement as _, PathPromptOptions, Render, SharedString, Styled as _, Subscription, Window,
    div, px,
};
use outspike_core::i18n::Locale;
use outspike_storage::watchlist_io::parse_watchlist_import_text;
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
        let r_pill = pill_radius(4.0, cx);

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
                            .child(
                                locale.pick("1. Select Tracked Channel", "1. 选择要分组的追踪频道"),
                            ),
                    )
                    .child(h_flex().w_full().flex_wrap().gap_1p5().children(
                        watched_channels.iter().enumerate().map(|(idx, ch)| {
                            let is_sel = active_cid.as_deref() == Some(ch.channel_id.as_str());
                            let cid = ch.channel_id.clone();
                            let grp = ch.group_name.clone();
                            let label = if grp.trim().is_empty() {
                                ch.channel_title.clone()
                            } else {
                                format!("{} [{}]", ch.channel_title, grp.trim())
                            };
                            Button::new(SharedString::from(format!("wl-grp-ch-{idx}")))
                                .xsmall()
                                .when(is_sel, Button::primary)
                                .when(!is_sel, Button::outline)
                                .label(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_channel(cid.clone(), &grp, window, cx);
                                }))
                        }),
                    )),
            )
            .child(
                Form::new().gap_2().child(
                    Field::new()
                        .label(locale.pick(
                            "Group Name (leave blank for Ungrouped)",
                            "频道分组名称（留空则移入「未分组」）",
                        ))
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
                            .child(locale.pick("Quick Pick:", "快速选择：")),
                    )
                    .child(
                        Button::new("wl-grp-clear")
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
                                let pick_name = name.clone();
                                Button::new(SharedString::from(format!("wl-grp-pick-{idx}")))
                                    .xsmall()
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
                                .child(locale.pick(
                                    "2. Rename Existing Group (Batch Update)",
                                    "2. 批量重命名已有分组",
                                )),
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
                                        .xsmall()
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
                                        .label(locale.pick("Rename Group", "重命名分组"))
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
            .placeholder(locale.pick(
                "e.g. AI & Dev, Indie Apps, Business",
                "例如：AI 与开发、独立 App、商业拆解",
            ))
            .clean_on_escape()
    });
    let rename_initial = initial_rename_src.clone().unwrap_or_default();
    let rename_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(rename_initial)
            .placeholder(locale.pick("New group name...", "输入新分组名称..."))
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
    let s = locale.strings();
    let title_str = locale.pick("Manage Watchlist Groups", "编辑频道分组");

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
                            .label(s.action_cancel)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("wl-grp-save")
                            .primary()
                            .h(ctrl_h)
                            .icon(IconName::Check)
                            .label(locale.pick("Save Group", "保存分组"))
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

/// Re-entrant-safe (`BC-07`) form entity mounted inside [`open_watchlist_import_dialog`].
pub struct WatchlistImportFormView {
    locale: Locale,
    group_input: Entity<InputState>,
    payload_input: Entity<TextareaState>,
    parsed_count: usize,
    skipped_count: usize,
    validation_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl WatchlistImportFormView {
    fn new(
        locale: Locale,
        group_input: Entity<InputState>,
        payload_input: Entity<TextareaState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subs = Vec::with_capacity(2);
        subs.push(
            cx.subscribe_in(&group_input, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.refresh_live_preview(cx);
                }
            }),
        );
        subs.push(
            cx.subscribe_in(&payload_input, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.refresh_live_preview(cx);
                }
            }),
        );

        Self {
            locale,
            group_input,
            payload_input,
            parsed_count: 0,
            skipped_count: 0,
            validation_error: None,
            _subscriptions: subs,
        }
    }

    pub const fn group_input_state(&self) -> &Entity<InputState> {
        &self.group_input
    }

    pub const fn payload_input_state(&self) -> &Entity<TextareaState> {
        &self.payload_input
    }

    pub const fn parsed_count(&self) -> usize {
        self.parsed_count
    }

    pub fn refresh_live_preview(&mut self, cx: &mut Context<Self>) {
        let raw = self.payload_input.read(cx).value();
        let grp = self.group_input.read(cx).value();
        if raw.trim().is_empty() {
            self.parsed_count = 0;
            self.skipped_count = 0;
            self.validation_error = None;
            cx.notify();
            return;
        }
        match parse_watchlist_import_text(raw.as_ref(), grp.as_ref()) {
            Ok(report) => {
                self.parsed_count = report.entries.len();
                self.skipped_count = report.skipped_lines.len();
                self.validation_error = None;
            }
            Err(err) => {
                self.parsed_count = 0;
                self.skipped_count = 0;
                self.validation_error = Some(err.to_string().into());
            }
        }
        cx.notify();
    }

    pub fn set_validation_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.validation_error = Some(msg.into());
        cx.notify();
    }

    pub fn current_payload(&self, cx: &App) -> (String, String) {
        (
            self.payload_input.read(cx).value().to_string(),
            self.group_input.read(cx).value().trim().to_owned(),
        )
    }

    fn pick_import_file(&self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.locale;
        let prompt: SharedString = locale
            .pick(
                "Select Watchlist Channel Manifest (.txt / .json)",
                "选择频道清单文件（.txt / .json）",
            )
            .into();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(chosen) = paths.into_iter().next() else {
                return;
            };
            let content = std::fs::read_to_string(&chosen);
            let _ = this.update_in(cx, |view, window, cx| match content {
                Ok(text) => {
                    view.payload_input.update(cx, |inp, cx| {
                        inp.set_value(text, window, cx);
                    });
                    view.refresh_live_preview(cx);
                }
                Err(err) => {
                    view.set_validation_error(format!("Failed to read file: {err}"), cx);
                }
            });
        })
        .detach();
    }
}

impl Render for WatchlistImportFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let locale = self.locale;
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let btn_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);

        let (watched_count, existing_groups) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let (groups, _) = store.watchlist_groups_summary();
            (store.watched_channels.len(), groups)
        };

        let preview_text: SharedString = if self.parsed_count > 0 {
            match (locale, self.skipped_count > 0) {
                (Locale::En, false) => {
                    format!("Detected {} channels ready to import", self.parsed_count).into()
                }
                (Locale::En, true) => format!(
                    "Detected {} channels ({} unrecognized lines skipped)",
                    self.parsed_count, self.skipped_count
                )
                .into(),
                (Locale::ZhCn, false) => {
                    format!("已识别 {} 个有效频道，可直接导入", self.parsed_count).into()
                }
                (Locale::ZhCn, true) => format!(
                    "已识别 {} 个有效频道（自动跳过 {} 行无效文本）",
                    self.parsed_count, self.skipped_count
                )
                .into(),
            }
        } else {
            locale
                .pick(
                    "Paste @handles, youtube.com/channel/UC... URLs (one per line), [Group] sections, or exported JSON.",
                    "支持每行一条 @handle、youtube.com/channel/UC... 链接、[分组名] 段落或导出的 JSON 清单。",
                )
                .into()
        };

        v_flex()
            .id("watchlist-import-form")
            .w_full()
            .gap_3()
            .child(
                Form::new()
                    .gap_2p5()
                    .child(
                        Field::new()
                            .label(locale.pick(
                                "Default Target Group (optional)",
                                "默认归入分组（可选，未显式声明分组时生效）",
                            ))
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap_1p5()
                                    .child(fixed_height_input(
                                        Input::new(&self.group_input)
                                            .id("wl-imp-group")
                                            .cleanable(true),
                                        ctrl_h,
                                    ))
                                    .when(!existing_groups.is_empty(), |box_el| {
                                        box_el.child(h_flex().w_full().flex_wrap().gap_1p5().children(
                                            existing_groups.iter().enumerate().map(
                                                |(idx, (name, cnt))| {
                                                    let pick = name.clone();
                                                    Button::new(SharedString::from(format!(
                                                        "wl-imp-grp-pick-{idx}"
                                                    )))
                                                    .xsmall()
                                                    .outline()
                                                    .label(format!("{name} ({cnt})"))
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.group_input.update(
                                                                cx,
                                                                |inp, cx| {
                                                                    inp.set_value(
                                                                        pick.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                            this.refresh_live_preview(cx);
                                                        },
                                                    ))
                                                },
                                            ),
                                        ))
                                    }),
                            ),
                    )
                    .child(
                        Field::new()
                            .label(locale.pick(
                                "Channel Manifest (TXT / JSON)",
                                "频道清单内容（TXT / JSON）",
                            ))
                            .required(true)
                            .child(Textarea::new(&self.payload_input).w_full().h(px(156.0))),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        Button::new("wl-imp-load-file")
                            .outline()
                            .h(btn_h)
                            .icon(IconName::FolderOpen)
                            .label(locale.pick("Load .txt / .json", "导入本地文件"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick_import_file(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("wl-imp-preview-badge")
                            .text_size(scaled_f32(11.0, cx))
                            .text_color(if self.parsed_count > 0 {
                                pal.accent
                            } else {
                                pal.text_muted
                            })
                            .child(preview_text),
                    ),
            )
            .when(watched_count > 0, |el| {
                el.child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(r_ctrl)
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .child(
                            div()
                                .text_size(scaled_f32(11.2, cx))
                                .text_color(pal.text_sec)
                                .child(match locale {
                                    Locale::En => format!(
                                        "Export current Watchlist ({watched_count} channels) to Downloads"
                                    ),
                                    Locale::ZhCn => format!(
                                        "导出当前追踪频道库（共 {watched_count} 个）至下载目录"
                                    ),
                                }),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    Button::new("wl-imp-export-txt")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::FileText)
                                        .label(locale.pick("Export TXT", "导出 TXT"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.export_watchlist_channels("txt", false, cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("wl-imp-export-json")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Code)
                                        .label(locale.pick("Export JSON", "导出 JSON"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.export_watchlist_channels("json", false, cx);
                                            });
                                        }),
                                ),
                        ),
                )
            })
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

/// Opens the Watchlist Batch Import & Export modal (`BC-07` re-entrant-safe).
pub fn open_watchlist_import_dialog(
    default_group: String,
    window: &mut Window,
    cx: &mut App,
) -> Entity<WatchlistImportFormView> {
    let locale = cx.global::<GlobalStore>().read(cx).locale;

    let group_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(default_group)
            .placeholder(locale.pick("e.g. AI & Dev (optional)", "例如：AI & Dev（可留空）"))
            .clean_on_escape()
    });
    let payload_input = cx.new(|cx| {
        TextareaState::new(window, cx).placeholder(locale.pick(
            "[AI & Dev]\n@fireship\nhttps://www.youtube.com/channel/UCxxxxxxxxxxxxxxxxxxxxxx",
            "[AI 与开发]\n@fireship\nhttps://www.youtube.com/channel/UCxxxxxxxxxxxxxxxxxxxxxx",
        ))
    });

    let form_view = cx.new(|cx| {
        WatchlistImportFormView::new(locale, group_input, payload_input.clone(), window, cx)
    });

    let focus_done = Cell::new(false);
    let form_for_body = form_view.clone();
    let form_for_submit = form_view.clone();
    let s = locale.strings();
    let title_str = locale.pick("Batch Import / Export Watchlist", "批量导入 / 导出频道清单");

    window.open_dialog(cx, move |dialog, window, cx| {
        if !focus_done.replace(true) {
            payload_input.focus_handle(cx).focus(window, cx);
        }
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let submit_form = form_for_submit.clone();

        dialog
            .title(title_str)
            .width(px(600.0))
            .child(form_for_body.clone())
            .footer(
                DialogFooter::new()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("wl-imp-cancel")
                            .outline()
                            .h(ctrl_h)
                            .label(s.action_cancel)
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("wl-imp-submit")
                            .primary()
                            .h(ctrl_h)
                            .icon(IconName::Check)
                            .label(locale.pick("Import Channels", "确认批量导入"))
                            .on_click(move |_, window, cx| {
                                let (raw_text, default_grp) =
                                    submit_form.read(cx).current_payload(cx);
                                let res = GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.import_watchlist_from_text(&raw_text, &default_grp, cx)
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
