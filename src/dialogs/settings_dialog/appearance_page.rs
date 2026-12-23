use crate::components::ChoiceCard;
use crate::platform::app_icon::preview_dock_icon;
use crate::theme::{
    OutspikePalette, ThemeBucket, ThemeCardEntry, card_radius, control_radius, fixed_height_input,
    pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Selectable as _, Sizable as _, StyledExt as _, ThemeMode,
    button::{Button, ButtonGroup},
    h_flex,
    input::Input,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, ElementId, Hsla, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    SharedString, Styled as _, StyledImage as _, Window, div, img, px, rgb,
};
use outspike_core::i18n::Locale;
use outspike_storage::settings::{AppIcon, ThemePreference, UiScale};

use super::{SettingsFormView, ThemeFilter};

const THEME_GRID_COLS: usize = 4;

#[derive(Clone, Copy, Debug)]
enum ModePreviewKind {
    Light,
    Dark,
    Auto,
}

fn app_icon_display_name(icon: AppIcon, locale: Locale) -> &'static str {
    match icon {
        AppIcon::AmberIce => locale.pick("Amber Ice", "琥珀冰晶"),
        AppIcon::Obsidian => locale.pick("Obsidian", "暗黑曜石"),
        AppIcon::Quartz => locale.pick("Quartz", "银白石英"),
        AppIcon::Prism => locale.pick("Cyber Prism", "赛博棱镜"),
    }
}

fn render_mini_window(dark: bool) -> impl IntoElement {
    let (bg, chrome, sidebar, card, accent, ink) = if dark {
        (
            rgb(0x000e_1117),
            rgb(0x0015_1a24),
            rgb(0x0012_1620),
            rgb(0x001c_2331),
            rgb(0x003b_82f6),
            rgb(0x0094_a3b8),
        )
    } else {
        (
            rgb(0x00f3_f5f8),
            rgb(0x00e6_ebf2),
            rgb(0x00eb_eef3),
            rgb(0x00ff_ffff),
            rgb(0x0025_63eb),
            rgb(0x0064_748b),
        )
    };

    v_flex()
        .w(px(104.0))
        .h(px(62.0))
        .bg(bg)
        .child(
            // Miniature titlebar with 3 monochrome dots
            h_flex()
                .w_full()
                .h(px(12.0))
                .px(px(6.0))
                .items_center()
                .gap(px(3.0))
                .bg(chrome)
                .child(div().size(px(3.5)).rounded(px(99.0)).bg(ink))
                .child(div().size(px(3.5)).rounded(px(99.0)).bg(ink))
                .child(div().size(px(3.5)).rounded(px(99.0)).bg(ink)),
        )
        .child(
            h_flex()
                .flex_1()
                .w_full()
                .child(
                    // Miniature sidebar
                    v_flex()
                        .w(px(26.0))
                        .h_full()
                        .p(px(4.0))
                        .gap(px(3.0))
                        .bg(sidebar)
                        .child(div().w_full().h(px(4.0)).rounded(px(2.0)).bg(accent))
                        .child(div().w(px(14.0)).h(px(3.0)).rounded(px(1.5)).bg(ink))
                        .child(div().w(px(16.0)).h(px(3.0)).rounded(px(1.5)).bg(ink)),
                )
                .child(
                    // Miniature content card grid
                    v_flex()
                        .flex_1()
                        .h_full()
                        .p(px(5.0))
                        .gap(px(4.0))
                        .child(
                            h_flex()
                                .w_full()
                                .gap(px(4.0))
                                .child(div().flex_1().h(px(18.0)).rounded(px(3.0)).bg(card))
                                .child(div().flex_1().h(px(18.0)).rounded(px(3.0)).bg(card)),
                        )
                        .child(div().w(px(44.0)).h(px(4.0)).rounded(px(2.0)).bg(accent))
                        .child(div().w_full().h(px(10.0)).rounded(px(3.0)).bg(card)),
                ),
        )
}

fn render_radio_dot(selected: bool, accent: Hsla, pal: &OutspikePalette) -> impl IntoElement {
    div()
        .size(px(13.0))
        .rounded(px(99.0))
        .border_1()
        .border_color(if selected { accent } else { pal.border })
        .bg(if selected { accent } else { pal.bg_app })
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |el| {
            el.child(div().size(px(5.0)).rounded(px(99.0)).bg(pal.accent_fg))
        })
}

impl SettingsFormView {
    fn set_mode_preview(
        &mut self,
        pref: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.theme = pref;
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn select_theme_card(
        &mut self,
        theme_name: &str,
        theme_mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if theme_mode.is_dark() {
            theme_name.clone_into(&mut self.draft.theme_dark);
            if self.draft.theme == ThemePreference::Light {
                self.draft.theme = ThemePreference::Dark;
            }
        } else {
            theme_name.clone_into(&mut self.draft.theme_light);
            if self.draft.theme == ThemePreference::Dark {
                self.draft.theme = ThemePreference::Light;
            }
        }
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn set_radius_preview(
        &mut self,
        radius: Option<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.ui_radius = radius;
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn set_scale_preview(&mut self, scale: UiScale, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.ui_scale = scale;
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn set_icon_preview(&mut self, icon: AppIcon, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.app_icon = icon;
        self.icon_previewed.set(true);
        let _ = preview_dock_icon(icon, self.paths.is_isolated);
        self.preview_draft_in_memory(window, cx);
        cx.notify();
    }

    fn render_mode_card(
        &self,
        id: &'static str,
        label: &'static str,
        preview: ModePreviewKind,
        pref: ThemePreference,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = self.draft.theme == pref;
        let r_ctrl = control_radius(cx);

        let thumb = div()
            .w(px(104.0))
            .h(px(62.0))
            .rounded(r_ctrl)
            .overflow_hidden()
            .border_2()
            .border_color(if selected { pal.accent } else { pal.border })
            .map(|el| match preview {
                ModePreviewKind::Light => el.child(render_mini_window(false)),
                ModePreviewKind::Dark => el.child(render_mini_window(true)),
                ModePreviewKind::Auto => el.child(
                    h_flex()
                        .size_full()
                        .child(
                            div()
                                .w(px(50.0))
                                .h_full()
                                .overflow_hidden()
                                .child(render_mini_window(false)),
                        )
                        .child(
                            div()
                                .w(px(50.0))
                                .h_full()
                                .flex()
                                .justify_end()
                                .overflow_hidden()
                                .child(render_mini_window(true)),
                        ),
                ),
            });

        ChoiceCard::new(id, label)
            .selected(selected)
            .gap(px(6.0))
            .items_center()
            .cursor_pointer()
            .child(thumb)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(render_radio_dot(selected, pal.accent, pal))
                    .child(
                        div()
                            .text_size(scaled_f32(12.0, cx))
                            .font_medium()
                            .text_color(pal.text)
                            .child(label),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_mode_preview(pref, window, cx);
            }))
    }

    pub(super) fn render_appearance_page(
        &self,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let r_ctrl = control_radius(cx);
        let r_card = card_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let search_h = scaled_px(px(28.0), cx);

        let search_query = self
            .theme_search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();

        let filtered_themes: Vec<&ThemeCardEntry> = self
            .theme_catalog
            .iter()
            .filter(|entry| match self.theme_filter {
                ThemeFilter::All => true,
                ThemeFilter::Outspike => entry.bucket == ThemeBucket::Outspike,
                ThemeFilter::Light => !entry.mode.is_dark(),
                ThemeFilter::Dark => entry.mode.is_dark(),
            })
            .filter(|entry| {
                search_query.is_empty() || entry.name.to_ascii_lowercase().contains(&search_query)
            })
            .collect();

        let active_dark = self.draft.theme_dark.as_str();
        let active_light = self.draft.theme_light.as_str();
        let row_count = filtered_themes.len().div_ceil(THEME_GRID_COLS);

        let fs_sec_title = scaled_f32(12.2, cx);
        let fs_sec_desc = scaled_f32(11.0, cx);
        let fs_card_name = scaled_f32(11.2, cx);
        let fs_badge = scaled_f32(9.5, cx);

        let mut page = v_flex()
            .w_full()
            .gap_3()
            .pb_2()
            .child(
                // 1. Appearance Mode (Light / Dark / Follow System)
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(fs_sec_title)
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(locale.pick("Appearance Mode", "外观模式")),
                            )
                            .child(
                                div()
                                    .text_size(fs_sec_desc)
                                    .text_color(pal.text_muted)
                                    .child(locale.pick(
                                        "Fixed Light/Dark mode or follow OS appearance automatically.",
                                        "固定浅色/深色主题，或随系统外观自动切换（支持原生标题栏材质同步）。",
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_4()
                            .items_start()
                            .child(self.render_mode_card(
                                "mode-card-light",
                                locale.pick("Light", "浅色"),
                                ModePreviewKind::Light,
                                ThemePreference::Light,
                                pal,
                                cx,
                            ))
                            .child(self.render_mode_card(
                                "mode-card-dark",
                                locale.pick("Dark", "深色"),
                                ModePreviewKind::Dark,
                                ThemePreference::Dark,
                                pal,
                                cx,
                            ))
                            .child(self.render_mode_card(
                                "mode-card-system",
                                locale.pick("Follow System", "跟随系统"),
                                ModePreviewKind::Auto,
                                ThemePreference::System,
                                pal,
                                cx,
                            )),
                    ),
            );

        // 2. Application Icon (macOS only — 4 high-res 3D icons with Channel 1 live Dock preview)
        if cfg!(target_os = "macos") {
            page = page.child(
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(fs_sec_title)
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(locale.pick("Application Icon", "应用图标 (macOS)")),
                            )
                            .child(
                                div()
                                    .text_size(fs_sec_desc)
                                    .text_color(pal.text_muted)
                                    .child(locale.pick(
                                        "Live Dock preview on click; Save Settings persists to Finder & Launchpad.",
                                        "点击即刻实时预览 Dock 图标；点击「保存设置」同步持久化至访达与启动台。",
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .children(AppIcon::ALL.into_iter().map(|icon| {
                                let selected = self.draft.app_icon == icon;
                                let label = app_icon_display_name(icon, locale);
                                let card_id = ElementId::Name(
                                    format!("icon-card-{}", icon.slug()).into(),
                                );
                                let preview_path = format!("icons/previews/{}.png", icon.slug());

                                div().flex_1().min_w_0().child(
                                    ChoiceCard::new(card_id, label)
                                        .selected(selected)
                                        .w_full()
                                        .p_2()
                                        .gap_1p5()
                                        .items_center()
                                        .rounded(r_card)
                                        .bg(if selected {
                                            pal.accent_soft
                                        } else {
                                            pal.bg_elevated
                                        })
                                        .border_2()
                                        .border_color(if selected {
                                            pal.accent
                                        } else {
                                            pal.border
                                        })
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(pal.accent))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.set_icon_preview(icon, window, cx);
                                        }))
                                        .child(
                                            // BC-09: apply `.rounded(...)` directly on `gpui::img(...)`
                                            img(preview_path)
                                                .size(px(64.0))
                                                .rounded(px(14.0))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .child(render_radio_dot(selected, pal.accent, pal))
                                                .child(
                                                    div()
                                                        .text_size(scaled_f32(11.5, cx))
                                                        .font_semibold()
                                                        .text_color(pal.text)
                                                        .child(label),
                                                ),
                                        ),
                                )
                            })),
                    ),
            );
        }

        // 3. Corner Radius + Interface Scale (compact controls placed before the variable-length 48-theme grid)
        let seg_h = scaled_px(px(28.0), cx);
        page = page.child(
            v_flex()
                .w_full()
                .gap_2()
                .p_2p5()
                .rounded(r_card)
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_size(fs_sec_title)
                                        .font_bold()
                                        .text_color(pal.text)
                                        .child(locale.pick("Corner Radius", "控件圆角档位")),
                                )
                                .child(
                                    div()
                                        .text_size(fs_sec_desc)
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "Roundness of buttons, cards, and inputs.",
                                            "统一切换全工作台按钮、卡片、输入框与胶囊圆角风格。",
                                        )),
                                ),
                        )
                        .child(
                            ButtonGroup::new("settings-radius-group")
                                .outline()
                                .child(
                                    Button::new("radius-opt-sharp")
                                        .h(seg_h)
                                        .selected(self.draft.ui_radius == Some(0))
                                        .label(locale.pick("Sharp (0px)", "直角 (0px)"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_radius_preview(Some(0), window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("radius-opt-default")
                                        .h(seg_h)
                                        .selected(self.draft.ui_radius.is_none())
                                        .label(locale.pick("Default", "默认"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_radius_preview(None, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("radius-opt-round")
                                        .h(seg_h)
                                        .selected(self.draft.ui_radius == Some(12))
                                        .label(locale.pick("Round (12px)", "圆润 (12px)"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_radius_preview(Some(12), window, cx);
                                        })),
                                ),
                        ),
                )
                .child(div().w_full().h(px(1.0)).bg(pal.border))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_size(fs_sec_title)
                                        .font_bold()
                                        .text_color(pal.text)
                                        .child(locale.pick("Interface Scale", "界面缩放比例")),
                                )
                                .child(
                                    div()
                                        .text_size(fs_sec_desc)
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "Scale workbench typography and control density.",
                                            "联动缩放全工作台基准字号与交互控件密度。",
                                        )),
                                ),
                        )
                        .child(ButtonGroup::new("settings-scale-group").outline().children(
                            UiScale::ALL.into_iter().map(|scale| {
                                let btn_id =
                                    SharedString::from(format!("scale-opt-{}", scale.percent()));
                                Button::new(btn_id)
                                    .h(seg_h)
                                    .selected(self.draft.ui_scale == scale)
                                    .label(format!("{}%", scale.percent()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_scale_preview(scale, window, cx);
                                    }))
                            }),
                        )),
                ),
        );

        // 4. Color Theme Gallery (Single unified scroll surface: filter pills + live search + 4-col swatch grid)
        page.child(
            v_flex()
                .w_full()
                .gap_2p5()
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
                                .child(
                                    div()
                                        .text_size(fs_sec_title)
                                        .font_bold()
                                        .text_color(pal.text)
                                        .child(locale.pick("Color Theme", "配色主题")),
                                )
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(r_pill)
                                        .bg(pal.bg_elevated)
                                        .font_family(mono_font.clone())
                                        .text_size(fs_badge)
                                        .text_color(pal.text_muted)
                                        .child(format!("{}", filtered_themes.len())),
                                ),
                        )
                        .child(
                            div().w(px(200.0)).h(search_h).child(fixed_height_input(
                                Input::new(&self.theme_search_input)
                                    .id("settings-theme-search")
                                    .cleanable(true)
                                    .prefix(Icon::new(IconName::Search).size(px(13.0))),
                                search_h,
                            )),
                        ),
                )
                .child(
                    h_flex().w_full().items_center().gap_1p5().children(
                        [
                            (
                                "theme-filter-all",
                                ThemeFilter::All,
                                locale.pick("All", "全部"),
                            ),
                            ("theme-filter-outspike", ThemeFilter::Outspike, "Outspike"),
                            (
                                "theme-filter-light",
                                ThemeFilter::Light,
                                locale.pick("Light", "浅色"),
                            ),
                            (
                                "theme-filter-dark",
                                ThemeFilter::Dark,
                                locale.pick("Dark", "深色"),
                            ),
                        ]
                        .into_iter()
                        .map(|(id, filter, label)| {
                            Button::new(id)
                                .outline()
                                .xsmall()
                                .h(scaled_px(px(24.0), cx))
                                .selected(self.theme_filter == filter)
                                .label(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.theme_filter = filter;
                                    cx.notify();
                                }))
                        }),
                    ),
                )
                .child(if filtered_themes.is_empty() {
                    div()
                        .w_full()
                        .py_6()
                        .rounded(r_card)
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .text_center()
                        .text_size(fs_sec_desc)
                        .text_color(pal.text_muted)
                        .child(locale.pick("No matching themes found.", "未找到匹配的配色主题。"))
                        .into_any_element()
                } else {
                    v_flex()
                        .w_full()
                        .gap_2()
                        .children((0..row_count).map(|row_ix| {
                            let start = row_ix * THEME_GRID_COLS;
                            h_flex()
                                .w_full()
                                .gap_2()
                                .children((0..THEME_GRID_COLS).map(|col_ix| {
                                    let Some(entry) = filtered_themes.get(start + col_ix) else {
                                        return div().flex_1().min_w_0().into_any_element();
                                    };
                                    let is_selected = if entry.mode.is_dark() {
                                        entry.name.as_ref() == active_dark
                                    } else {
                                        entry.name.as_ref() == active_light
                                    };
                                    let card_id = ElementId::Name(
                                        format!("theme-card-{}", entry.slug).into(),
                                    );
                                    let entry_name = entry.name.clone();
                                    let entry_mode = entry.mode;
                                    let mode_tag = if entry.mode.is_dark() {
                                        locale.pick("Dark", "深")
                                    } else {
                                        locale.pick("Light", "浅")
                                    };

                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            ChoiceCard::new(card_id, entry.name.clone())
                                                .selected(is_selected)
                                                .w_full()
                                                .p(px(7.0))
                                                .gap(px(6.0))
                                                .rounded(r_ctrl)
                                                .bg(if is_selected {
                                                    pal.accent_soft
                                                } else {
                                                    pal.bg_elevated
                                                })
                                                .border_1()
                                                .border_color(if is_selected {
                                                    pal.accent
                                                } else {
                                                    pal.border
                                                })
                                                .cursor_pointer()
                                                .hover(|s| s.border_color(pal.accent))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.select_theme_card(
                                                            entry_name.as_ref(),
                                                            entry_mode,
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child(
                                                    // Swatch preview strip: bg + surface + primary + foreground dot
                                                    h_flex()
                                                        .w_full()
                                                        .h(px(24.0))
                                                        .rounded(r_pill)
                                                        .overflow_hidden()
                                                        .border_1()
                                                        .border_color(pal.border)
                                                        .bg(entry.swatch_bg)
                                                        .p(px(3.0))
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            h_flex()
                                                                .items_center()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    div()
                                                                        .w(px(14.0))
                                                                        .h(px(14.0))
                                                                        .rounded(r_pill)
                                                                        .bg(entry.swatch_surface),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .w(px(22.0))
                                                                        .h(px(10.0))
                                                                        .rounded(r_pill)
                                                                        .bg(entry.swatch_primary),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .size(px(7.0))
                                                                .rounded(px(99.0))
                                                                .bg(entry.swatch_foreground),
                                                        ),
                                                )
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .truncate()
                                                                .text_size(fs_card_name)
                                                                .font_semibold()
                                                                .text_color(pal.text)
                                                                .child(entry.name.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .px(px(4.0))
                                                                .py(px(1.0))
                                                                .rounded(r_pill)
                                                                .bg(pal.bg_panel)
                                                                .font_family(mono_font.clone())
                                                                .text_size(fs_badge)
                                                                .text_color(pal.text_muted)
                                                                .child(mode_tag),
                                                        ),
                                                ),
                                        )
                                        .into_any_element()
                                }))
                        }))
                        .into_any_element()
                }),
        )
    }
}
