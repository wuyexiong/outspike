use crate::assets::parse_pack_icon;
use crate::states::GlobalStore;
use crate::theme::{
    FORM_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius, fixed_height_input,
    full_width_select_box, pill_radius, scaled_f32, scaled_px,
};
use crate::views::radar_grid::FilterOption;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, IndexPath, Selectable as _, Sizable as _, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    notification::NotificationType,
    select::{Select, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use outspike_core::{
    i18n::Locale,
    models::NichePack,
    niche_presets::{CURATED_PACK_ICONS, starter_niche_templates},
};
use std::cell::Cell;

const ICON_GRID_COLS: usize = 8;

fn build_pack_lang_options(locale: Locale) -> Vec<FilterOption<SharedString>> {
    vec![
        FilterOption {
            label: locale.pick("English (EN)", "英文 (EN)").into(),
            value: SharedString::new_static("en"),
        },
        FilterOption {
            label: locale.pick("Chinese (ZH)", "中文 (ZH)").into(),
            value: SharedString::new_static("zh"),
        },
        FilterOption {
            label: locale.pick("Japanese (JA)", "日文 (JA)").into(),
            value: SharedString::new_static("ja"),
        },
        FilterOption {
            label: locale.pick("Spanish (ES)", "西语 (ES)").into(),
            value: SharedString::new_static("es"),
        },
        FilterOption {
            label: locale.pick("Korean (KO)", "韩语 (KO)").into(),
            value: SharedString::new_static("ko"),
        },
        FilterOption {
            label: locale.pick("Global (Any)", "全球不限语种").into(),
            value: SharedString::new_static("any"),
        },
    ]
}

fn build_pack_max_subs_options() -> Vec<FilterOption<u64>> {
    vec![
        FilterOption {
            label: "<= 5,000".into(),
            value: 5_000,
        },
        FilterOption {
            label: "<= 15,000".into(),
            value: 15_000,
        },
        FilterOption {
            label: "<= 30,000".into(),
            value: 30_000,
        },
        FilterOption {
            label: "<= 50,000".into(),
            value: 50_000,
        },
        FilterOption {
            label: "<= 100,000".into(),
            value: 100_000,
        },
    ]
}

fn find_lang_row(options: &[FilterOption<SharedString>], target: &str) -> usize {
    let normalized = target.trim().to_ascii_lowercase();
    options
        .iter()
        .position(|opt| opt.value.as_ref() == normalized)
        .unwrap_or(0)
}

fn find_max_subs_row(options: &[FilterOption<u64>], target: u64) -> usize {
    options
        .iter()
        .position(|opt| opt.value == target)
        .unwrap_or(3) // Default: <= 50,000
}

pub struct PackEditorFormView {
    locale: Locale,
    show_starter_templates: bool,
    selected_icon: SharedString,
    name_en_input: Entity<InputState>,
    name_zh_input: Entity<InputState>,
    queries_input: Entity<TextareaState>,
    lang_select: Entity<SelectState<Vec<FilterOption<SharedString>>>>,
    max_subs_select: Entity<SelectState<Vec<FilterOption<u64>>>>,
    validation_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl PackEditorFormView {
    #[expect(
        clippy::too_many_arguments,
        reason = "BC-07 requires pre-creating all InputState, TextareaState, and SelectState entities outside open_dialog."
    )]
    fn new(
        locale: Locale,
        show_starter_templates: bool,
        initial_icon: SharedString,
        name_en_input: Entity<InputState>,
        name_zh_input: Entity<InputState>,
        queries_input: Entity<TextareaState>,
        lang_select: Entity<SelectState<Vec<FilterOption<SharedString>>>>,
        max_subs_select: Entity<SelectState<Vec<FilterOption<u64>>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::with_capacity(3);

        subscriptions.push(cx.subscribe_in(
            &name_en_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) && this.validation_error.take().is_some() {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &name_zh_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) && this.validation_error.take().is_some() {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &queries_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.validation_error = None;
                    cx.notify();
                }
            },
        ));

        Self {
            locale,
            show_starter_templates,
            selected_icon: initial_icon,
            name_en_input,
            name_zh_input,
            queries_input,
            lang_select,
            max_subs_select,
            validation_error: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn select_icon(&mut self, icon_key: &'static str, cx: &mut Context<Self>) {
        self.selected_icon = SharedString::new_static(icon_key);
        self.validation_error = None;
        cx.notify();
    }

    pub fn apply_starter_template(
        &mut self,
        template: &NichePack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_icon = SharedString::from(template.icon.clone());
        self.name_en_input.update(cx, |state, cx| {
            state.set_value(template.name_en.clone(), window, cx);
        });
        self.name_zh_input.update(cx, |state, cx| {
            state.set_value(template.name_zh.clone(), window, cx);
        });
        self.queries_input.update(cx, |state, cx| {
            state.set_value(template.queries.join("\n"), window, cx);
        });
        let lang_val = SharedString::from(template.default_lang.clone());
        self.lang_select.update(cx, |sel, cx| {
            sel.set_selected_value(&lang_val, window, cx);
        });
        self.max_subs_select.update(cx, |sel, cx| {
            sel.set_selected_value(&template.default_max_subs, window, cx);
        });
        self.validation_error = None;
        cx.notify();
    }

    pub fn selected_icon_key(&self) -> &str {
        self.selected_icon.as_ref()
    }

    pub const fn queries_state(&self) -> &Entity<TextareaState> {
        &self.queries_input
    }

    pub fn set_validation_error(&mut self, message: SharedString, cx: &mut Context<Self>) {
        self.validation_error = Some(message);
        cx.notify();
    }

    pub fn build_draft(&self, existing_id: Option<&str>, cx: &App) -> NichePack {
        let name_en = self.name_en_input.read(cx).value().trim().to_owned();
        let name_zh = self.name_zh_input.read(cx).value().trim().to_owned();
        let raw_queries = self.queries_input.read(cx).value();
        let queries: Vec<String> = raw_queries
            .lines()
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect();
        let default_lang = self
            .lang_select
            .read(cx)
            .selected_value()
            .map_or_else(|| "en".to_owned(), ToString::to_string);
        let default_max_subs = self
            .max_subs_select
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or(50_000);

        NichePack {
            id: existing_id.unwrap_or("").to_owned(),
            name_en,
            name_zh,
            icon: self.selected_icon.to_string(),
            queries,
            default_lang,
            default_max_subs,
            is_builtin: false,
            sort_order: 100,
        }
    }

    fn render_icon_selector(
        &self,
        pal: &OutspikePalette,
        mono_font: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let active_key = self.selected_icon.as_ref();
        let row_count = CURATED_PACK_ICONS.len().div_ceil(ICON_GRID_COLS);

        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(5.0, cx);
        let fs_hdr = scaled_f32(12.2, cx);
        let fs_badge = scaled_f32(10.8, cx);

        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(fs_hdr)
                            .font_semibold()
                            .text_color(pal.text)
                            .child(locale.pick(
                                "Lucide Vector Icon (Zero-Emoji Specification)",
                                "精选 Lucide 纯矢量图标（严格禁止 Emoji）",
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(r_pill)
                            .bg(pal.accent_soft)
                            .border_1()
                            .border_color(pal.accent)
                            .font_family(mono_font)
                            .text_size(fs_badge)
                            .font_semibold()
                            .text_color(pal.text)
                            .child(Icon::new(parse_pack_icon(active_key)).size(px(12.5)))
                            .child(self.selected_icon.clone()),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .p_2()
                    .rounded(r_ctrl)
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .children((0..row_count).map(|row_ix| {
                        let start = row_ix * ICON_GRID_COLS;
                        let end = (start + ICON_GRID_COLS).min(CURATED_PACK_ICONS.len());
                        h_flex().w_full().gap_1p5().children(
                            CURATED_PACK_ICONS[start..end].iter().map(|&icon_key| {
                                let is_selected = icon_key == active_key;
                                let icon_enum = parse_pack_icon(icon_key);
                                div().flex_1().child(
                                    Button::new(SharedString::from(format!(
                                        "pack-icon-{icon_key}"
                                    )))
                                    .w_full()
                                    .outline()
                                    .selected(is_selected)
                                    .icon(icon_enum)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_icon(icon_key, cx);
                                    })),
                                )
                            }),
                        )
                    })),
            )
    }
    fn render_starter_templates(
        &self,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let templates = starter_niche_templates();
        let fs_hdr = scaled_f32(11.6, cx);

        v_flex()
            .id("pack-editor-starter-templates")
            .w_full()
            .gap_1p5()
            .child(
                div()
                    .text_size(fs_hdr)
                    .font_semibold()
                    .text_color(pal.text_sec)
                    .child(locale.pick(
                        "Quick-Fill High-SNR Templates (AI / CS / App / Startup / Business)",
                        "一键套用高信噪比赛道模板（AI / 计算机 / App / 创业 / 商业）",
                    )),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_1p5()
                    .children(templates.into_iter().map(|tpl| {
                        let btn_id = SharedString::from(format!("pack-tpl-{}", tpl.id));
                        let icon = parse_pack_icon(&tpl.icon);
                        let label = tpl.display_name(locale).to_owned();
                        Button::new(btn_id)
                            .outline()
                            .xsmall()
                            .icon(icon)
                            .label(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_starter_template(&tpl, window, cx);
                            }))
                    })),
            )
    }
}

impl Render for PackEditorFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let locale = self.locale;
        let query_count = self
            .queries_input
            .read(cx)
            .value()
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count();

        let seeds_label = match locale {
            Locale::En => format!("Seed Search Phrases ({query_count} active · one per line)"),
            Locale::ZhCn => format!("种子搜索句式（当前 {query_count} 条有效 · 每行一条）"),
        };

        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let fs_query = scaled_f32(12.0, cx);
        let fs_err = scaled_f32(11.8, cx);

        v_flex()
            .w_full()
            .gap_3p5()
            .when(self.show_starter_templates, |el| {
                el.child(self.render_starter_templates(&pal, cx))
            })
            .child(self.render_icon_selector(&pal, mono_font.clone(), cx))
            .child(
                Form::new()
                    .columns(2)
                    .child(
                        Field::new()
                            .label(locale.pick("English Name", "英文赛道名称"))
                            .child(
                                div().w_full().h(ctrl_h).child(fixed_height_input(
                                    Input::new(&self.name_en_input)
                                        .id("pack-editor-name-en")
                                        .cleanable(true),
                                    ctrl_h,
                                )),
                            ),
                    )
                    .child(
                        Field::new()
                            .label(locale.pick("Chinese Name", "中文赛道名称"))
                            .child(
                                div().w_full().h(ctrl_h).child(fixed_height_input(
                                    Input::new(&self.name_zh_input)
                                        .id("pack-editor-name-zh")
                                        .cleanable(true),
                                    ctrl_h,
                                )),
                            ),
                    ),
            )
            .child(
                Form::new().child(
                    Field::new()
                        .label(seeds_label)
                        .description(locale.pick(
                            "Use high-intent outlier hooks (e.g. 'gear i wish i bought sooner', 'honest review after 1 year').",
                            "每行输入一条高意图爆款句式骨架（支持英文、中文、日文或任意目标语种）。",
                        ))
                        .child(
                            div().id("pack-editor-queries-box").w_full().child(
                                Textarea::new(&self.queries_input)
                                    .accessibility_id("pack-editor-queries")
                                    .h(px(116.0))
                                    .bg(pal.bg_app)
                                    .font_family(mono_font)
                                    .text_size(fs_query),
                            ),
                        ),
                ),
            )
            .child(
                Form::new()
                    .columns(2)
                    .child(
                        Field::new()
                            .label(locale.pick("Default Language", "默认检索语种"))
                            .child(full_width_select_box(
                                ctrl_h,
                                Select::new(&self.lang_select)
                                    .id("pack-editor-lang-select")
                                    .w_full()
                                    .h(ctrl_h),
                            )),
                    )
                    .child(
                        Field::new()
                            .label(locale.pick("Default Max Subscribers", "默认频道订阅上限"))
                            .child(full_width_select_box(
                                ctrl_h,
                                Select::new(&self.max_subs_select)
                                    .id("pack-editor-max-subs-select")
                                    .w_full()
                                    .h(ctrl_h),
                            )),
                    ),
            )
            .when_some(self.validation_error.clone(), |el, err_msg| {
                el.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(r_card)
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.hot)
                        .text_size(fs_err)
                        .text_color(pal.hot)
                        .child(Icon::new(IconName::TriangleAlert).size(px(14.0)))
                        .child(div().flex_1().child(err_msg)),
                )
            })
    }
}

/// Opens the Custom Niche Pack Builder / Editor modal while strictly enforcing `BC-07`:
/// all `Entity<InputState>`, `Entity<TextareaState>`, `Entity<SelectState>`, and `Entity<PackEditorFormView>`
/// handles are pre-created OUTSIDE `window.open_dialog`, paired with a single-shot `Cell::new(true)` focus guard.
///
/// - `editing_pack = None`: creates a brand-new custom Niche Pack.
/// - `editing_pack = Some(pack)` with `!pack.is_builtin`: edits the existing custom Niche Pack in place.
/// - `editing_pack = Some(pack)` with `pack.is_builtin`: clones the built-in pack as a new custom Niche Pack template.
pub fn open_pack_editor_dialog(editing_pack: Option<NichePack>, window: &mut Window, cx: &mut App) {
    let _ = open_pack_editor_dialog_with_handle(editing_pack, window, cx);
}

/// Same as [`open_pack_editor_dialog`], returning the pre-created `Entity<PackEditorFormView>`
/// so headless `#[gpui_kit::test]` suites can inspect and drive form controls deterministically.
pub fn open_pack_editor_dialog_with_handle(
    editing_pack: Option<NichePack>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PackEditorFormView> {
    let locale = cx.global::<GlobalStore>().read(cx).locale;

    let editing_existing_id: Option<String> = editing_pack
        .as_ref()
        .filter(|p| !p.is_builtin)
        .map(|p| p.id.clone());

    let (init_en, init_zh, init_icon, init_queries, init_lang, init_max_subs) =
        if let Some(pack) = editing_pack {
            let en = if pack.is_builtin {
                format!("{} (Custom)", pack.name_en)
            } else {
                pack.name_en
            };
            let zh = if pack.is_builtin {
                format!("{}（自定义）", pack.name_zh)
            } else {
                pack.name_zh
            };
            let icon = if CURATED_PACK_ICONS.contains(&pack.icon.as_str()) {
                SharedString::from(pack.icon)
            } else {
                SharedString::new_static("Camera")
            };
            (
                en,
                zh,
                icon,
                pack.queries.join("\n"),
                pack.default_lang,
                pack.default_max_subs,
            )
        } else {
            (
                String::new(),
                String::new(),
                SharedString::new_static("Camera"),
                String::new(),
                "en".to_owned(),
                50_000_u64,
            )
        };

    // 1. CRITICAL BC-07 CONTRACT: Pre-create ALL stateful UI entities BEFORE window.open_dialog!
    let name_en_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(init_en)
            .placeholder(locale.pick("e.g. Camera & Filmmaking", "例如：Camera & Filmmaking"))
    });
    let name_zh_input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(init_zh)
            .placeholder(locale.pick("e.g. 摄影器材与电影感", "例如：摄影器材与电影感"))
    });
    let queries_input = cx.new(|cx| {
        TextareaState::new(window, cx)
            .rows(5)
            .default_value(init_queries)
            .placeholder(locale.pick(
                "camera gear i wish i bought sooner\nhonest review after 1 year camera\ncinematography mistakes beginners make",
                "camera gear i wish i bought sooner\nhonest review after 1 year camera\n摄影新手最容易踩的坑",
            ))
    });

    let lang_opts = build_pack_lang_options(locale);
    let lang_row = find_lang_row(&lang_opts, &init_lang);
    let lang_select = cx.new(|cx| {
        SelectState::new(
            lang_opts,
            Some(IndexPath::default().row(lang_row)),
            window,
            cx,
        )
    });

    let subs_opts = build_pack_max_subs_options();
    let subs_row = find_max_subs_row(&subs_opts, init_max_subs);
    let max_subs_select = cx.new(|cx| {
        SelectState::new(
            subs_opts,
            Some(IndexPath::default().row(subs_row)),
            window,
            cx,
        )
    });

    let show_starter_templates = editing_existing_id.is_none();
    let form_view = cx.new(|cx| {
        PackEditorFormView::new(
            locale,
            show_starter_templates,
            init_icon,
            name_en_input.clone(),
            name_zh_input.clone(),
            queries_input.clone(),
            lang_select.clone(),
            max_subs_select.clone(),
            window,
            cx,
        )
    });

    // 2. Single-shot focus guard so dialog layer rebuilds never steal focus (BC-07).
    let initial_focus = Cell::new(true);
    let dialog_form_handle = form_view.clone();

    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            name_en_input.focus_handle(cx).focus(window, cx);
        }

        let s = locale.strings();
        let title_str = if editing_existing_id.is_some() {
            s.action_edit_pack
        } else {
            s.action_new_pack
        };

        let form_for_save = dialog_form_handle.clone();
        let existing_for_save = editing_existing_id.clone();
        let existing_for_delete = editing_existing_id.clone();

        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let left_action = if let Some(del_id) = existing_for_delete {
            Button::new("btn-delete-custom-pack")
                .outline()
                .h(ctrl_h)
                .icon(IconName::Trash)
                .label(s.action_delete_pack)
                .on_click(move |_, window, cx| {
                    let res = GlobalStore::get(cx).update(cx, |store, cx| {
                        store.delete_custom_niche_pack(&del_id, cx)
                    });
                    if let Err(err_msg) = res {
                        window.push_notification((NotificationType::Warning, err_msg), cx);
                    } else {
                        window.close_dialog(cx);
                    }
                })
                .into_any_element()
        } else {
            Button::new("btn-reset-builtin-packs")
                .ghost()
                .h(ctrl_h)
                .icon(IconName::RotateCw)
                .label(locale.pick("Reset Built-ins", "重置内置包"))
                .on_click(move |_, _window, cx| {
                    GlobalStore::get(cx).update(cx, |store, cx| {
                        store.reset_builtin_packs(cx);
                    });
                })
                .into_any_element()
        };

        dialog
            .title(title_str)
            .w(px(580.0))
            .overlay_closable(true)
            .child(dialog_form_handle.clone())
            .footer(
                DialogFooter::new().w_full().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(left_action)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("cancel-pack-editor")
                                        .outline()
                                        .h(ctrl_h)
                                        .label(s.action_cancel)
                                        .on_click(|_, window, cx| {
                                            window.close_dialog(cx);
                                        }),
                                )
                                .child(
                                    Button::new("save-pack-editor")
                                        .primary()
                                        .h(ctrl_h)
                                        .icon(IconName::Check)
                                        .label(locale.pick("Save Niche Pack", "保存赛道包"))
                                        .on_click(move |_, window, cx| {
                                            let draft = form_for_save
                                                .read(cx)
                                                .build_draft(existing_for_save.as_deref(), cx);
                                            let save_res = GlobalStore::get(cx).update(
                                                cx,
                                                |store, cx| {
                                                    store.save_custom_niche_pack(
                                                        draft,
                                                        existing_for_save.as_deref(),
                                                        cx,
                                                    )
                                                },
                                            );
                                            match save_res {
                                                Ok(saved) => {
                                                    let toast = match locale {
                                                        Locale::En => format!(
                                                            "Saved custom Niche Pack \"{}\" ({} seed phrases).",
                                                            saved.name_en,
                                                            saved.queries.len()
                                                        ),
                                                        Locale::ZhCn => format!(
                                                            "已保存自定义赛道包「{}」（共 {} 条种子句式）。",
                                                            saved.name_zh,
                                                            saved.queries.len()
                                                        ),
                                                    };
                                                    window.push_notification(
                                                        (NotificationType::Success, toast),
                                                        cx,
                                                    );
                                                    window.close_dialog(cx);
                                                }
                                                Err(err_msg) => {
                                                    form_for_save.update(cx, |form, cx| {
                                                        form.set_validation_error(
                                                            err_msg.clone(),
                                                            cx,
                                                        );
                                                    });
                                                    window.push_notification(
                                                        (NotificationType::Warning, err_msg),
                                                        cx,
                                                    );
                                                }
                                            }
                                        }),
                                ),
                        ),
                ),
            )
    });

    form_view
}
