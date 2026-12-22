use crate::assets::parse_pack_icon;
use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, control_radius,
    fixed_height_input, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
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
    App, AppContext as _, Context, ElementId, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, PathPromptOptions, Render, SharedString, Styled as _,
    Subscription, TestSupportExt as _, Window, div, px,
};
use outspike_core::{
    i18n::Locale,
    models::{VideoOutlier, WatchedChannel},
    scoring::format_compact_views,
    watchlist::{
        builtin_curated_seed_groups, curated_seed_group_names, select_curated_seed_channels,
        total_curated_seed_channel_count,
    },
};
use outspike_storage::watchlist_io::{
    parse_watchlist_import_text, serialize_curated_seed_groups_txt,
};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::Arc;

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
    selected_seed_groups: BTreeSet<String>,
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
            selected_seed_groups: BTreeSet::new(),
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

    pub fn selected_seed_group_ids(&self) -> Vec<String> {
        builtin_curated_seed_groups()
            .iter()
            .filter(|g| self.selected_seed_groups.contains(g.id))
            .map(|g| g.id.to_owned())
            .collect()
    }

    pub fn selected_seed_channel_count(&self) -> usize {
        let ids = self.selected_seed_group_ids();
        select_curated_seed_channels(&ids).len()
    }

    pub fn toggle_seed_group(&mut self, group_id: &str, cx: &mut Context<Self>) {
        if !self.selected_seed_groups.remove(group_id) {
            self.selected_seed_groups.insert(group_id.to_owned());
        }
        if self.validation_error.is_some() {
            self.validation_error = None;
        }
        cx.notify();
    }

    pub fn select_all_seed_groups(&mut self, cx: &mut Context<Self>) {
        self.selected_seed_groups = builtin_curated_seed_groups()
            .iter()
            .map(|g| g.id.to_owned())
            .collect();
        self.validation_error = None;
        cx.notify();
    }

    pub fn clear_seed_groups(&mut self, cx: &mut Context<Self>) {
        if !self.selected_seed_groups.is_empty() {
            self.selected_seed_groups.clear();
            cx.notify();
        }
    }

    pub fn load_selected_seeds_into_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.selected_seed_group_ids();
        if ids.is_empty() {
            return;
        }
        let manifest_txt = serialize_curated_seed_groups_txt(&ids);
        self.payload_input.update(cx, |inp, cx| {
            inp.set_value(manifest_txt, window, cx);
        });
        self.refresh_live_preview(cx);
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

    pub fn current_payload(&self, cx: &App) -> (Vec<String>, String, String) {
        (
            self.selected_seed_group_ids(),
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

        let seed_groups = builtin_curated_seed_groups();
        let total_seed_channels = total_curated_seed_channel_count();
        let selected_seed_ids = self.selected_seed_group_ids();
        let selected_seed_channels = select_curated_seed_channels(&selected_seed_ids);
        let selected_seed_group_cnt = selected_seed_ids.len();
        let selected_seed_ch_cnt = selected_seed_channels.len();

        let (watched_count, existing_groups, seed_already_tracked_cnt) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let (groups, _) = store.watchlist_groups_summary();
            let tracked = selected_seed_channels
                .iter()
                .filter(|seed| store.is_channel_or_handle_watched("", &seed.handle))
                .count();
            (store.watched_channels.len(), groups, tracked)
        };
        let seed_new_cnt = selected_seed_ch_cnt.saturating_sub(seed_already_tracked_cnt);

        let seed_summary_text: SharedString = if selected_seed_ch_cnt > 0 {
            match locale {
                Locale::En => format!(
                    "Selected {selected_seed_group_cnt} group(s) · {selected_seed_ch_cnt} channels ({seed_new_cnt} new, {seed_already_tracked_cnt} already tracked)"
                )
                .into(),
                Locale::ZhCn => format!(
                    "已选 {selected_seed_group_cnt} 组 · 共 {selected_seed_ch_cnt} 个精选频道（新增 {seed_new_cnt} 个，已追踪 {seed_already_tracked_cnt} 个自动去重）"
                )
                .into(),
            }
        } else {
            locale
                .pick(
                    "Check 1--5 groups above to 1-click seed your Watchlist for 0-quota RSS Fast Scan.",
                    "勾选上方 1--5 个主题分组一键写入对应分组，配合 0 配额官方 RSS 快扫形成闭环。",
                )
                .into()
        };

        let seed_import_btn_label: SharedString = match (locale, selected_seed_ch_cnt > 0) {
            (Locale::En, true) => format!("Import Seed Packs ({selected_seed_ch_cnt})").into(),
            (Locale::En, false) => "Import Seed Packs".into(),
            (Locale::ZhCn, true) => format!("一键导入种子包 ({selected_seed_ch_cnt})").into(),
            (Locale::ZhCn, false) => "一键导入种子包".into(),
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
            // 1. Built-in Curated Vertical Seed Catalog (5 Groups / 80 Verified Channels)
            .child(
                v_flex()
                    .id("wl-seed-catalog-section")
                    .test_support()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(r_ctrl)
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(if selected_seed_ch_cnt > 0 {
                        pal.accent
                    } else {
                        pal.border
                    })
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
                                    .gap_1p5()
                                    .text_size(scaled_f32(11.5, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(
                                        Icon::new(IconName::Sparkles)
                                            .size(px(13.0))
                                            .text_color(pal.accent),
                                    )
                                    .child(match locale {
                                        Locale::En => format!(
                                            "Built-in Curated Seed Packs ({} Groups / {total_seed_channels} Channels)",
                                            seed_groups.len()
                                        ),
                                        Locale::ZhCn => format!(
                                            "内置精选频道种子包（{} 组 / {total_seed_channels} 频道）",
                                            seed_groups.len()
                                        ),
                                    }),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        Button::new("wl-seed-select-all")
                                            .outline()
                                            .xsmall()
                                            .label(match locale {
                                                Locale::En => {
                                                    format!("Select All ({total_seed_channels})")
                                                }
                                                Locale::ZhCn => {
                                                    format!("全选 ({total_seed_channels})")
                                                }
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.select_all_seed_groups(cx);
                                            })),
                                    )
                                    .when(selected_seed_group_cnt > 0, |el| {
                                        el.child(
                                            Button::new("wl-seed-clear")
                                                .ghost()
                                                .xsmall()
                                                .label(locale.pick("Clear", "清空"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.clear_seed_groups(cx);
                                                })),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .gap_1p5()
                            .children(seed_groups.iter().enumerate().map(|(idx, grp)| {
                                let is_checked = self.selected_seed_groups.contains(grp.id);
                                let grp_id = grp.id;
                                let icon_name = if is_checked {
                                    IconName::Check
                                } else {
                                    parse_pack_icon(grp.icon)
                                };
                                Button::new(SharedString::from(format!("wl-seed-group-{idx}")))
                                    .xsmall()
                                    .when(is_checked, Button::primary)
                                    .when(!is_checked, Button::outline)
                                    .icon(icon_name)
                                    .label(format!("{} ({})", grp.group_name, grp.channels.len()))
                                    .tooltip(grp.subtitle(locale))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_seed_group(grp_id, cx);
                                    }))
                            })),
                    )
                    .child(
                        h_flex()
                            .id("wl-seed-preview-bar")
                            .test_support()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .pt_1()
                            .border_t_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .id("wl-seed-preview-summary")
                                    .test_support()
                                    .text_size(scaled_f32(10.8, cx))
                                    .text_color(if selected_seed_ch_cnt > 0 {
                                        pal.accent
                                    } else {
                                        pal.text_muted
                                    })
                                    .child(seed_summary_text),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        Button::new("wl-seed-load-editor")
                                            .outline()
                                            .xsmall()
                                            .disabled(selected_seed_ch_cnt == 0)
                                            .icon(IconName::FileText)
                                            .label(locale.pick("Fill TXT", "填入编辑框"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.load_selected_seeds_into_editor(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("wl-seed-import-btn")
                                            .primary()
                                            .xsmall()
                                            .disabled(selected_seed_ch_cnt == 0)
                                            .icon(IconName::Check)
                                            .label(seed_import_btn_label)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let chosen = this.selected_seed_group_ids();
                                                let res = GlobalStore::get(cx).update(
                                                    cx,
                                                    |store, cx| {
                                                        store.import_curated_watchlist_seed_groups(
                                                            &chosen, cx,
                                                        )
                                                    },
                                                );
                                                match res {
                                                    Ok(_) => {
                                                        window.close_dialog(cx);
                                                    }
                                                    Err(err_msg) => {
                                                        this.set_validation_error(
                                                            err_msg.clone(),
                                                            cx,
                                                        );
                                                        window.push_notification(
                                                            (NotificationType::Warning, err_msg),
                                                            cx,
                                                        );
                                                    }
                                                }
                                            })),
                                    ),
                            ),
                    ),
            )
            // 2. Custom TXT / JSON Manifest Input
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
                                "Custom Channel Manifest (TXT / JSON)",
                                "自定义频道清单内容（TXT / JSON）",
                            ))
                            .child(Textarea::new(&self.payload_input).w_full().h(px(118.0))),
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
            .width(px(640.0))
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
                                let (seed_groups, raw_text, default_grp) =
                                    submit_form.read(cx).current_payload(cx);
                                let res = GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.import_watchlist_seed_and_text(
                                        &seed_groups,
                                        &raw_text,
                                        &default_grp,
                                        cx,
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

/// Extracts and deduplicates [`WatchedChannel`] candidates from a slice of [`VideoOutlier`] items.
pub fn watched_channels_from_videos(videos: &[Arc<VideoOutlier>]) -> Vec<WatchedChannel> {
    let now_unix = chrono::Utc::now().timestamp();
    let mut out: Vec<WatchedChannel> = Vec::with_capacity(videos.len());
    for (idx, v) in videos.iter().enumerate() {
        let cid = v.channel_id.trim();
        let handle = v.channel_handle.trim();
        if cid.is_empty() && handle.is_empty() {
            continue;
        }
        if let Some(prev) = out.iter_mut().find(|c| c.matches_id_or_handle(cid, handle)) {
            prev.subs = prev.subs.max(v.subs);
            if prev.median_views == 0 && v.median_views > 0 {
                prev.median_views = v.median_views;
            }
        } else {
            out.push(WatchedChannel {
                channel_id: if cid.is_empty() {
                    format!("@{}", handle.trim_start_matches('@').to_ascii_lowercase())
                } else {
                    cid.to_owned()
                },
                channel_title: v.channel_title.clone(),
                channel_handle: v.channel_handle.clone(),
                subs: v.subs,
                median_views: v.median_views,
                group_name: String::new(),
                added_at_unix: now_unix.saturating_add(i64::try_from(idx).unwrap_or(0)),
            });
        }
    }
    out
}

fn deduplicate_channel_list(channels: &[WatchedChannel]) -> Vec<WatchedChannel> {
    let mut deduped: Vec<WatchedChannel> = Vec::with_capacity(channels.len());
    for ch in channels {
        let cid = ch.channel_id.trim();
        let handle = ch.channel_handle.trim();
        if cid.is_empty() && handle.is_empty() {
            continue;
        }
        if let Some(prev) = deduped
            .iter_mut()
            .find(|c| c.matches_id_or_handle(cid, handle))
        {
            prev.subs = prev.subs.max(ch.subs);
            if prev.median_views == 0 && ch.median_views > 0 {
                prev.median_views = ch.median_views;
            }
        } else {
            deduped.push(ch.clone());
        }
    }
    deduped
}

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

        let suggested_groups: Vec<&'static str> = curated_seed_group_names()
            .into_iter()
            .filter(|cand| {
                !existing_groups
                    .iter()
                    .any(|(g, _)| g.eq_ignore_ascii_case(cand))
            })
            .collect();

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
                el.child(
                    h_flex()
                        .id("wl-assign-error-banner")
                        .test_support()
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
