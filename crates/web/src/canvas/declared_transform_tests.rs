//! The canvas paints what a run of a view declares on a node's transform, and
//! keeps what a host animates (#1410). The canvas itself needs a GPU: these
//! cases take the steps of its frame that write the tree, then draw the scene
//! with the walk that it draws with.

use mikui_core::components::{Field, InputOtp, Mikui, TextField, View, ViewUpdate};
use mikui_graphics::{
    types::Primitive, BlendSpace, Scene, WalkOptions, WgpuRendererRegistry, WgpuTheme,
};
use mikui_runtime::{reconcile::reconcile, tree::Retired, AppTree, NodeKind};
use std::collections::HashMap;
use wasm_bindgen_test::wasm_bindgen_test;

fn field(off: bool) -> Mikui {
    Mikui::new().child(View::new().child(Field::new("Name", TextField::new("")).disabled(off)))
}

/// As a frame of the canvas does, before it draws.
fn frame(tree: &mut AppTree) -> Scene {
    super::combobox::Comboboxes::default().prepare(tree, None);
    let nodes: Vec<_> = tree.nodes().map(|node| node.id).collect();
    for id in nodes {
        ViewUpdate::refresh(tree, id);
    }
    scene(tree)
}

fn scene(tree: &AppTree) -> Scene {
    let text_system = mikui_text::BitmapTextSystem::new();
    let options = WalkOptions {
        viewport: mikui_graphics::Size::new(640.0, 480.0),
        theme: WgpuTheme::default(),
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &HashMap::new(),
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::SrgbDirect,
    };
    mikui_graphics::walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options)
        .expect("walk")
        .scene
}

/// The rotation, scale and opacity that are around the label's text.
fn around_label(tree: &mut AppTree) -> (f32, f32, f32) {
    let mut open = vec![(0.0, 1.0, 1.0)];
    for primitive in &frame(tree).primitives {
        let (rotation, scale, opacity) = *open.last().expect("the base");
        match primitive {
            Primitive::PushTransform(t) => {
                open.push((rotation + t.rotation, scale * t.scale, opacity * t.opacity))
            }
            Primitive::PopTransform => {
                open.pop();
            }
            Primitive::Text(text) if text.content == "Name" => return (rotation, scale, opacity),
            _ => {}
        }
    }
    panic!("no label");
}

#[wasm_bindgen_test]
fn a_fields_label_is_painted_after_a_run_as_when_built_once() {
    let dimmed = mikui_style::field::field().disabled_opacity;
    assert_eq!(around_label(field(true).tree_mut()).2, dimmed);
    assert_eq!(around_label(field(false).tree_mut()).2, 1.0);
    for first in [true, false] {
        let mut live = field(first);
        let mut animation = (0.0, 1.0, 1.0);
        for step in 0..7 {
            let off = first ^ (step % 2 == 1);
            let tree = live.tree_mut();
            let next = field(off).into_parts().0;
            let (root, next_root) = (tree.root(), next.root());
            reconcile(tree, root, next, next_root, &mut Retired::default()).expect("reconcile");
            let (turn, size, alpha) = animation;
            let (rotation, scale, opacity) = around_label(field(off).tree_mut());
            assert_eq!(
                around_label(tree),
                (rotation + turn, scale * size, opacity * alpha),
                "step {step}, disabled: {off}"
            );
            if step == 2 {
                let label = tree
                    .nodes()
                    .find(
                        |node| matches!(&node.kind, NodeKind::Text(text) if text.content == "Name"),
                    )
                    .expect("the label")
                    .id;
                tree.set_rotation(label, 0.25);
                tree.set_scale(label, 2.0);
                tree.set_opacity(label, 0.8);
                animation = (0.25, 2.0, 0.8);
            }
        }
    }
}

fn code(off: bool) -> Mikui {
    Mikui::new().child(View::new().child(InputOtp::new(4).grouped(2).disabled(off)))
}

/// The opacities around parts of the scene, in order.
fn dimmings(tree: &mut AppTree) -> Vec<f32> {
    frame(tree)
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::PushTransform(t) => Some(t.opacity),
            _ => None,
        })
        .collect()
}

/// The canvas's frame refreshes a view, which declares on the live tree again.
#[wasm_bindgen_test]
fn a_code_inputs_groups_are_painted_after_a_run_as_when_built_once() {
    let dimmed = mikui_style::input_otp::input_otp(false).disabled_opacity;
    assert!(dimmings(code(true).tree_mut()).contains(&dimmed));
    let mut live = code(false);
    for off in [true, false, true, false] {
        let tree = live.tree_mut();
        let next = code(off).into_parts().0;
        let (root, next_root) = (tree.root(), next.root());
        reconcile(tree, root, next, next_root, &mut Retired::default()).expect("reconcile");
        assert_eq!(
            dimmings(tree),
            dimmings(code(off).tree_mut()),
            "disabled: {off}"
        );
    }
}
