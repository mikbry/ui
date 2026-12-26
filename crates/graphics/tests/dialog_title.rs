//! A long Dialog title beside the corner close button, as the render walk lays
//! them out. The expected boxes are the reference's: a title box that spans the
//! panel less 16 px a side, and a 28 px button 8 px from the corner.
use std::collections::HashMap;

use mikui_core::components::{alert_dialog, dialog, Dialog, Mikui};
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::Size;
use mikui_graphics::walker::{walk_app_tree, WalkOptions};
use mikui_graphics::BlendSpace;
use mikui_text::BitmapTextSystem;

const TITLE: &str = "it is to be or so it is to do as we go to it or so it is to be as we do";

/// The panel's width, the title's x and width and the button's x and width.
fn boxes(window: f32) -> [f32; 5] {
    let (mut tree, _) = Mikui::new().child(Dialog::new("Open", TITLE)).into_parts();
    let trigger = tree
        .nodes()
        .find(|node| dialog::is_dialog(&tree, node.id))
        .unwrap()
        .id;
    assert!(alert_dialog::open_alert_dialog(&mut tree, trigger));
    let panel = dialog::panel(&tree, trigger).unwrap();
    let children = tree.get(panel).unwrap().children.clone();
    let (title, close) = (children[0], *children.last().unwrap());
    let offsets = HashMap::new();
    let text = BitmapTextSystem;
    let options = WalkOptions {
        viewport: Size::new(window, 820.0),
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
    let rect = |id| {
        painted
            .layouts
            .iter()
            .find(|layout| layout.node == id)
            .expect("laid out")
            .rect
    };
    let (panel, title, close) = (rect(panel), rect(title), rect(close));
    [
        panel.size.width,
        title.origin.x - panel.origin.x,
        title.size.width,
        close.origin.x - panel.origin.x,
        close.size.width,
    ]
}

#[test]
fn a_long_title_and_the_close_button_lie_as_in_the_reference() {
    for (window, reference) in [
        (448.0, [416.0, 16.0, 384.0, 380.0, 28.0]),
        (800.0, [384.0, 16.0, 352.0, 348.0, 28.0]),
    ] {
        for (found, reference) in boxes(window).iter().zip(reference) {
            assert!(
                (found - reference).abs() <= 1.0,
                "window {window}: {found} and {reference}"
            );
        }
    }
}
