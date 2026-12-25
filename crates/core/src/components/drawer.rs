//! An edge-mounted floating surface built from ordinary elements.
use super::{overlay, Button, Component, LowerToTree, LoweringRegistry, ScrollArea, View};
pub use crate::headless::surface::{Edge, SnapPoint};
use mikui_runtime::{
    view_geometry::{ElementAttributes, Frameless, ViewGeometry},
    AppTree, ClassParseError, NodeId, TextVariant,
};
use mikui_style::drawer::{drawer, DrawerRecipe};

pub struct Drawer {
    trigger: Button,
    recipe: DrawerRecipe,
    title: String,
    description: String,
    edge: Edge,
    wide: Option<Edge>,
    handle: bool,
    mobile_handle: bool,
    modal: bool,
    outside: bool,
    stops: Vec<SnapPoint>,
    children: Vec<Box<dyn Component>>,
    footer: Vec<(Box<dyn Component>, bool)>,
    placeholder: bool,
    origin: crate::origin::Origin,
}

fn actionable(button: Button) -> Button {
    if button.on_press_handler().is_none() {
        button.on_press(|| {})
    } else {
        button
    }
}

impl Drawer {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(trigger: Button, title: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger: actionable(trigger),
            recipe: drawer(),
            title: title.into(),
            description: String::new(),
            edge: Edge::Bottom,
            wide: None,
            handle: false,
            mobile_handle: false,
            modal: true,
            outside: true,
            stops: vec![],
            children: vec![],
            footer: vec![],
            placeholder: false,
        }
    }
    pub fn recipe(mut self, recipe: DrawerRecipe) -> Self {
        self.recipe = recipe;
        self
    }
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = value.into();
        self
    }
    pub fn side(mut self, edge: Edge) -> Self {
        self.edge = edge;
        self
    }
    /// At the large-screen breakpoint the surface can move to another
    /// edge or become a centered, non-swipeable dialog.
    pub fn wide_side(mut self, edge: Edge) -> Self {
        self.wide = Some(edge);
        self
    }
    pub fn swipe_handle(mut self, show: bool) -> Self {
        self.handle = show;
        self
    }
    pub fn mobile_swipe_handle(mut self, show: bool) -> Self {
        self.mobile_handle = show;
        self
    }
    pub fn modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }
    pub fn dismiss_outside(mut self, dismiss: bool) -> Self {
        self.outside = dismiss;
        self
    }
    pub fn snap_points(mut self, points: impl IntoIterator<Item = SnapPoint>) -> Self {
        self.stops = points.into_iter().collect();
        self
    }
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }
    pub fn footer(mut self, child: impl Component + 'static) -> Self {
        self.footer.push((Box::new(child), false));
        self
    }
    pub fn close(mut self, button: Button) -> Self {
        self.footer.push((Box::new(actionable(button)), true));
        self
    }
    /// Include the muted empty body used when no content has been supplied.
    pub fn placeholder(mut self) -> Self {
        self.placeholder = true;
        self
    }
}
impl Component for Drawer {}
impl LowerToTree for Drawer {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let style = self.recipe;
        let root = tree.push_view(parent, style.root)?;
        tree.set_presentation(
            root,
            ElementAttributes(vec![("data-slot", "drawer".into())]),
        );
        let result = self.lower_parts(tree, root, registry);
        if result.is_err() {
            tree.remove_node(root);
        }
        result.map(|()| root)
    }
}
impl Drawer {
    fn lower_parts(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        let style = self.recipe;
        self.trigger.set_rounded(style.round_controls);
        let trigger = self.trigger.lower_to_tree(tree, root, registry)?;
        tree.set_presentation(
            trigger,
            ElementAttributes(vec![
                ("data-slot", "drawer-trigger".into()),
                ("aria-haspopup", "dialog".into()),
            ]),
        );
        let panel = tree.push_view(root, format!("hidden {}", style.panel))?;
        tree.set_presentation(
            panel,
            ElementAttributes(vec![
                ("data-slot", "drawer-content".into()),
                ("role", "dialog".into()),
                ("aria-label", self.title.clone()),
                ("aria-modal", self.modal.to_string()),
                ("tabindex", "-1".into()),
            ]),
        );
        if self.handle || self.mobile_handle {
            let row = tree.push_view(
                panel,
                if self.handle {
                    style.handle_row
                } else {
                    style.mobile_handle_row
                },
            )?;
            tree.set_presentation(
                row,
                ElementAttributes(vec![
                    ("data-overlay-swipe-handle", "".into()),
                    ("aria-hidden", "true".into()),
                    ("data-slot", "drawer-handle".into()),
                ]),
            );
            tree.set_presentation(
                row,
                ViewGeometry {
                    full_width: true,
                    ..Default::default()
                },
            );
            let handle = tree.push_view(row, style.handle)?;
            tree.set_presentation(
                handle,
                ViewGeometry {
                    full_width: true,
                    max_width: Some(style.handle_size.0),
                    height: Some(style.handle_size.1),
                    ..Default::default()
                },
            );
            tree.set_presentation(handle, style.handle_surface);
        }
        let header = tree.push_view(panel, style.header)?;
        tree.set_presentation(
            header,
            ElementAttributes(vec![("data-slot", "drawer-header".into())]),
        );
        let title = tree.push_text(header, &self.title, TextVariant::Body, style.title)?;
        tree.set_presentation(
            title,
            ElementAttributes(vec![
                ("data-slot", "drawer-title".into()),
                ("role", "heading".into()),
                ("aria-level", "2".into()),
            ]),
        );
        if !self.description.is_empty() {
            let description = tree.push_text(
                header,
                &self.description,
                TextVariant::Body,
                style.description,
            )?;
            tree.set_presentation(
                description,
                ElementAttributes(vec![("data-slot", "drawer-description".into())]),
            );
            tree.set_presentation(description, mikui_style::element::BalancedText::ALWAYS);
        }
        if self.children.is_empty() {
            let body = tree.push_view(panel, style.body)?;
            if self.placeholder {
                let placeholder = View::new()
                    .class(style.placeholder)
                    .lower_to_tree(tree, body, registry)?;
                tree.set_presentation(placeholder, style.placeholder_surface);
            }
        } else {
            let body = ScrollArea::new()
                .class(style.body)
                .lower_to_tree(tree, panel, registry)?;
            tree.set_presentation(body, Frameless);
            for item in &mut self.children {
                registry.lower(item.as_mut(), tree, body)?;
            }
        }
        let mut close = Vec::new();
        if !self.footer.is_empty() {
            let footer = tree.push_view(panel, style.footer)?;
            tree.set_presentation(
                footer,
                ElementAttributes(vec![("data-slot", "drawer-footer".into())]),
            );
            for (item, dismiss) in &mut self.footer {
                let any: &mut dyn std::any::Any = item.as_mut();
                if let Some(button) = any.downcast_mut::<Button>() {
                    button.set_rounded(style.round_controls);
                }
                let id = registry.lower(item.as_mut(), tree, footer)?;
                if matches!(
                    tree.get(id).map(|node| &node.kind),
                    Some(mikui_runtime::NodeKind::Button(_))
                ) {
                    tree.set_presentation(
                        id,
                        ViewGeometry {
                            full_width: true,
                            ..Default::default()
                        },
                    );
                }
                if *dismiss {
                    tree.set_presentation(
                        id,
                        ElementAttributes(vec![("data-slot", "drawer-close".into())]),
                    );
                    close.push(id);
                }
            }
        }
        overlay::bind(
            tree,
            root,
            overlay::Binding {
                trigger,
                panel,
                close,
                modal: self.modal,
                outside: self.outside,
                edge: self.edge,
                wide: self.wide,
                snaps: self.stops.clone(),
            },
            style.geometry,
        );
        Ok(())
    }
}

#[cfg(test)]
mod balance_tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::ButtonVariant;

    #[test]
    fn the_description_balances_its_lines() {
        let trigger = Button::new("Open").variant(ButtonVariant::Outline);
        let (tree, _) = Mikui::new()
            .child(Drawer::new(trigger, "Goal").description("Set your daily goal."))
            .into_parts();
        let balanced = tree.nodes().find_map(|node| match &node.kind {
            mikui_runtime::NodeKind::Text(text) if text.content == "Set your daily goal." => {
                tree.presentation::<mikui_style::element::BalancedText>(node.id)
            }
            _ => None,
        });
        assert_eq!(balanced, Some(&mikui_style::element::BalancedText::ALWAYS));
    }
}
