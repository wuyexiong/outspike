use super::InspectorView;
use super::render_shell::InspectorRenderTheme;
use super::tab_comments::escape_markdown_literal;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _, button::Button, clipboard::Clipboard,
    h_flex, notification::NotificationType, text::TextView, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClipboardItem, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _, div, px,
};
use outspike_core::{
    dossier::{ReferenceLinkKind, extract_description_references_for_video},
    i18n::tr::inspector,
    models::VideoOutlier,
};

impl InspectorView {
    /// Capability #1: Zero-quota cleaned & deduplicated external reference links mined from the
    /// video description (`CodeRepo` / `AppStore` / `ProductOrTool` / etc.), paired with an
    /// on-demand collapsible raw description viewer.
    pub(super) fn render_description_references_card(
        &self,
        video: &VideoOutlier,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let refs =
            extract_description_references_for_video(&video.description, Some(&video.video_id));
        let raw_open = self.raw_description_open;
        let toggle_label = if raw_open {
            inspector::btn_toggle_raw_desc_hide(locale)
        } else {
            inspector::btn_toggle_raw_desc_show(locale)
        };

        v_flex()
            .id("inspector-description-refs-card")
            .test_support()
            .w_full()
            .gap_3()
            .p(px(18.0))
            .rounded(rt.r_card)
            .bg(pal.bg_card)
            .border_1()
            .border_color(pal.border)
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
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_size(rt.fs(12.2))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(
                                        Icon::new(IconName::ExternalLink)
                                            .size(px(13.5))
                                            .text_color(pal.cyan),
                                    )
                                    .child(inspector::desc_refs_header(locale)),
                            )
                            .child(
                                div()
                                    .px(px(7.5))
                                    .py(px(2.0))
                                    .rounded(rt.r_pill(4.5))
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.6))
                                    .text_color(pal.cyan)
                                    .child(inspector::desc_refs_count_chip(locale, refs.len())),
                            ),
                    )
                    .child(
                        Button::new("btn-toggle-raw-description")
                            .outline()
                            .small()
                            .label(toggle_label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.raw_description_open = !this.raw_description_open;
                                cx.notify();
                            })),
                    ),
            )
            .child(if refs.is_empty() {
                div()
                    .id("inspector-desc-refs-empty")
                    .test_support()
                    .w_full()
                    .p_3()
                    .rounded(rt.r_box(8.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .text_size(rt.fs(12.0))
                    .text_color(pal.text_muted)
                    .child(inspector::desc_refs_empty(locale))
                    .into_any_element()
            } else {
                v_flex()
                    .id("inspector-desc-refs-list")
                    .test_support()
                    .w_full()
                    .gap_2()
                    .children(refs.into_iter().enumerate().map(|(ix, item)| {
                        let kind_col = match item.kind {
                            ReferenceLinkKind::CodeRepo => pal.accent,
                            ReferenceLinkKind::AppStore | ReferenceLinkKind::ProductOrTool => {
                                pal.cyan
                            }
                            ReferenceLinkKind::ShortLink | ReferenceLinkKind::VideoOrSocial => {
                                pal.text_sec
                            }
                        };
                        let url_for_copy = item.url.clone();
                        let url_for_open = item.url.clone();
                        let display_url = item
                            .url
                            .strip_prefix("https://")
                            .or_else(|| item.url.strip_prefix("http://"))
                            .unwrap_or(&item.url)
                            .to_owned();

                        h_flex()
                            .id(ElementId::Name(format!("desc-ref-item-{ix}").into()))
                            .test_support()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .px(px(13.0))
                            .py(px(10.0))
                            .rounded(rt.r_box(8.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .gap_2()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .px(px(6.5))
                                                    .py(px(1.5))
                                                    .rounded(rt.r_pill(4.0))
                                                    .bg(pal.bg_elevated)
                                                    .border_1()
                                                    .border_color(kind_col)
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(10.2))
                                                    .font_bold()
                                                    .text_color(kind_col)
                                                    .child(item.kind.label(locale)),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(rt.fs(12.6))
                                                    .font_bold()
                                                    .text_color(pal.text)
                                                    .child(display_url),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(rt.fs(11.6))
                                            .text_color(pal.text_sec)
                                            .child(item.label),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "btn-copy-desc-ref-{ix}"
                                        )))
                                        .outline()
                                        .small()
                                        .icon(IconName::Copy)
                                        .label(inspector::btn_copy_link(locale))
                                        .on_click(
                                            move |_, window, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    url_for_copy.clone(),
                                                ));
                                                window.push_notification(
                                                    (
                                                        NotificationType::Success,
                                                        inspector::toast_copied_ref_link(locale),
                                                    ),
                                                    cx,
                                                );
                                            },
                                        ),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "btn-open-desc-ref-{ix}"
                                        )))
                                        .outline()
                                        .small()
                                        .icon(IconName::ExternalLink)
                                        .label(inspector::btn_open_link(locale))
                                        .on_click(
                                            move |_, _, cx| {
                                                cx.open_url(&url_for_open);
                                            },
                                        ),
                                    ),
                            )
                    }))
                    .into_any_element()
            })
            .when(raw_open, |el| {
                let raw_text = if video.description.trim().is_empty() {
                    inspector::raw_desc_empty(locale).to_owned()
                } else {
                    video.description.clone()
                };
                let escaped = escape_markdown_literal(&raw_text);
                let tv_id = SharedString::from(format!("raw-desc-tv-{}", video.video_id));
                let copy_id = SharedString::from(format!("copy-raw-desc-{}", video.video_id));

                el.child(
                    v_flex()
                        .id("inspector-raw-description-box")
                        .test_support()
                        .w_full()
                        .gap_2()
                        .p_3()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_app)
                        .border_1()
                        .border_color(pal.border)
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_end()
                                .child(Clipboard::new(copy_id).value(raw_text)),
                        )
                        .child(
                            div()
                                .w_full()
                                .font_family(mono_font)
                                .text_size(rt.fs(12.0))
                                .text_color(pal.text_sec)
                                .child(TextView::markdown(tv_id, escaped).selectable(true)),
                        ),
                )
            })
    }
}
