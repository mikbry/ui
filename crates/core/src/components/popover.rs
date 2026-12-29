//! A non-modal, anchored panel containing ordinary component children.
use super::{Button, Component, LowerToTree, LoweringRegistry, Text};
use crate::{
    components::overlay::{AnchorAlign, PanelPosition},
    geometry::{Point, Rect, Size},
    headless::{ButtonVariant, TextVariant},
    overlay::{place_anchored, Anchor, OverlayBinding, OverlayStack, PopoverState, Side},
};
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

mod content;
pub mod layout;
pub use content::{PopoverAlign, PopoverContent};

pub const TYPE_NAME: &str = "popover";

/// The trigger stays in flow. The panel and its controls stay mounted across
/// open/close so editing and callbacks use the same nodes as ordinary forms.
pub struct Popover {
    trigger: Button,
    title: String,
    class: String,
    children: Vec<Box<dyn Component>>,
    origin: crate::origin::Origin,
}

impl Popover {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(trigger: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger: Button::new(trigger).variant(ButtonVariant::Outline),
            title: title.into(),
            class: String::new(),
            children: Vec::new(),
        }
    }

    /// Compose an anchored, non-modal panel with an ordinary Button trigger.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_trigger(trigger: Button) -> PopoverContent {
        PopoverContent::new(trigger)
    }

    /// Use a styled or icon-only button for the trigger.
    pub fn trigger_button(mut self, trigger: Button) -> Self {
        self.trigger = trigger;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }
}

impl Component for Popover {}

impl LowerToTree for Popover {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let root = tree.push_view(parent, std::mem::take(&mut self.class))?;
        let result = tree.with_owned_actions(root, |tree| {
            let mut trigger = std::mem::replace(&mut self.trigger, Button::new(""));
            if trigger.on_press_handler().is_none() {
                trigger = trigger.on_press(|| {});
            }
            trigger.lower_to_tree(tree, root, registry)?;
            let panel = tree.push_custom(root, TYPE_NAME, json!({"label": self.title}), "")?;
            let body = tree.push_card(panel, "flex flex-col gap-2 p-4")?;
            Text::new(std::mem::take(&mut self.title))
                .variant(TextVariant::Heading3)
                .lower_to_tree(tree, body, registry)?;
            for child in std::mem::take(&mut self.children) {
                registry.lower_boxed(child, tree, body)?;
            }
            Ok(root)
        });
        if result.is_err() {
            tree.remove_node(root);
        }
        result
    }
}

/// Resolve only the fixed trigger/panel pair produced by the builder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub trigger: NodeId,
    pub panel: NodeId,
    pub body: NodeId,
}

impl Parts {
    pub fn for_trigger(tree: &AppTree, trigger: NodeId) -> Option<Self> {
        let button = tree.get(trigger)?;
        if !matches!(&button.kind, NodeKind::Button(b)
            if !b.disabled && b.on_press.is_some_and(|action| tree.actions().contains(action)))
        {
            return None;
        }
        let &[first, panel] = tree.get(button.parent?)?.children.as_slice() else {
            return None;
        };
        let node = tree.get(panel)?;
        if first != trigger
            || !matches!(&node.kind, NodeKind::Custom {type_name, ..} if type_name == TYPE_NAME)
        {
            return None;
        }
        let &[body] = node.children.as_slice() else {
            return None;
        };
        matches!(tree.get(body)?.kind, NodeKind::Card(_)).then_some(Self {
            trigger,
            panel,
            body,
        })
    }

    pub fn contains(self, tree: &AppTree, mut id: NodeId) -> bool {
        while let Some(node) = tree.get(id) {
            if id == self.panel {
                return true;
            }
            let Some(parent) = node.parent else { break };
            id = parent;
        }
        false
    }
}

/// Stack local to one retained projection. No application closures are held
/// here. A new tree can reuse every arena index and generation.
#[derive(Default)]
pub struct Popovers {
    tree: std::sync::Weak<()>,
    layers: Vec<(Parts, PopoverState)>,
    stack: OverlayStack,
}

impl Popovers {
    pub fn open(&mut self, tree: &AppTree, parts: Parts) {
        self.reconcile(tree);
        if self.layers.iter().any(|(p, _)| *p == parts) {
            return;
        }
        self.tree = tree.identity();
        let mut state = PopoverState::new();
        OverlayBinding::new(parts.panel, parts.trigger).open_popover(
            &mut self.stack,
            &mut state,
            Rect::default(),
            vec![parts.trigger, parts.panel],
        );
        self.layers.push((parts, state));
    }

    pub fn panels(&self) -> impl Iterator<Item = Parts> + '_ {
        self.layers
            .iter()
            .filter(|(_, state)| state.is_open())
            .map(|(p, _)| *p)
    }

    /// Mounted children of a closed panel cannot retain keyboard or IME focus.
    pub fn hidden_by_panel(&self, tree: &AppTree, mut id: NodeId) -> bool {
        while let Some(node) = tree.get(id) {
            if matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == TYPE_NAME)
                && !self.panels().any(|parts| parts.panel == id)
            {
                return true;
            }
            let Some(parent) = node.parent else { break };
            id = parent;
        }
        false
    }

    pub fn top(&self) -> Option<Parts> {
        let (parts, state) = self.layers.last()?;
        (state.is_open() && self.stack.top_node() == Some(parts.panel)).then_some(*parts)
    }

    /// Update the interactive surface after clipping to this frame's viewport.
    pub fn set_bounds(&mut self, bounds: Rect) {
        self.stack.set_top_rect(bounds);
    }

    pub fn outside(&self, point: crate::geometry::Point, hit: Option<NodeId>) -> bool {
        self.stack.outside_press_dismisses(point, hit)
    }

    pub fn close(&mut self) -> Option<NodeId> {
        let parts = self.top()?;
        if self.stack.escape_target() != Some(parts.panel) {
            return None;
        }
        let (_, mut state) = self.layers.pop()?;
        state.close();
        self.stack.pop()?.trigger
    }

    pub fn reconcile(&mut self, tree: &AppTree) {
        let valid = self
            .layers
            .iter()
            .take_while(|(parts, _)| {
                self.tree.ptr_eq(&tree.identity())
                    && Parts::for_trigger(tree, parts.trigger) == Some(*parts)
            })
            .count();
        while self.layers.len() > valid {
            self.close();
        }
    }
}

/// A popup's panel below its trigger, centred, by the shared collision rule.
pub fn place_popup(anchor: Rect, size: Size, viewport: Size, gap: f32) -> Rect {
    let mut position = PanelPosition::new(Side::Bottom, AnchorAlign::Center, gap);
    position.fallback_axis = true;
    let size = Size::new(
        size.width.min(viewport.width),
        size.height.min(viewport.height),
    );
    let frame = Rect::new(Point::ZERO, viewport);
    position.place(anchor, size, frame).rect_inside(frame)
}

/// Match the catalogue's bottom/center placement, flipping before clamping.
pub fn place(anchor: Rect, size: Size, viewport: Size, gap: f32) -> Rect {
    place_anchored(
        Anchor::Element(anchor),
        Size::new(
            size.width.min(viewport.width),
            size.height.min(viewport.height),
        ),
        Side::Bottom,
        gap,
        viewport,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{Checkbox, Mikui},
        geometry::Point,
    };
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn a_popup_too_big_for_the_edge_padding_stays_in_the_window() {
        let place = |trigger: (f32, f32), panel: (f32, f32), window: (f32, f32)| {
            let anchor = Rect::new(Point::new(trigger.0, trigger.1), Size::new(95., 22.));
            let rect = place_popup(
                anchor,
                Size::new(panel.0, panel.1),
                Size::new(window.0, window.1),
                4.,
            );
            (rect.origin.x, rect.origin.y)
        };
        // With room, the reference's five pixels from the edge.
        assert_eq!(place((41., 319.), (288., 252.), (985., 660.)), (5., 345.));
        // As wide as the window: from edge to edge.
        assert_eq!(place((25., 99.), (245., 276.), (245., 660.)), (0., 125.));
        // Nearly as wide: inside, with what is left of the padding.
        assert_eq!(place((25., 99.), (240., 276.), (245., 660.)), (5., 125.));
        assert_eq!(place((25., 99.), (243., 276.), (245., 660.)), (2., 125.));
        // As tall as the window.
        assert_eq!(place((400., 99.), (100., 300.), (985., 300.)).1, 0.);
    }

    #[test]
    fn child_actions_survive_dismissal_and_retire_with_the_preview() {
        let seen = Rc::new(Cell::new(false));
        let capture = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Popover::new("Show", "Settings")
                .child(Checkbox::new().on_change(move |on| capture.set(on))),
        );
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let parts = Parts::for_trigger(tree, tree.get(root).unwrap().children[0]).unwrap();
        let checkbox = tree.get(parts.body).unwrap().children[1];
        let mut owner = Popovers::default();
        for _ in 0..2 {
            owner.open(tree, parts);
            owner.open(tree, parts);
            assert_eq!(owner.panels().count(), 1);
            assert_eq!(owner.close(), Some(parts.trigger));
        }
        let action = crate::components::checkbox::activate(tree, checkbox).unwrap();
        tree.actions().fire(action);
        assert!(seen.get());
        owner.open(tree, parts);
        tree.remove_node(root);
        owner.reconcile(tree);
        assert_eq!(owner.top(), None);
        assert!(tree.actions().get(action).is_none());
        assert_eq!(Rc::strong_count(&seen), 1);
    }

    #[test]
    fn retiring_a_nested_popover_preserves_live_sibling_and_parent_actions() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let registry = LoweringRegistry::default();
        let calls = Rc::new(Cell::new(0));
        let control = || {
            let calls = Rc::clone(&calls);
            Checkbox::new().on_change(move |_| calls.set(calls.get() + 1))
        };
        let outer = Popover::new("Show", "Settings")
            .child(Popover::new("More", "Extra").child(control()))
            .child(control())
            .lower_to_tree(&mut tree, root, &registry)
            .unwrap();
        let parts = |tree: &AppTree, root| {
            Parts::for_trigger(tree, tree.get(root).unwrap().children[0]).unwrap()
        };
        let parent = parts(&tree, outer);
        let nested = tree.get(parent.body).unwrap().children[1];
        let inner = parts(&tree, nested);
        let mut owner = Popovers::default();
        owner.open(&tree, parent);
        owner.open(&tree, inner);
        let activate = |tree: &mut AppTree, body, index: usize| {
            let id = tree.get(body).unwrap().children[index];
            crate::components::checkbox::activate(tree, id).unwrap()
        };
        let stale = activate(&mut tree, inner.body, 1);
        let live = activate(&mut tree, parent.body, 2);
        tree.remove_node(nested);
        owner.reconcile(&tree);
        assert_eq!(owner.top(), Some(parent));
        assert!(!tree.actions().contains(stale));

        let sibling = Popover::new("Other", "Options")
            .child(control())
            .lower_to_tree(&mut tree, root, &registry)
            .unwrap();
        let other = parts(&tree, sibling);
        let fresh = activate(&mut tree, other.body, 1);
        tree.actions().fire(stale);
        tree.actions().fire(live);
        assert_eq!(calls.get(), 1);
        tree.remove_node(outer);
        assert!(!tree.actions().contains(live));
        tree.actions().fire(fresh);
        assert_eq!(calls.get(), 2);
        tree.remove_node(sibling);
        assert_eq!(Rc::strong_count(&calls), 1);
    }

    #[test]
    fn failed_nested_lowering_releases_custom_actions_and_partial_nodes() {
        struct Unknown;
        impl Component for Unknown {}
        let mut tree = AppTree::new();
        let root = tree.root();
        let capture = Rc::new(());
        let observer = Rc::downgrade(&capture);
        let mut popup = Popover::new("Show", "Settings").child(
            Popover::new("More", "Extra")
                .child(Checkbox::new().on_change(move |_| {
                    let _ = &capture;
                }))
                .child(Unknown),
        );
        assert!(popup
            .lower_to_tree(&mut tree, root, &LoweringRegistry::default())
            .is_err());
        assert!(tree.get(root).unwrap().children.is_empty());
        assert!(observer.upgrade().is_none());
    }

    #[test]
    fn placement_flips_and_bounds_oversized_content() {
        let trigger = Rect::new(Point::new(90.0, 80.0), Size::new(10.0, 12.0));
        let viewport = Size::new(100.0, 100.0);
        let panel = place(trigger, Size::new(60.0, 40.0), viewport, 4.0);
        assert_eq!(panel.right(), 100.0);
        assert_eq!(panel.bottom(), 76.0);
        assert_eq!(
            place(trigger, Size::new(288.0, 250.0), viewport, 4.0),
            Rect::new(Point::ZERO, viewport)
        );
    }
}
