mod open_modal;
mod seed_columns;

pub use open_modal::{
    open_clone_pack_editor_dialog, open_clone_pack_editor_dialog_with_handle,
    open_pack_editor_dialog, open_pack_editor_dialog_with_handle,
};

use crate::assets::parse_pack_icon;
use crate::components::DialogErrorBanner;
use crate::states::GlobalStore;
use crate::theme::{
    FORM_CONTROL_HEIGHT, LocalizedOption, OutspikePalette, control_radius, fixed_height_input,
    full_width_select_box, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Selectable as _, Sizable as _, StyledExt as _, Theme,
    button::Button,
    form::{Field, Form},
    h_flex,
    input::{Input, InputEvent, InputState, TextareaState},
    select::{Select, SelectEvent, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    Window, div, px,
};
use outspike_core::{
    i18n::{Locale, tr},
    models::{NichePack, RadarMode, ScanQuotaEstimate, UNLIMITED_MAX_SUBS},
    niche_presets::{CURATED_PACK_ICONS, starter_niche_templates},
};
use std::collections::HashSet;

const ICON_GRID_COLS: usize = 8;

pub(super) fn build_pack_lang_options() -> Vec<LocalizedOption<SharedString>> {
    use tr::dialogs as d;
    vec![
        LocalizedOption::localized(d::pack_lang_en, SharedString::new_static("en")),
        LocalizedOption::localized(d::pack_lang_zh, SharedString::new_static("zh")),
        LocalizedOption::localized(d::pack_lang_ja, SharedString::new_static("ja")),
        LocalizedOption::localized(d::pack_lang_es, SharedString::new_static("es")),
        LocalizedOption::localized(d::pack_lang_ko, SharedString::new_static("ko")),
        LocalizedOption::localized(d::pack_lang_any, SharedString::new_static("any")),
    ]
}

pub(super) fn build_pack_max_subs_options() -> Vec<LocalizedOption<u64>> {
    vec![
        LocalizedOption::fixed("<= 5,000", 5_000),
        LocalizedOption::fixed("<= 15,000", 15_000),
        LocalizedOption::fixed("<= 30,000", 30_000),
        LocalizedOption::fixed("<= 50,000", 50_000),
        LocalizedOption::fixed("<= 100,000", 100_000),
        LocalizedOption::localized(tr::dialogs::pack_subs_unlimited, UNLIMITED_MAX_SUBS),
    ]
}

pub(super) fn find_lang_row(options: &[LocalizedOption<SharedString>], target: &str) -> usize {
    let normalized = target.trim().to_ascii_lowercase();
    options
        .iter()
        .position(|opt| opt.value.as_ref() == normalized)
        .unwrap_or(0)
}

pub(super) fn find_max_subs_row(options: &[LocalizedOption<u64>], target: u64) -> usize {
    options
        .iter()
        .position(|opt| opt.value == target)
        .unwrap_or(3)
}

fn parse_unique_lines(raw: &str) -> Vec<String> {
    let mut seen_lower = HashSet::new();
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && seen_lower.insert(trimmed.to_ascii_lowercase()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

fn to_lower_set(items: &[String]) -> HashSet<String> {
    items
        .iter()
        .map(|q| q.trim().to_ascii_lowercase())
        .filter(|q| !q.is_empty())
        .collect()
}

#[derive(Clone, Debug)]
pub(super) struct LegacyDualNameSnapshot {
    pub initial_displayed: String,
    pub name_en: String,
    pub name_zh: String,
}

pub(super) struct PackFormInit {
    pub editing_existing_id: Option<String>,
    pub is_editing_builtin: bool,
    pub legacy_names: Option<LegacyDualNameSnapshot>,
    pub show_starter_templates: bool,
    pub initial_icon: SharedString,
    pub is_pinned: bool,
    pub disabled_queries: Vec<String>,
    pub disabled_fresh_queries: Vec<String>,
}

pub struct PackEditorFormView {
    pub(super) locale: Locale,
    editing_existing_id: Option<String>,
    is_editing_builtin: bool,
    legacy_names: Option<LegacyDualNameSnapshot>,
    show_starter_templates: bool,
    selected_icon: SharedString,
    is_pinned: bool,
    pub(super) disabled_queries_lower: HashSet<String>,
    pub(super) disabled_fresh_queries_lower: HashSet<String>,
    name_input: Entity<InputState>,
    pub(super) queries_input: Entity<TextareaState>,
    pub(super) fresh_queries_input: Entity<TextareaState>,
    lang_select: Entity<SelectState<Vec<LocalizedOption<SharedString>>>>,
    max_subs_select: Entity<SelectState<Vec<LocalizedOption<u64>>>>,
    validation_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl PackEditorFormView {
    #[expect(
        clippy::too_many_arguments,
        reason = "BC-07 requires pre-creating all InputState, TextareaState, and SelectState entities outside open_dialog."
    )]
    pub(super) fn new(
        locale: Locale,
        init: PackFormInit,
        name_input: Entity<InputState>,
        queries_input: Entity<TextareaState>,
        fresh_queries_input: Entity<TextareaState>,
        lang_select: Entity<SelectState<Vec<LocalizedOption<SharedString>>>>,
        max_subs_select: Entity<SelectState<Vec<LocalizedOption<u64>>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::with_capacity(5);

        subscriptions.push(cx.subscribe_in(
            &name_input,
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
            &fresh_queries_input,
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
            |_this, _, event: &SelectEvent<Vec<LocalizedOption<SharedString>>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(_)) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &max_subs_select,
            window,
            |_this, _, event: &SelectEvent<Vec<LocalizedOption<u64>>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(_)) {
                    cx.notify();
                }
            },
        ));

        Self {
            locale,
            editing_existing_id: init.editing_existing_id,
            is_editing_builtin: init.is_editing_builtin,
            legacy_names: init.legacy_names,
            show_starter_templates: init.show_starter_templates,
            selected_icon: init.initial_icon,
            is_pinned: init.is_pinned,
            disabled_queries_lower: to_lower_set(&init.disabled_queries),
            disabled_fresh_queries_lower: to_lower_set(&init.disabled_fresh_queries),
            name_input,
            queries_input,
            fresh_queries_input,
            lang_select,
            max_subs_select,
            validation_error: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn select_icon(&mut self, icon_key: &'static str, cx: &mut Context<Self>) {
        if self.is_editing_builtin {
            return;
        }
        self.selected_icon = SharedString::new_static(icon_key);
        self.validation_error = None;
        cx.notify();
    }

    pub const fn is_pinned(&self) -> bool {
        self.is_pinned
    }

    pub fn toggle_pinned(&mut self, cx: &mut Context<Self>) -> bool {
        self.is_pinned = !self.is_pinned;
        cx.notify();
        self.is_pinned
    }

    pub fn is_query_disabled(&self, query: &str) -> bool {
        let norm = query.trim().to_ascii_lowercase();
        !norm.is_empty() && self.disabled_queries_lower.contains(&norm)
    }

    pub fn is_fresh_query_disabled(&self, query: &str) -> bool {
        let norm = query.trim().to_ascii_lowercase();
        !norm.is_empty() && self.disabled_fresh_queries_lower.contains(&norm)
    }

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

    pub fn toggle_fresh_query_enabled(&mut self, query: &str, cx: &mut Context<Self>) -> bool {
        let norm = query.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return true;
        }
        let now_enabled = if self.disabled_fresh_queries_lower.contains(&norm) {
            self.disabled_fresh_queries_lower.remove(&norm);
            true
        } else {
            self.disabled_fresh_queries_lower.insert(norm);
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

    pub fn enable_all_fresh_queries(&mut self, cx: &mut Context<Self>) {
        if !self.disabled_fresh_queries_lower.is_empty() {
            self.disabled_fresh_queries_lower.clear();
            cx.notify();
        }
    }

    pub fn apply_starter_template(
        &mut self,
        template: &NichePack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let localized_title = template.display_name(self.locale).to_owned();
        self.legacy_names = None;
        self.selected_icon = SharedString::from(template.icon.clone());
        self.is_pinned = template.is_pinned;
        self.disabled_queries_lower = to_lower_set(&template.disabled_queries);
        self.disabled_fresh_queries_lower = to_lower_set(&template.disabled_fresh_queries);
        self.name_input.update(cx, |state, cx| {
            state.set_value(localized_title, window, cx);
        });
        self.queries_input.update(cx, |state, cx| {
            state.set_value(template.queries.join("\n"), window, cx);
        });
        self.fresh_queries_input.update(cx, |state, cx| {
            state.set_value(template.fresh_queries.join("\n"), window, cx);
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

    pub fn sync_from_pack(
        &mut self,
        pack: &NichePack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.disabled_queries_lower = to_lower_set(&pack.disabled_queries);
        self.disabled_fresh_queries_lower = to_lower_set(&pack.disabled_fresh_queries);
        self.is_pinned = pack.is_pinned;
        self.queries_input.update(cx, |state, cx| {
            state.set_value(pack.queries.join("\n"), window, cx);
        });
        self.fresh_queries_input.update(cx, |state, cx| {
            state.set_value(pack.fresh_queries.join("\n"), window, cx);
        });
        let lang_val = SharedString::from(pack.default_lang.clone());
        self.lang_select.update(cx, |sel, cx| {
            sel.set_selected_value(&lang_val, window, cx);
        });
        self.max_subs_select.update(cx, |sel, cx| {
            sel.set_selected_value(&pack.default_max_subs, window, cx);
        });
        self.validation_error = None;
        cx.notify();
    }

    pub fn selected_icon_key(&self) -> &str {
        self.selected_icon.as_ref()
    }

    pub const fn name_state(&self) -> &Entity<InputState> {
        &self.name_input
    }

    pub const fn queries_state(&self) -> &Entity<TextareaState> {
        &self.queries_input
    }

    pub const fn fresh_queries_state(&self) -> &Entity<TextareaState> {
        &self.fresh_queries_input
    }

    pub fn set_validation_error(&mut self, message: SharedString, cx: &mut Context<Self>) {
        self.validation_error = Some(message);
        cx.notify();
    }

    pub(super) fn parsed_unique_queries(&self, cx: &App) -> Vec<String> {
        parse_unique_lines(&self.queries_input.read(cx).value())
    }

    pub(super) fn parsed_unique_fresh_queries(&self, cx: &App) -> Vec<String> {
        parse_unique_lines(&self.fresh_queries_input.read(cx).value())
    }

    pub fn build_draft(&self, existing_id: Option<&str>, cx: &App) -> NichePack {
        let raw_name = self.name_input.read(cx).value().trim().to_owned();
        let (name_en, name_zh) = if let Some(ref snap) = self.legacy_names
            && raw_name == snap.initial_displayed
        {
            (snap.name_en.clone(), snap.name_zh.clone())
        } else {
            (raw_name.clone(), raw_name)
        };
        let queries = self.parsed_unique_queries(cx);
        let disabled_queries: Vec<String> = queries
            .iter()
            .filter(|q| self.is_query_disabled(q))
            .cloned()
            .collect();
        let fresh_queries = self.parsed_unique_fresh_queries(cx);
        let disabled_fresh_queries: Vec<String> = fresh_queries
            .iter()
            .filter(|q| self.is_fresh_query_disabled(q))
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
            fresh_queries,
            disabled_fresh_queries,
            default_lang,
            default_max_subs,
            is_builtin: self.is_editing_builtin,
            is_pinned: self.is_pinned,
            sort_order: 100,
        }
    }

    /// Computes live [`ScanQuotaEstimate`]s for both `(Outlier, FreshBreakout)` tracks simultaneously.
    pub fn quota_estimates_both_modes(&self, cx: &App) -> (ScanQuotaEstimate, ScanQuotaEstimate) {
        let mut draft = self.build_draft(self.editing_existing_id.as_deref(), cx);
        if draft.id.is_empty() {
            "__pack_editor_preview__".clone_into(&mut draft.id);
        }
        let store = cx.global::<GlobalStore>().read(cx);
        let mut outlier_filters = store.filters_for_mode(RadarMode::Outlier).clone();
        outlier_filters.max_subs = draft.default_max_subs;
        let fresh_filters = store.filters_for_mode(RadarMode::FreshBreakout);

        let outlier_est = store.estimate_scan_quota_for_pack(
            &draft,
            RadarMode::Outlier,
            &outlier_filters,
            &draft.default_lang,
        );
        let fresh_est = store.estimate_scan_quota_for_pack(
            &draft,
            RadarMode::FreshBreakout,
            fresh_filters,
            &draft.default_lang,
        );
        (outlier_est, fresh_est)
    }

    /// Computes the live [`ScanQuotaEstimate`] for the currently active `store.radar_mode`.
    pub fn current_quota_estimate(&self, cx: &App) -> ScanQuotaEstimate {
        let (outlier_est, fresh_est) = self.quota_estimates_both_modes(cx);
        let active_mode = cx.global::<GlobalStore>().read(cx).radar_mode;
        match active_mode {
            RadarMode::Outlier => outlier_est,
            RadarMode::FreshBreakout => fresh_est,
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
        let fs_hdr = scaled_f32(12.0, cx);
        let fs_badge = scaled_f32(10.6, cx);

        v_flex()
            .w_full()
            .gap_1p5()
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
                            .child(tr::dialogs::pack_icon_header(locale)),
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
        let fs_hdr = scaled_f32(11.5, cx);

        v_flex()
            .id("pack-editor-starter-templates")
            .w_full()
            .gap_1p5()
            .child(
                div()
                    .text_size(fs_hdr)
                    .font_semibold()
                    .text_color(pal.text_sec)
                    .child(tr::dialogs::pack_templates_header(locale)),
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
        let outlier_queries = self.parsed_unique_queries(cx);
        let fresh_queries = self.parsed_unique_fresh_queries(cx);
        let (outlier_est, fresh_est) = self.quota_estimates_both_modes(cx);
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);

        v_flex()
            .w_full()
            .gap_3()
            .when(self.show_starter_templates, |el| {
                el.child(self.render_starter_templates(&pal, cx))
            })
            .when(self.is_editing_builtin, |el| {
                el.child(
                    h_flex()
                        .id("pack-editor-builtin-notice")
                        .test_support()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(r_ctrl)
                        .bg(pal.accent_soft)
                        .border_1()
                        .border_color(pal.accent)
                        .text_size(scaled_f32(11.3, cx))
                        .text_color(pal.text)
                        .child(
                            Icon::new(parse_pack_icon(self.selected_icon.as_ref()))
                                .size(px(14.0))
                                .text_color(pal.accent),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(tr::dialogs::pack_builtin_notice(locale)),
                        ),
                )
            })
            .when(!self.is_editing_builtin, |el| {
                el.child(self.render_icon_selector(&pal, mono_font.clone(), cx))
                    .child(
                        Form::new().child(
                            Field::new()
                                .label(tr::dialogs::pack_name_label(locale))
                                .child(
                                    div().w_full().h(ctrl_h).child(fixed_height_input(
                                        Input::new(&self.name_input)
                                            .id("pack-editor-name")
                                            .cleanable(true),
                                        ctrl_h,
                                    )),
                                ),
                        ),
                    )
            })
            .child(self.render_dual_seed_columns(
                (&outlier_queries, &fresh_queries),
                (&outlier_est, &fresh_est),
                &pal,
                &mono_font,
                cx,
            ))
            .child(
                Form::new()
                    .columns(2)
                    .child(
                        Field::new()
                            .label(tr::dialogs::pack_default_lang_label(locale))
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
                            .label(tr::dialogs::pack_default_max_subs_label(locale))
                            .child(full_width_select_box(
                                ctrl_h,
                                Select::new(&self.max_subs_select)
                                    .id("pack-editor-max-subs-select")
                                    .w_full()
                                    .h(ctrl_h),
                            )),
                    ),
            )
            .child(
                h_flex()
                    .id("btn-pack-editor-pin-toggle")
                    .test_support()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(r_ctrl)
                    .cursor_pointer()
                    .bg(if self.is_pinned {
                        pal.accent_soft
                    } else {
                        pal.bg_elevated
                    })
                    .border_1()
                    .border_color(if self.is_pinned {
                        pal.accent
                    } else {
                        pal.border
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_pinned(cx);
                    }))
                    .child(
                        Icon::new(if self.is_pinned {
                            IconName::Pin
                        } else {
                            IconName::PinOff
                        })
                        .size(px(13.0))
                        .text_color(if self.is_pinned {
                            pal.accent
                        } else {
                            pal.text_muted
                        }),
                    )
                    .child(
                        div()
                            .text_size(scaled_f32(11.6, cx))
                            .font_semibold()
                            .text_color(pal.text)
                            .child(tr::dialogs::pack_pin_toggle_label(locale)),
                    ),
            )
            .when_some(self.validation_error.clone(), |el, err_msg| {
                el.child(DialogErrorBanner::new(err_msg))
            })
    }
}
