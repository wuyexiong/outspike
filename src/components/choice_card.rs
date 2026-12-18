use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Disableable, Selectable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, Interactivity, IntoElement,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Toggled, Window,
};
use std::rc::Rc;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Controlled semantic radio-card built on `gpui_kit::base::Button` for Appearance pickers
/// (mode thumbnails, theme swatches, and macOS application icon cards).
///
/// Stacks children vertically at full card width while preserving keyboard focus, activation,
/// accessibility role (`Role::RadioButton`), and `TestSupportExt` lookup in headless UI tests.
#[derive(IntoElement)]
pub struct ChoiceCard {
    base: BaseButton,
    selected: bool,
    disabled: bool,
    label: SharedString,
    children: Vec<AnyElement>,
    on_click: Option<ClickHandler>,
}

impl ChoiceCard {
    pub fn new(id: impl Into<ElementId>, accessibility_label: impl Into<SharedString>) -> Self {
        Self {
            base: BaseButton::new(id)
                .flex_col()
                .items_stretch()
                .justify_start(),
            selected: false,
            disabled: false,
            label: accessibility_label.into(),
            children: Vec::new(),
            on_click: None,
        }
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Selectable for ChoiceCard {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl Disableable for ChoiceCard {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Styled for ChoiceCard {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for ChoiceCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl InteractiveElement for ChoiceCard {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for ChoiceCard {}

impl RenderOnce for ChoiceCard {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let selected = self.selected;
        self.base
            .role(Role::RadioButton)
            .selected(selected)
            .disabled(self.disabled)
            .accessibility_label(self.label)
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .aria_selected(selected)
            .children(self.children)
            .when_some(self.on_click, |card, handler| {
                card.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}
