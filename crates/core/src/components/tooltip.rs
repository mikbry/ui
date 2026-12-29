//! Tooltip schema shared with the existing WGPU atom: controlled by its host, or
//! attached to a button.

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};

use super::{overlay, Button, Component, KbdGroup, LowerToTree, LoweringRegistry};
use crate::geometry::{Point, Rect, Size};
use crate::headless::TooltipState;
use crate::overlay::{place_anchored, Anchor, Side};

/// A tooltip with a trigger shows and places itself.
const AUTOMATIC: Facts = Facts {
    own_props: &[
        "visible",
        "anchor_x",
        "anchor_y",
        "anchor_width",
        "anchor_height",
    ],
    ..Facts::NONE
};

/// A floating description. Attached to a button with [`Tooltip::trigger`], it
/// opens on that button's hover and focus in the DOM and Graphics renderers.
/// Without a trigger it is controlled: the host owns the anchor and
/// [`TooltipState`], publishes visibility with [`update`], and places this node
/// last for WGPU paint order. The description never takes focus or handles
/// pointer input itself.
pub struct Tooltip {
    props: Value,
    class: String,
    trigger: Option<Button>,
    origin: crate::origin::Origin,
}

/// A keyboard hint attached to a focusable control.
pub struct ShortcutTooltip {
    trigger: Button,
    caption: String,
    keys: Option<KbdGroup>,
    origin: crate::origin::Origin,
}

impl Component for ShortcutTooltip {}

impl LowerToTree for ShortcutTooltip {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        use mikui_runtime::view_geometry::{ElementAttributes, InlinePadding, ViewGeometry};

        let recipe = mikui_style::tooltip::tooltip();
        let root = tree.push_view(parent, recipe.root)?;
        let result = (|| {
            tree.set_presentation(
                root,
                ElementAttributes(vec![
                    ("data-slot", "tooltip".into()),
                    ("data-group-member", String::new()),
                ]),
            );
            let control = self.trigger.lower_to_tree(tree, root, registry)?;
            let mut attrs = tree
                .presentation::<ElementAttributes>(control)
                .cloned()
                .unwrap_or_default()
                .0;
            attrs.retain(|(key, _)| !matches!(*key, "data-slot" | "tabindex"));
            attrs.push(("data-slot", "tooltip-trigger".into()));
            if matches!(tree.get(control).map(|node| &node.kind), Some(NodeKind::Button(props)) if !props.disabled)
            {
                attrs.push(("tabindex", "0".into()));
            }
            tree.set_presentation(control, ElementAttributes(attrs));
            let panel = tree.push_view(root, format!("hidden {}", recipe.panel))?;
            tree.set_presentation(
                panel,
                ElementAttributes(vec![
                    ("data-slot", "tooltip-content".into()),
                    ("role", "tooltip".into()),
                ]),
            );
            tree.set_presentation(panel, recipe.surface);
            tree.set_presentation(panel, recipe.foreground);
            tree.set_presentation(
                panel,
                ViewGeometry {
                    padding: Some(recipe.padding),
                    gap: Some(recipe.gap),
                    ..Default::default()
                },
            );
            tree.set_presentation(
                panel,
                InlinePadding {
                    start: recipe.caption_padding,
                    end: if self.keys.is_some() {
                        recipe.padding
                    } else {
                        recipe.caption_padding
                    },
                },
            );
            tree.push_text(
                panel,
                &self.caption,
                mikui_runtime::TextVariant::Body,
                recipe.caption,
            )?;
            if let Some(keys) = self.keys.as_mut() {
                keys.lower_to_tree(tree, panel, registry)?;
            }
            overlay::bind_anchor(
                tree,
                root,
                control,
                panel,
                overlay::AnchorSpec {
                    nested: false,
                    end: false,
                    rtl: false,
                    width: recipe.max_width,
                    height: f32::INFINITY,
                    gap: recipe.offset,
                    inset: recipe.inset,
                    radius: recipe.surface.radius,
                    focus: None,
                    outputs: vec![control, panel],
                    placement: Some(overlay::AnchorPlacement {
                        side: overlay::AnchorSide::Top,
                        align_offset: 0.0,
                        auto_height: true,
                        auto_width: true,
                    }),
                },
            );
            overlay::bind_hover_anchor(
                tree,
                control,
                crate::headless::preview::Timing::description(),
            );
            Ok(root)
        })();
        if result.is_err() {
            tree.remove_node(root);
        }
        result
    }
}

impl Tooltip {
    /// Compose an anchored description with a shortcut on an inverse surface.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn shortcut(
        trigger: Button,
        caption: impl Into<String>,
        keys: KbdGroup,
    ) -> ShortcutTooltip {
        ShortcutTooltip {
            origin: crate::origin::Origin::caller(),
            trigger,
            caption: caption.into(),
            keys: Some(keys.inverted()),
        }
    }

    /// A timed description for a button with no keyboard shortcut.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn description(trigger: Button, caption: impl Into<String>) -> ShortcutTooltip {
        ShortcutTooltip {
            origin: crate::origin::Origin::caller(),
            trigger,
            caption: caption.into(),
            keys: None,
        }
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            props: json!({"content": content.into(), "visible": false}),
            class: String::new(),
            trigger: None,
        }
    }

    /// Attach this description to a button, using ordinary pointer and
    /// keyboard focus for tooltip visibility.
    pub fn trigger(mut self, button: Button) -> Self {
        self.trigger = Some(button);
        self.props["automatic"] = json!(true);
        self
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.props["visible"] = json!(visible);
        self
    }

    pub fn anchor(mut self, anchor: Rect) -> Self {
        write_anchor(&mut self.props, anchor);
        self
    }

    pub fn content_size(mut self, size: Size) -> Self {
        self.props["content_width"] = json!(size.width);
        self.props["content_height"] = json!(size.height);
        self
    }

    pub fn placement(mut self, side: Side) -> Self {
        self.props["placement"] = json!(match side {
            Side::Top => "top",
            Side::Bottom => "bottom",
            Side::Left => "left",
            Side::Right => "right",
        });
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.props["gap"] = json!(gap);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Tooltip {}

impl LowerToTree for Tooltip {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        if let Some(mut trigger) = self.trigger.take() {
            let root = tree.push_view(parent, "flex flex-col")?;
            let result = (|| {
                trigger.lower_to_tree(tree, root, registry)?;
                let id = tree.push_custom(
                    root,
                    "tooltip",
                    self.props.clone(),
                    std::mem::take(&mut self.class),
                )?;
                tree.set_facts(id, &AUTOMATIC);
                Ok(root)
            })();
            if result.is_err() {
                tree.remove_node(root);
            }
            return result;
        }
        tree.push_custom(
            parent,
            "tooltip",
            self.props.clone(),
            std::mem::take(&mut self.class),
        )
    }
}

/// Publish host interaction state without losing placement or extension props.
/// A removed/recycled row's generational node ID is safely ignored.
pub fn update(tree: &mut AppTree, id: NodeId, state: &TooltipState, anchor: Rect) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return false;
    };
    if type_name != "tooltip" {
        return false;
    }
    let mut props = props.clone();
    props["visible"] = json!(state.is_visible());
    write_anchor(&mut props, anchor);
    tree.set_custom_props(id, &props)
}

/// The automatic description associated with a wrapper's button and bubble.
pub fn automatic(tree: &AppTree, wrapper: NodeId) -> Option<(NodeId, NodeId, &Value)> {
    let &[trigger, tooltip] = tree.get(wrapper)?.children.as_slice() else {
        return None;
    };
    if !matches!(&tree.get(trigger)?.kind, NodeKind::Button(props) if !props.disabled) {
        return None;
    }
    let NodeKind::Custom { type_name, props } = &tree.get(tooltip)?.kind else {
        return None;
    };
    (type_name == "tooltip" && props["automatic"] == true).then_some((trigger, tooltip, props))
}

/// Resolve the automatic description for a focused or hovered control.
pub fn for_trigger(tree: &AppTree, trigger: NodeId) -> Option<&Value> {
    let (owned_trigger, _, props) = automatic(tree, tree.get(trigger)?.parent?)?;
    (owned_trigger == trigger).then_some(props)
}

pub fn write_anchor(props: &mut Value, anchor: Rect) {
    props["anchor_x"] = json!(anchor.origin.x);
    props["anchor_y"] = json!(anchor.origin.y);
    props["anchor_width"] = json!(anchor.size.width);
    props["anchor_height"] = json!(anchor.size.height);
}

/// Placement defaults match WGPU's original `TooltipRenderer` schema.
pub fn rect(props: &Value, fallback: Point, viewport: Size) -> Rect {
    let num = |key: &str, default| {
        props
            .get(key)
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    };
    let anchor = Rect::new(
        Point::new(num("anchor_x", fallback.x), num("anchor_y", fallback.y)),
        Size::new(num("anchor_width", 0.0), num("anchor_height", 0.0)),
    );
    let size = Size::new(num("content_width", 80.0), num("content_height", 22.0));
    let side = match props.get("placement").and_then(Value::as_str) {
        Some("bottom") => Side::Bottom,
        Some("left") => Side::Left,
        Some("right") => Side::Right,
        _ => Side::Top,
    };
    place_anchored(
        Anchor::Element(anchor),
        size,
        side,
        num("gap", 6.0),
        viewport,
    )
}

pub fn visible(props: &Value) -> bool {
    props
        .get("visible")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub fn content(props: &Value) -> &str {
    props.get("content").and_then(Value::as_str).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    #[test]
    fn a_caption_stands_further_from_its_edge_than_keys_do() {
        use mikui_runtime::view_geometry::InlinePadding;

        let save = || Button::new("Save");
        for (hint, end) in [
            (
                Tooltip::shortcut(save(), "Save", KbdGroup::new().key("S")),
                6,
            ),
            (Tooltip::description(save(), "Save"), 12),
        ] {
            let app = Mikui::new().child(hint);
            let tree = app.tree();
            let root = tree.get(tree.root()).unwrap().children[0];
            let panel = tree.get(root).unwrap().children[1];
            assert_eq!(
                tree.presentation::<InlinePadding>(panel),
                Some(&InlinePadding { start: 12, end })
            );
        }
    }

    #[test]
    fn shared_builder_preserves_the_existing_controlled_wgpu_schema() {
        let mut app = Mikui::new().child(Tooltip::new("Save").gap(9.0));
        let id = app.tree().get(app.tree().root()).unwrap().children[0];
        let mut state = TooltipState::new();
        state.set_focused(true);
        let anchor = Rect::new(Point::new(5.0, 2.0), Size::new(40.0, 20.0));
        update(app.tree_mut(), id, &state, anchor);
        let NodeKind::Custom { type_name, props } = &app.tree().get(id).unwrap().kind else {
            panic!()
        };
        assert_eq!(type_name, "tooltip");
        assert!(visible(props));
        assert_eq!(content(props), "Save");
        assert_eq!(props["gap"], 9.0);
        let placed = rect(props, Point::new(0.0, 0.0), Size::new(400.0, 300.0));
        assert_eq!(placed.origin, Point::new(0.0, 31.0));
        assert_eq!(placed.size, Size::new(80.0, 22.0));
        state.dismiss();
        update(app.tree_mut(), id, &state, anchor);
        let NodeKind::Custom { props, .. } = &app.tree().get(id).unwrap().kind else {
            panic!()
        };
        assert!(!visible(props));
        assert!(!update(
            app.tree_mut(),
            NodeId::from_raw(id.index(), id.generation() + 1),
            &state,
            anchor
        ));
    }
}
