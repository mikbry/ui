use mikui_core::components::{AspectRatio, Button, Mikui, View};
use mikui_graphics::{
    walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry, WgpuTheme,
};
use mikui_text::BitmapTextSystem;

#[test]
fn ratio_frame_paints_constrained_content_and_retains_button_hit_target() {
    for (w, h) in [(16, 9), (1, 1), (9, 16)] {
        let app = Mikui::new().child(
            View::new().class("max-w-40").child(
                AspectRatio::new()
                    .ratio(w, h)
                    .class("bg-card")
                    .child(Button::new("Play").on_press(|| {})),
            ),
        );
        let tree = app.tree();
        let wrapper = tree.get(tree.root()).unwrap().children[0];
        let frame = tree.get(wrapper).unwrap().children[0];
        let content = tree.get(frame).unwrap().children[0];
        let button = tree.get(content).unwrap().children[0];
        for width in [320.0, 80.0] {
            let out = walk_app_tree(
                tree,
                &WgpuRendererRegistry::with_defaults(),
                &WalkOptions {
                    viewport: Size::new(width, 400.0),
                    theme: WgpuTheme::default(),
                    text_system: &BitmapTextSystem::new(),
                    slug_font_id: None,
                    slug_font_id_bold: None,
                    slug_font_id_medium: None,
                    caret_visible: true,
                    focus_ring_fade_delta: 1.0,
                    scroll_offsets: &Default::default(),
                    hovered_node: None,
                    armed_node: None,
                    focused_node: None,
                    root_backdrop: None,
                    blend_space: BlendSpace::Linear,
                },
            )
            .unwrap();
            let rect = |id| out.layouts.iter().find(|l| l.node == id).unwrap().rect;
            let expected = Size::new(width.min(160.0), width.min(160.0) * h as f32 / w as f32);
            assert_eq!(rect(frame).size, expected);
            assert_eq!(rect(content), rect(frame));
            assert!(out
                .scene
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::Quad(q) if q.rect == rect(content))));
            assert!(out.hit_tests.iter().any(|hit| hit.node == button));
        }
    }
}
