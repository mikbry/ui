//! A container's text size reaches its plain texts, as in a browser.
use std::collections::HashMap;

use mikui_core::components::{Mikui, Text, View};
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::scene::Primitive;
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::Size;
use mikui_graphics::walker::{walk_app_tree, WalkOptions};
use mikui_graphics::BlendSpace;
use mikui_text::BitmapTextSystem;

#[test]
fn a_sized_view_sets_the_size_and_line_of_its_texts() {
    let (tree, _) = Mikui::new()
        .child(
            View::new()
                .class("flex flex-col text-sm")
                .child(Text::new("plain"))
                .child(Text::new("small").class("text-xs"))
                .child(Text::new("tight").class("leading-none")),
        )
        .into_parts();
    let offsets = HashMap::new();
    let text = BitmapTextSystem;
    let options = WalkOptions {
        viewport: Size::new(400.0, 400.0),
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
    let painted = walk_app_tree(&tree, &WgpuRendererRegistry::with_defaults(), &options).unwrap();
    let styles: Vec<_> = painted
        .scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text(text) => Some((text.style.font_size_px, text.style.line_height_px)),
            _ => None,
        })
        .collect();
    assert_eq!(styles, [(14.0, 20.0), (12.0, 16.0), (14.0, 14.0)]);

    let view = tree.get(tree.root()).unwrap().children[0];
    let layout = painted.layouts.iter().find(|layout| layout.node == view);
    assert_eq!(
        layout.expect("laid out").rect.size.height,
        20.0 + 16.0 + 14.0
    );
}
