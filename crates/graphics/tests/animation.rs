use std::collections::HashMap;
use std::time::Duration;

use mikui_core::animation::{advance, ease_in_quad, ease_out_quad, set_reduced_motion, Animation};
use mikui_core::components::{Mikui, TextField};
use mikui_graphics::walker::{walk_app_tree_cached, WalkCache, WalkOptions};
use mikui_graphics::{BlendSpace, Color, Point, Primitive, Size, WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::AppTree;
use mikui_text::BitmapTextSystem;

#[test]
fn tweens_drive_transforms_position_and_color_and_settle_with_reduced_motion() {
    let duration = Duration::from_millis(100);
    let mut tree = AppTree::new();
    let node = tree.root();
    let from = Point::new(-8.0, 4.0);
    let to = Point::new(8.0, 12.0);
    let idle = Color::rgba(0.0, 1.0, 0.5, 0.0);
    // The usual interpolation arithmetic rounds this green channel to zero
    // at progress 1.0. A completed tween must use the exact destination.
    let active = Color::rgba(1.0, f32::EPSILON / 4.0, 0.0, 1.0);
    let mut sample = |progress| {
        tree.set_opacity(node, progress);
        tree.set_scale(node, 0.5 + progress);
        let transform = tree.get(node).unwrap().transform;
        let position = Point::new(
            from.x + (to.x - from.x) * progress,
            from.y + (to.y - from.y) * progress,
        );
        (
            transform.opacity,
            transform.scale,
            position,
            idle.lerp(active, progress),
        )
    };

    let ease_in = Animation::new(duration).with_easing(ease_in_quad);
    let ease_out = Animation::new(duration).with_easing(ease_out_quad);
    let (progress, done) = advance(duration / 2, &ease_in);
    assert!(!done);
    assert_eq!(
        sample(progress),
        (
            0.25,
            0.75,
            Point::new(-4.0, 6.0),
            Color::rgba(0.25, 0.75, 0.375, 0.25),
        ),
    );
    let (progress, done) = advance(duration / 2, &ease_out);
    assert!(!done);
    assert_eq!(
        sample(progress),
        (
            0.75,
            1.25,
            Point::new(4.0, 10.0),
            Color::rgba(0.75, 0.25, 0.125, 0.75),
        ),
    );

    set_reduced_motion(true);
    for animation in [ease_in, ease_out] {
        let (progress, done) = advance(duration / 2, &animation);
        assert!(done);
        assert_eq!(sample(progress), (1.0, 1.5, to, active));
    }
    set_reduced_motion(false);

    check_existing_text_field_playback();
}

fn check_existing_text_field_playback() {
    let mut app = Mikui::new().child(TextField::new("hi"));
    let tree = app.tree_mut();
    let field = tree.get(tree.root()).unwrap().children[0];
    tree.focus_text_field(field);

    let registry = WgpuRendererRegistry::with_defaults();
    let text_system = BitmapTextSystem::new();
    let mut cache = WalkCache::new();
    let in_flight = WalkOptions {
        viewport: Size::new(320.0, 200.0),
        theme: WgpuTheme::default(),
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: false,
        focus_ring_fade_delta: 0.5,
        scroll_offsets: &HashMap::new(),
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    let mut walk = |options: &WalkOptions<'_>| {
        walk_app_tree_cached(tree, &registry, options, &mut cache)
            .unwrap()
            .0
            .scene
    };

    let blinking = walk(&in_flight);
    let visible = walk(&WalkOptions {
        caret_visible: true,
        ..in_flight
    });
    let settled = walk(&WalkOptions {
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        ..in_flight
    });
    let quads = |primitives: &[Primitive]| {
        primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count()
    };
    assert_eq!(quads(&visible.primitives), quads(&blinking.primitives) + 1);
    assert_ne!(visible.primitives, settled.primitives);

    // Reuse the same tree, cache, and in-flight host inputs on each frame.
    set_reduced_motion(true);
    assert_eq!(walk(&in_flight).primitives, settled.primitives);
    set_reduced_motion(false);
    assert_eq!(walk(&in_flight).primitives, blinking.primitives);
}
