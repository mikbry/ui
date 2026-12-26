use mikui_core::headless::{
    KeyboardInteractable, SegmentedSelectBuilder, SliderBuilder, ToggleBuilder,
};
use mikui_graphics::components::{badge, segmented_select, slider_with_label, toggle};
use mikui_graphics::prelude::*;
use mikui_graphics::{CornerRadii, Quad};

fn main() {
    // ---- Headless toggle (existing demo) ------------------------------
    let mut headless_toggle = ToggleBuilder::new()
        .checked(false)
        .on_change(|checked| println!("Toggle changed to: {checked}"))
        .build();
    println!("Initial state: {}", headless_toggle.is_checked());
    headless_toggle.toggle();
    println!("After toggle: {}", headless_toggle.is_checked());
    headless_toggle.handle_key_down(" ");
    println!("After space key: {}", headless_toggle.is_checked());

    // ---- Headless slider + segmented select (#190) --------------------
    // Keyboard/gamepad operability lives entirely in the headless layer
    // (`mikui_core::headless`); the wgpu `slider_with_label` / `toggle` /
    // `segmented_select` draw functions below just render whatever state it
    // hands them — see each component module's doc comment.
    let mut headless_slider = SliderBuilder::new()
        .min(0.0)
        .max(100.0)
        .step(5.0)
        .value(50.0)
        .build();
    headless_slider.handle_key_down("ArrowRight");
    headless_slider.handle_key_down("ArrowRight");
    println!(
        "Slider value after two ArrowRight presses: {}",
        headless_slider.value()
    );

    let mut headless_segmented = SegmentedSelectBuilder::new().option_count(3).build();
    headless_segmented.handle_key_down("ArrowRight");
    println!(
        "Segmented selection after one ArrowRight press: {}",
        headless_segmented.selected()
    );

    // ---- Atom showcase: Badge × variant × size + Dot × variant × halo × animation
    let theme = WgpuTheme::default();
    let mut scene = Scene::new(Size::new(640.0, 320.0));

    let switch = theme.toggle();
    toggle(
        &mut scene,
        Rect::new(
            Point::new(20.0, 150.0),
            Size::new(switch.width, switch.height),
        ),
        headless_toggle.is_checked(),
        &switch,
    );
    slider_with_label(
        &mut scene,
        Rect::new(Point::new(80.0, 156.0), Size::new(160.0, 8.0)),
        headless_slider.fraction(),
        Some(&format!("{}", headless_slider.value())),
        &theme.slider(),
    );
    let mut layout: PanelLayout<usize> = PanelLayout::default();
    segmented_select(
        &mut scene,
        &mut layout,
        Rect::new(Point::new(280.0, 146.0), Size::new(150.0, 28.0)),
        &["EN", "FR", "DE"],
        headless_segmented.selected(),
        &theme.segmented_select(),
        |i| i,
    );

    // Badge grid: each variant in both sizes, laid out as a 4×2 grid.
    let badge_variants = [
        ("default", BadgeVariant::Default),
        ("destructive", BadgeVariant::Destructive),
        ("outline", BadgeVariant::Outline),
        ("secondary", BadgeVariant::Secondary),
        ("ghost", BadgeVariant::Ghost),
        ("link", BadgeVariant::Link),
    ];
    for (col, (label, variant)) in badge_variants.iter().enumerate() {
        let x = 20.0 + col as f32 * 110.0;
        badge(
            &mut scene,
            Rect::new(Point::new(x, 20.0), Size::new(96.0, 22.0)),
            *label,
            *variant,
            BadgeSize::Default,
            &theme,
        );
        badge(
            &mut scene,
            Rect::new(Point::new(x, 56.0), Size::new(72.0, 14.0)),
            *label,
            *variant,
            BadgeSize::Sm,
            &theme,
        );
    }

    // Status pip grid: each state, with and without the halo. Plain scene
    // circles; the cross-platform status pip is `mikui_core::components::Icon::status`.
    let states = [
        theme.tokens.success,
        theme.tokens.warning,
        theme.tokens.destructive,
        theme.tokens.muted_foreground,
    ];
    for (row, color) in states.iter().enumerate() {
        let y = 110.0 + row as f32 * 28.0;
        status_pip(&mut scene, Point::new(30.0, y), 3.0, *color, false);
        status_pip(&mut scene, Point::new(60.0, y), 4.0, *color, true);
    }

    let quad_count = scene
        .primitives
        .iter()
        .filter(|p| matches!(p, mikui_graphics::Primitive::Quad(_)))
        .count();
    let text_count = scene
        .primitives
        .iter()
        .filter(|p| matches!(p, mikui_graphics::Primitive::Text(_)))
        .count();
    println!("Scene primitives: {} total", scene.primitives.len());
    println!("  Quads:      {quad_count}");
    println!("  Texts:      {text_count}");
}

/// A filled circle of `radius` at `center`, with an optional halo ring of 1.5
/// times the radius at 35 % alpha.
fn status_pip(scene: &mut Scene, center: Point, radius: f32, color: Color, halo: bool) {
    let circle = |scene: &mut Scene, radius: f32, fill: Color| {
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(center.x - radius, center.y - radius),
                Size::new(radius * 2.0, radius * 2.0),
            ),
            fill,
            corner_radii: CornerRadii::all(radius),
            stroke: None,
        });
    };
    if halo {
        circle(scene, radius * 1.5, color.multiply_alpha(0.35));
    }
    circle(scene, radius, color);
}
