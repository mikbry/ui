//! Retained generic modal dialog with composed body and footer controls.
use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind, TextVariant};
use serde_json::json;

use super::{
    Button, ButtonIconPosition, ButtonSize, Component, LowerToTree, LoweringRegistry, ScrollArea,
    Text,
};

/// The maximum width of a modal's content panel in a viewport of 640 logical
/// pixels or more. A narrower viewport has no maximum: the panel keeps 16
/// pixels on each side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogWidth {
    /// 320 pixels.
    Small,
    /// 448 pixels.
    Medium,
    /// 384 pixels.
    #[default]
    Default,
}

/// A dismissible modal. Its body and footer use ordinary components and
/// remain mounted while the modal is closed.
pub struct Dialog {
    trigger: String,
    title: String,
    description: String,
    children: Vec<Box<dyn Component>>,
    footer: Vec<Button>,
    show_close: bool,
    scrollable: bool,
    footer_start: bool,
    width: DialogWidth,
    origin: crate::origin::Origin,
}

impl Dialog {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(trigger: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger: trigger.into(),
            title: title.into(),
            description: String::new(),
            children: Vec::new(),
            footer: Vec::new(),
            show_close: true,
            scrollable: false,
            footer_start: false,
            width: DialogWidth::Default,
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn width(mut self, width: DialogWidth) -> Self {
        self.width = width;
        self
    }

    pub fn show_close_button(mut self, show: bool) -> Self {
        self.show_close = show;
        self
    }

    /// Keep the title, description and footer in place while the body scrolls.
    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    pub fn footer_at_start(mut self, start: bool) -> Self {
        self.footer_start = start;
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    pub fn footer_button(mut self, button: Button) -> Self {
        self.footer.push(button);
        self
    }

    pub fn footer_close(mut self, button: Button) -> Self {
        let class = format!("{} dialog-dismiss", button.class_name());
        let button = if button.on_press_handler().is_none() {
            button.on_press(|| {})
        } else {
            button
        };
        self.footer.push(button.class(class));
        self
    }
}

impl Component for Dialog {}
impl LowerToTree for Dialog {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let root = tree.push_view(parent, "dialog-root")?;
        let result = self.lower_dialog(tree, root, registry);
        if result.is_err() {
            tree.remove_node(root);
        }
        result.map(|()| root)
    }
}

impl Dialog {
    fn lower_dialog(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        let width = match self.width {
            DialogWidth::Small => "small",
            DialogWidth::Medium => "medium",
            DialogWidth::Default => "default",
        };
        let trigger = tree.push_custom(
            root,
            "alert_dialog_trigger",
            json!({
                "dialog": true, "label": self.trigger, "title": self.title,
                "description": self.description, "open": false, "disabled": false,
                "panel_size": "default", "variant": ButtonVariant::Outline,
                "width": width, "close_button": self.show_close,
                "scrollable": self.scrollable, "footer_start": self.footer_start,
            }),
            "dialog-trigger",
        )?;
        let panel = tree.push_view(
            root,
            format!("alert-dialog-panel dialog-panel dialog-width-{width} hidden"),
        )?;
        super::alert_dialog::declare(tree, trigger, panel);
        tree.set_presentation(panel, mikui_runtime::view_geometry::OutOfFlow);
        tree.set_presentation(panel, mikui_style::element::Scrim::MODAL);
        tree.set_presentation(panel, mikui_style::modal::DIALOG.frame);
        let limit = match self.width {
            DialogWidth::Small => mikui_style::dialog::SMALL,
            DialogWidth::Medium => mikui_style::dialog::MEDIUM,
            DialogWidth::Default => mikui_style::dialog::DEFAULT,
        };
        tree.set_presentation(panel, mikui_runtime::view_geometry::InlineLimit(limit));
        Text::new(std::mem::take(&mut self.title))
            .variant(TextVariant::Heading2)
            .class("text-base leading-none font-medium dialog-title")
            .lower_to_tree(tree, panel, registry)?;
        let description = std::mem::take(&mut self.description);
        let class = if description.is_empty() {
            "hidden"
        } else {
            "text-sm text-muted-foreground dialog-description"
        };
        Text::new(description)
            .class(class)
            .lower_to_tree(tree, panel, registry)?;
        let body = if self.scrollable {
            let body = ScrollArea::new()
                .class("dialog-scroll-region px-4")
                .lower_to_tree(tree, panel, registry)?;
            tree.set_presentation(body, mikui_runtime::view_geometry::Frameless);
            body
        } else {
            tree.push_view(panel, "flex flex-col gap-3 dialog-body")?
        };
        for child in self.children.drain(..) {
            registry.lower_boxed(child, tree, body)?;
        }
        let footer_class = if self.footer_start {
            "dialog-footer dialog-footer-start flex flex-row gap-2"
        } else {
            "dialog-footer flex flex-row gap-2"
        };
        let footer = tree.push_view(panel, footer_class)?;
        if self.footer_start {
            tree.set_presentation(footer, mikui_runtime::view_geometry::AlignStart);
        }
        for mut button in self.footer.drain(..) {
            button.lower_to_tree(tree, footer, registry)?;
        }
        if self.show_close {
            Button::new("")
                .accessible_name("Close")
                .size(ButtonSize::IconSm)
                .variant(ButtonVariant::Ghost)
                .icon(
                    ButtonIconPosition::Start,
                    super::icon::glyph::cross_document(),
                )
                .class("dialog-corner-close dialog-dismiss")
                .on_press(|| {})
                .lower_to_tree(tree, panel, registry)?;
        }
        Ok(())
    }
}

pub fn is_dialog(tree: &AppTree, trigger: NodeId) -> bool {
    matches!(tree.get(trigger).map(|node| &node.kind), Some(NodeKind::Custom { type_name, props }) if type_name == "alert_dialog_trigger" && props["dialog"] == true)
}

pub fn panel(tree: &AppTree, trigger: NodeId) -> Option<NodeId> {
    let root = tree.get(trigger)?.parent?;
    is_dialog(tree, trigger)
        .then(|| tree.get(root)?.children.get(1).copied())
        .flatten()
}

/// A button closes only its own dialog.
pub fn dismisses(tree: &AppTree, trigger: NodeId, button: NodeId) -> bool {
    let Some(node) = tree.get(button) else {
        return false;
    };
    matches!(&node.kind, NodeKind::Button(props) if !props.disabled)
        && node
            .class
            .raw()
            .split_whitespace()
            .any(|token| token == "dialog-dismiss")
        && super::alert_dialog::trigger_for(tree, button) == Some(trigger)
}

/// Focus stops follow the retained body and footer. A control-free dialog
/// puts focus on the panel itself so Escape and Tab remain available.
pub fn focus_stops(tree: &AppTree, trigger: NodeId) -> Vec<NodeId> {
    let Some(panel) = panel(tree, trigger) else {
        return Vec::new();
    };
    let mut order = Vec::new();
    let mut pending = vec![panel];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else {
            continue;
        };
        if node.resolved.hidden {
            continue;
        }
        let enabled = match &node.kind {
            NodeKind::TextField(props) => !props.disabled,
            NodeKind::Button(props) => {
                !props.disabled
                    && (props.on_press.is_some()
                        || props
                            .details
                            .as_ref()
                            .is_some_and(|details| details.href.is_some()))
            }
            NodeKind::ScrollArea(_) => !node.children.is_empty(),
            NodeKind::Custom { .. } => super::overlay::focusable_custom(tree, node),
            NodeKind::View(_) => {
                super::overlay::owned_view(tree, id)
                    || tree
                        .presentation::<super::view_input::TabStopOnly>(id)
                        .is_some()
            }
            _ => false,
        };
        if enabled {
            order.push(id);
        }
        pending.extend(node.children.iter().rev());
    }
    if order.is_empty() {
        order.push(panel);
    }
    order
}
