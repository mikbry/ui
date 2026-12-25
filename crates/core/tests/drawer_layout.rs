//! A Drawer's parts in a panel that is too short, and one that changes edge.
use mikui_core::components::{drawer::Edge, overlay, Button, Drawer};
use mikui_core::prelude::*;
use mikui_layout::{LayoutResult, LeafMeasure, Measured, Point, Rect, Size};
use mikui_runtime::{view_geometry::ElementAttributes, ButtonVariant, NodeId, NodeKind};
use mikui_runtime::{ResolvedStyle, TextVariant};

/// Text is 20 high a line, a button 32.
struct Fixed;

impl LeafMeasure for Fixed {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(content.chars().count() as f32 * 8.0, 20.0)
    }
    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(label.chars().count() as f32 * 8.0 + 20.0, 32.0)
    }
    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(100.0, 32.0)
    }
}

struct Open {
    app: Mikui,
    panel: NodeId,
    layout: LayoutResult,
}

impl Open {
    /// The panel in a window of this width, `height` high or as its content.
    fn new(drawer: Drawer, window: f32, height: Option<f32>) -> Self {
        let mut app = Mikui::new().child(drawer);
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(tree, root).unwrap();
        let view = overlay::Bounds {
            x: 0.0,
            y: 0.0,
            width: window,
            height: 820.0,
        };
        overlay::activate(tree, trigger, view).unwrap();
        let size = Size::new(window, 820.0);
        let mut layout = mikui_layout::compute_layout(app.tree(), size, &Fixed);
        let height = height.unwrap_or_else(|| {
            mikui_layout::measure_fixed_height(app.tree(), &Fixed, window, panel, 400.0)
        });
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(400.0, height));
        layout.insert_fixed(app.tree(), &Fixed, window, panel, rect);
        Self { app, panel, layout }
    }

    fn slot(&self, slot: &str) -> Rect {
        let tree = self.app.tree();
        let node = tree.nodes().find(|node| {
            tree.presentation::<ElementAttributes>(node.id)
                .is_some_and(|given| given.0.iter().any(|(k, v)| *k == "data-slot" && v == slot))
        });
        self.layout.get(node.unwrap().id).unwrap()
    }
}

fn drawer() -> Drawer {
    Drawer::new(Button::new("Open"), "Title")
        .placeholder()
        .close(Button::new("Done"))
}

#[test]
fn a_short_panel_takes_height_from_the_placeholder_and_keeps_its_footer() {
    let tall = Open::new(drawer(), 640.0, None);
    assert_eq!(tall.slot("drawer-placeholder").size.height, 320.0);
    let full = tall.layout.get(tall.panel).unwrap().size.height;
    let ratio = || drawer().placeholder_ratio(1, 1);
    for (open, height) in [
        (Open::new(drawer(), 640.0, Some(248.0)), 248.0),
        (Open::new(drawer(), 800.0, Some(248.0)), 248.0),
        (Open::new(ratio(), 640.0, Some(248.0)), 248.0),
    ] {
        let close = open.slot("drawer-close");
        // The footer's padding and the panel's border are below it.
        assert_eq!(close.origin.y + close.size.height, height - 17.0);
        let placeholder = open.slot("drawer-placeholder");
        assert_eq!(placeholder.size.height, 320.0 - (full - height));
        assert!(placeholder.origin.y + placeholder.size.height <= close.origin.y);
    }
}

#[test]
fn a_side_panel_that_moves_to_the_bottom_keeps_its_placeholder() {
    for wide in [Edge::Bottom, Edge::Center] {
        let moving = || drawer().side(Edge::Left).wide_side(wide);
        let side = Open::new(moving(), 640.0, Some(804.0));
        assert!(side.slot("drawer-placeholder").size.height > 600.0);
        let moved = Open::new(moving(), 900.0, None);
        assert_eq!(moved.slot("drawer-placeholder").size.height, 320.0);
    }
    let moved = Open::new(drawer().wide_side(Edge::Right), 900.0, Some(804.0));
    assert!(moved.slot("drawer-placeholder").size.height > 600.0);
}

#[test]
fn a_drawer_in_a_footer_keeps_the_classes_of_its_own_root() {
    let mut recipe = mikui_style::drawer::drawer();
    recipe.root = "flex flex-col items-center p-4";
    let inner = Drawer::new(Button::new("More"), "Inner").recipe(recipe);
    let open = Open::new(
        Drawer::new(Button::new("Open"), "Outer").footer(inner),
        640.0,
        None,
    );
    let tree = open.app.tree();
    let more = tree
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(p) if p.label == "More"))
        .unwrap();
    // The panel's border, the footer's padding and the root's.
    let rect = open.layout.get(more.id).unwrap();
    assert_eq!((rect.origin.x, rect.size.width), (33.0, 334.0));
}
