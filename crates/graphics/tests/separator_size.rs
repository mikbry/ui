//! A painted `Separator` is as long as its column is wide, or its row high.
use std::collections::HashMap;

use mikui_core::components::{Mikui, Separator, SeparatorOrientation, Text, View};
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::scene::Primitive;
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::Size;
use mikui_graphics::walker::{walk_app_tree, WalkOptions};
use mikui_graphics::BlendSpace;
use mikui_text::BitmapTextSystem;

/// The painted quads and the box of the view around them, as x, y, width and
/// height from that box's corner.
fn painted(view: View) -> (Vec<[f32; 4]>, [f32; 2]) {
    let (tree, _) = Mikui::new().child(view).into_parts();
    let offsets = HashMap::new();
    let text = BitmapTextSystem;
    let options = WalkOptions {
        viewport: Size::new(800.0, 400.0),
        theme: WgpuTheme::default(),
        text_system: &text,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    let walked = walk_app_tree(&tree, &WgpuRendererRegistry::with_defaults(), &options).unwrap();
    let outer = tree.get(tree.root()).unwrap().children[0];
    let outer = walked
        .layouts
        .iter()
        .find(|layout| layout.node == outer)
        .expect("laid out")
        .rect;
    let quads = walked
        .scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) => Some([
                quad.rect.origin.x - outer.origin.x,
                quad.rect.origin.y - outer.origin.y,
                quad.rect.size.width,
                quad.rect.size.height,
            ]),
            _ => None,
        })
        .collect();
    (quads, [outer.size.width, outer.size.height])
}

fn upright() -> Separator {
    Separator::new().orientation(SeparatorOrientation::Vertical)
}

#[test]
fn a_horizontal_one_is_painted_across_its_column() {
    let (quads, outer) = painted(
        View::new()
            .class("flex flex-col max-w-96")
            .child(Text::new("above"))
            .child(Separator::new())
            .child(Text::new("below")),
    );
    assert_eq!(outer[0], 384.0);
    let [x, _, width, height] = quads[0];
    assert_eq!((quads.len(), x, width, height), (1, 0.0, 384.0, 1.0));
}

#[test]
fn one_that_lies_on_half_a_pixel_is_painted_on_the_next_whole_one() {
    // 1 px in the middle of 40 px lies at 19.5; a browser paints it at 20.
    let (quads, _) = painted(
        View::new()
            .class("flex flex-col justify-center h-10 w-96")
            .child(Separator::new()),
    );
    assert_eq!(quads, [[0.0, 20.0, 384.0, 1.0]]);
}

#[test]
fn a_vertical_one_is_painted_over_the_height_of_its_row() {
    for (class, height) in [("flex h-5 items-center", 20.0), ("flex items-center", 40.0)] {
        let (quads, outer) = painted(
            View::new()
                .class(class)
                .child(View::new().class(if height > 20.0 { "w-4 h-10" } else { "w-4 h-4" }))
                .child(upright()),
        );
        assert_eq!(outer[1], height, "{class}");
        let [_, y, width, painted] = quads[0];
        assert_eq!(
            (quads.len(), y, width, painted),
            (1, 0.0, 1.0, height),
            "{class}"
        );
    }
}

#[test]
fn a_capped_vertical_one_is_painted_within_the_cap() {
    // class, `max-h-*` of the separator, then y and height of it and of the
    // box beside it.
    for (class, sep, separator, beside) in [
        (
            "flex h-10 items-center",
            "max-h-4",
            Some([0.0, 16.0]),
            [10.0, 20.0],
        ),
        ("flex flex-col h-40 max-h-10", "", None, [0.0, 20.0]),
        (
            "flex flex-wrap h-40 max-h-10",
            "",
            Some([0.0, 40.0]),
            [0.0, 20.0],
        ),
        (
            "flex flex-wrap items-center h-40 max-h-10",
            "",
            Some([0.0, 40.0]),
            [10.0, 20.0],
        ),
    ] {
        let line = upright().class(sep);
        let other = View::new().class("w-4 h-5 bg-muted");
        // In a column the box follows the separator.
        let view = View::new().class(class);
        let view = if class.contains("flex-col") {
            view.child(line).child(other)
        } else {
            view.child(other).child(line)
        };
        let (quads, outer) = painted(view);
        assert_eq!(outer[1], 40.0, "{class}");
        let spans = |wide: f32| -> Vec<[f32; 2]> {
            quads
                .iter()
                .filter(|quad| quad[2] == wide)
                .map(|quad| [quad[1], quad[3]])
                .collect()
        };
        assert_eq!(spans(1.0), Vec::from_iter(separator), "{class}");
        assert_eq!(spans(16.0), [beside], "{class}");
    }
}
