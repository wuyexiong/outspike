use crate::assets::parse_pack_icon;
use crate::components::DialogErrorBanner;
use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, control_radius,
    fixed_height_input, scaled_f32, scaled_px,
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
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, Styled as _, Subscription,
    TestSupportExt as _, Window, div, px,
};
use outspike_core::{
    i18n::Locale,
    watchlist::{
        builtin_curated_seed_groups, select_curated_seed_channels, total_curated_seed_channel_count,
    },
};
use outspike_storage::watchlist_io::{
    parse_watchlist_import_text, serialize_curated_seed_groups_txt,
};
use std::cell::Cell;
use std::collections::BTreeSet;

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
                el.child(DialogErrorBanner::new(err_msg))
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
