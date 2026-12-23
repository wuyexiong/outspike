use crate::theme::{OutspikePalette, pill_radius, scaled_f32};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Styled as _, TestSupportExt as _, Window, div, px,
};

/// Compact, reusable Zero-Emoji validation/error banner for modal dialogs and forms.
///
/// Uses `OutspikePalette::current(cx)` (`pal.bg_elevated` fill + `pal.hot` border/text)
/// so dialog validation feedback stays consistent across all 22 dual-mode themes and
/// honors the Zero-Green / Zero-Emoji workspace invariants.
#[derive(IntoElement)]
pub struct DialogErrorBanner {
    id: Option<ElementId>,
    message: SharedString,
}

impl DialogErrorBanner {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
}

impl RenderOnce for DialogErrorBanner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let r_pill = pill_radius(4.0, cx);
        let fs_err = scaled_f32(11.4, cx);

        let base = h_flex()
            .w_full()
            .items_center()
            .gap_1p5()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(r_pill)
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.hot)
            .text_size(fs_err)
            .text_color(pal.hot)
            .child(Icon::new(IconName::TriangleAlert).size(px(13.0)))
            .child(div().flex_1().child(self.message));

        if let Some(id) = self.id {
            base.id(id).test_support().into_any_element()
        } else {
            base.into_any_element()
        }
    }
}
