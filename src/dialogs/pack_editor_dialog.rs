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
    select::{Select, SelectEvent, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};
use outspike_core::{
    i18n::Locale,
    models::{NichePack, ScanQuotaEstimate, UNLIMITED_MAX_SUBS},
    niche_presets::{CURATED_PACK_ICONS, starter_niche_templates},
};
use std::cell::Cell;
use std::collections::HashSet;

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

fn build_pack_max_subs_options(locale: Locale) -> Vec<FilterOption<u64>> {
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
        FilterOption {
            label: locale.strings().filter_unlimited.into(),
            value: UNLIMITED_MAX_SUBS,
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
    editing_existing_id: Option<String>,
    show_starter_templates: bool,
    selected_icon: SharedString,
    disabled_queries_lower: HashSet<String>,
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
        editing_existing_id: Option<String>,
        show_starter_templates: bool,
        initial_icon: SharedString,
        initial_disabled_queries: &[String],
        name_en_input: Entity<InputState>,
        name_zh_input: Entity<InputState>,
        queries_input: Entity<TextareaState>,
        lang_select: Entity<SelectState<Vec<FilterOption<SharedString>>>>,
        max_subs_select: Entity<SelectState<Vec<FilterOption<u64>>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::with_capacity(5);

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
        subscriptions.push(cx.subscribe_in(
            &lang_select,
            window,
            |_this, _, event: &SelectEvent<Vec<FilterOption<SharedString>>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(_)) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &max_subs_select,
            window,
            |_this, _, event: &SelectEvent<Vec<FilterOption<u64>>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(_)) {
                    cx.notify();
                }
            },
        ));

        let disabled_queries_lower: HashSet<String> = initial_disabled_queries
            .iter()
            .map(|q| q.trim().to_ascii_lowercase())
            .filter(|q| !q.is_empty())
            .collect();

        Self {
            locale,
            editing_existing_id,
            show_starter_templates,
            selected_icon: initial_icon,
            disabled_queries_lower,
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

    pub fn is_query_disabled(&self, query: &str) -> bool {
        let norm = query.trim().to_ascii_lowercase();
        !norm.is_empty() && self.disabled_queries_lower.contains(&norm)
    }

    /// Toggles an individual seed phrase between active (`true`) and paused (`false`) without
    /// altering or deleting the phrase text in `queries_input`.
    pub fn toggle_query_enabled(&mut self, query: &str, cx: &mut Context<Self>) -> bool {
        let norm = query.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return true;
        }
        let now_enabled = if self.disabled_queries_lower.contains(&norm) {
            self.disabled_queries_lower.remove(&norm);
            true
        } else {
            self.disabled_queries_lower.insert(norm);
            false
        };
        cx.notify();
        now_enabled
    }

    pub fn enable_all_queries(&mut self, cx: &mut Context<Self>) {
        if !self.disabled_queries_lower.is_empty() {
            self.disabled_queries_lower.clear();
            cx.notify();
        }
    }

    pub fn apply_starter_template(
        &mut self,
        template: &NichePack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_icon = SharedString::from(template.icon.clone());
        self.disabled_queries_lower = template
            .disabled_queries
            .iter()
            .map(|q| q.trim().to_ascii_lowercase())
            .filter(|q| !q.is_empty())
            .collect();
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

    fn parsed_unique_queries(&self, cx: &App) -> Vec<String> {
        let raw_queries = self.queries_input.read(cx).value();
        let mut seen_lower = HashSet::new();
        let mut out = Vec::new();
        for line in raw_queries.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && seen_lower.insert(trimmed.to_ascii_lowercase()) {
                out.push(trimmed.to_owned());
            }
        }
        out
    }

    pub fn build_draft(&self, existing_id: Option<&str>, cx: &App) -> NichePack {
        let name_en = self.name_en_input.read(cx).value().trim().to_owned();
        let name_zh = self.name_zh_input.read(cx).value().trim().to_owned();
        let queries = self.parsed_unique_queries(cx);
        let disabled_queries: Vec<String> = queries
            .iter()
            .filter(|q| self.is_query_disabled(q))
            .cloned()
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
            id: existing_id
                .or(self.editing_existing_id.as_deref())
                .unwrap_or("")
                .to_owned(),
            name_en,
            name_zh,
            icon: self.selected_icon.to_string(),
            queries,
            disabled_queries,
            default_lang,
            default_max_subs,
            is_builtin: false,
            sort_order: 100,
        }
    }

    /// Computes the live [`ScanQuotaEstimate`] for the draft currently being edited in this dialog.
    pub fn current_quota_estimate(&self, cx: &App) -> ScanQuotaEstimate {
        let mut draft = self.build_draft(self.editing_existing_id.as_deref(), cx);
        if draft.id.is_empty() {
            "__pack_editor_preview__".clone_into(&mut draft.id);
        }
        let store = cx.global::<GlobalStore>().read(cx);
        let mut preview_filters = store.filters.clone();
        if store.radar_mode == outspike_core::models::RadarMode::Outlier {
            preview_filters.max_subs = draft.default_max_subs;
        }
        store.estimate_scan_quota_for_pack(
            &draft,
            store.radar_mode,
            &preview_filters,
            &draft.default_lang,
        )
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
    fn render_seed_toggles_and_quota_preview(
        &self,
        queries: &[String],
        estimate: &ScanQuotaEstimate,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let fs_hdr = scaled_f32(11.3, cx);
        let fs_seed = scaled_f32(11.2, cx);
        let fs_badge = scaled_f32(10.2, cx);
        let paused_cnt = estimate
            .total_seed_count
            .saturating_sub(estimate.enabled_seed_count);

        let quota_color = if estimate.exceeds_remaining_quota {
            pal.hot
        } else if estimate.cache_hit {
            pal.cyan
        } else {
            pal.accent
        };

        v_flex()
            .id("pack-editor-seed-toggles")
            .test_support()
            .w_full()
            .gap_1p5()
            .p_2p5()
            .rounded(r_ctrl)
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .id("pack-editor-quota-preview")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Icon::new(IconName::Zap)
                                    .size(px(12.5))
                                    .text_color(quota_color),
                            )
                            .child(
                                div()
                                    .text_size(fs_hdr)
                                    .font_semibold()
                                    .text_color(pal.text)
                                    .child(match locale {
                                        Locale::En => format!(
                                            "Active Seeds: {}/{}",
                                            estimate.enabled_seed_count, estimate.total_seed_count
                                        ),
                                        Locale::ZhCn => format!(
                                            "启用种子词：{}/{}",
                                            estimate.enabled_seed_count, estimate.total_seed_count
                                        ),
                                    }),
                            )
                            .when(estimate.top45_guardrail_active, |el| {
                                el.child(
                                    div()
                                        .px(px(5.5))
                                        .py(px(1.0))
                                        .rounded(r_pill)
                                        .bg(pal.accent_soft)
                                        .text_size(fs_badge)
                                        .font_semibold()
                                        .text_color(pal.cyan)
                                        .child(locale.pick("Top-45 Guardrail", "Top-45 护栏")),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .when(paused_cnt > 0, |el| {
                                el.child(
                                    Button::new("btn-pack-seeds-enable-all")
                                        .ghost()
                                        .xsmall()
                                        .label(locale.pick("Enable All", "全部启用"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.enable_all_queries(cx);
                                        })),
                                )
                            })
                            .child(
                                div()
                                    .px(px(7.5))
                                    .py(px(2.0))
                                    .rounded(r_pill)
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(quota_color)
                                    .font_family(mono_font.clone())
                                    .text_size(fs_badge)
                                    .font_bold()
                                    .text_color(quota_color)
                                    .child(estimate.format_with_remaining(locale)),
                            ),
                    ),
            )
            .when(!queries.is_empty(), |el| {
                el.child(
                    v_flex()
                        .id("pack-editor-seed-list")
                        .w_full()
                        .max_h(px(176.0))
                        .overflow_y_scroll()
                        .gap(px(3.0))
                        .children(queries.iter().enumerate().map(|(idx, query)| {
                            let is_disabled = self.is_query_disabled(query);
                            let query_for_click = query.clone();
                            let row_id = ElementId::Name(format!("pack-seed-toggle-{idx}").into());
                            h_flex()
                                .id(row_id)
                                .test_support()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(r_pill)
                                .cursor_pointer()
                                .bg(if is_disabled {
                                    pal.bg_app
                                } else {
                                    pal.accent_soft
                                })
                                .border_1()
                                .border_color(if is_disabled { pal.border } else { pal.accent })
                                .hover(|s| s.border_color(pal.accent))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_query_enabled(&query_for_click, cx);
                                }))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            Icon::new(if is_disabled {
                                                IconName::EyeOff
                                            } else {
                                                IconName::Check
                                            })
                                            .size(px(11.5))
                                            .text_color(if is_disabled {
                                                pal.text_muted
                                            } else {
                                                pal.accent
                                            }),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .font_family(mono_font.clone())
                                                .text_size(fs_seed)
                                                .text_color(if is_disabled {
                                                    pal.text_muted
                                                } else {
                                                    pal.text
                                                })
                                                .child(query.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(5.5))
                                        .py(px(1.0))
                                        .rounded(r_pill)
                                        .bg(if is_disabled {
                                            pal.bg_elevated
                                        } else {
                                            pal.accent
                                        })
                                        .text_size(fs_badge)
                                        .font_bold()
                                        .text_color(if is_disabled {
                                            pal.text_muted
                                        } else {
                                            pal.accent_fg
                                        })
                                        .child(if is_disabled {
                                            locale.pick("PAUSED", "已暂停")
                                        } else {
                                            locale.pick("ON", "启用")
                                        }),
                                )
                        })),
                )
            })
    }
}

impl Render for PackEditorFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let locale = self.locale;
        let unique_queries = self.parsed_unique_queries(cx);
        let estimate = self.current_quota_estimate(cx);

        let seeds_label = match locale {
            Locale::En => format!(
                "Seed Search Phrases ({}/{} active · click chips below to pause/enable)",
                estimate.enabled_seed_count, estimate.total_seed_count
            ),
            Locale::ZhCn => format!(
                "种子搜索句式（当前启用 {}/{} 条 · 点击下方词条可单独启停控配额）",
                estimate.enabled_seed_count, estimate.total_seed_count
            ),
        };

        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let fs_query = scaled_f32(12.0, cx);
        let fs_err = scaled_f32(11.8, cx);

        v_flex()
            .w_full()
            .gap_3()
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
                            "One phrase per line. Toggle individual phrases below to save API quota without deleting them.",
                            "每行输入一条高意图爆款句式；可在下方单独暂停某条种子词以精细节省配额而不丢失原词。",
                        ))
                        .child(
                            v_flex()
                                .w_full()
                                .gap_2()
                                .child(
                                    div().id("pack-editor-queries-box").w_full().child(
                                        Textarea::new(&self.queries_input)
                                            .accessibility_id("pack-editor-queries")
                                            .h(px(88.0))
                                            .bg(pal.bg_app)
                                            .font_family(mono_font.clone())
                                            .text_size(fs_query),
                                    ),
                                )
                                .child(self.render_seed_toggles_and_quota_preview(
                                    &unique_queries,
                                    &estimate,
                                    &pal,
                                    &mono_font,
                                    cx,
                                )),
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

    let (init_en, init_zh, init_icon, init_queries, init_disabled, init_lang, init_max_subs) =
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
                pack.disabled_queries,
                pack.default_lang,
                pack.default_max_subs,
            )
        } else {
            (
                String::new(),
                String::new(),
                SharedString::new_static("Camera"),
                String::new(),
                Vec::new(),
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

    let subs_opts = build_pack_max_subs_options(locale);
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
            editing_existing_id.clone(),
            show_starter_templates,
            init_icon,
            &init_disabled,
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
                                                    let enabled_cnt = saved.enabled_query_count();
                                                    let total_cnt = saved.queries.len();
                                                    let toast = match locale {
                                                        Locale::En => format!(
                                                            "Saved custom Niche Pack \"{}\" ({enabled_cnt}/{total_cnt} active seed phrases).",
                                                            saved.name_en,
                                                        ),
                                                        Locale::ZhCn => format!(
                                                            "已保存自定义赛道包「{}」（启用 {enabled_cnt}/{total_cnt} 条种子句式）。",
                                                            saved.name_zh,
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
