use std::time::Duration;

use mikui_core::animation::{advance, ease_in_quad, ease_out_quad, set_reduced_motion, Animation};
use mikui_runtime::AppTree;
use mikui_wgpu::types::DotAnimationInstance;
use mikui_wgpu::{Color, DotAnimation, Point, Scene, Size};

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

    let mut scene = Scene::new(Size::new(16.0, 16.0));
    let pulse = DotAnimationInstance {
        center: to,
        radius: 2.0,
        kind: DotAnimation::Pulse,
    };
    scene.animate(pulse);
    assert_eq!(scene.animations.len(), 1);
    scene.animations.clear();

    set_reduced_motion(true);
    for animation in [ease_in, ease_out] {
        let (progress, done) = advance(Duration::ZERO, &animation);
        assert!(done);
        assert_eq!(sample(progress), (1.0, 1.5, to, active));
    }
    scene.animate(pulse);
    assert!(scene.animations.is_empty());
    set_reduced_motion(false);
    scene.animate(pulse);
    assert_eq!(scene.animations.len(), 1);
}
