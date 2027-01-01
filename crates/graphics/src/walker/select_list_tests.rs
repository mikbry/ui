use super::*;
use mikui_color::{linear_to_srgb, srgb_to_linear, text_coverage_for_linear_blend};

/// While a list fades its text and its shapes both show CSS's pixel, though
/// only text passes the glyph shader's curve.
#[test]
fn text_and_shapes_fade_to_the_css_blend() {
    let grey = |level: f32| Color::from_srgb(level / 255., level / 255., level / 255.);
    let at = Rect::new(Point::new(0., 0.), Size::new(10., 10.));
    for (ink, ground) in [(10., 255.), (250., 23.), (250., 10.)] {
        for opacity in [0.1, 0.41, 0.8] {
            // At rest, and half through an item's own transform.
            for own in [1., 0.5] {
                let linear = srgb_to_linear(ink / 255.);
                let under = srgb_to_linear(ground / 255.);
                let mut scene = crate::scene::Scene::new(Size::new(20., 20.));
                scene.push_transform(NodeTransform {
                    pivot: at.origin,
                    rotation: 0.,
                    scale: 1.,
                    opacity: own,
                });
                crate::components::label(
                    &mut scene,
                    at,
                    "a".to_owned(),
                    TextStyle {
                        color: grey(ink),
                        ..WgpuTheme::default().body_style()
                    },
                );
                scene.quad(Quad {
                    rect: at,
                    fill: grey(ink),
                    corner_radii: CornerRadii::all(0.),
                    stroke: None,
                });
                scene.pop_transform();
                let painted = &mut scene.primitives[..];
                fade(painted, opacity, grey(ground), BlendSpace::Linear);
                let pixel = |alpha: f32| {
                    let alpha = alpha * own;
                    linear_to_srgb(linear * alpha + under * (1. - alpha)) * 255.
                };
                let rest = pixel(1.);
                let want = ground + (rest - ground) * opacity;
                let mut seen = 0;
                for primitive in &scene.primitives {
                    let got = match primitive {
                        Primitive::Text(text) => {
                            let alpha = text.style.color.a;
                            pixel(text_coverage_for_linear_blend(alpha, [linear; 3]))
                        }
                        Primitive::Quad(quad) => pixel(quad.fill.a),
                        _ => continue,
                    };
                    seen += 1;
                    assert!(
                        (got - want).abs() < 0.6,
                        "{ink} over {ground} at {opacity}, {own}: {got}, not {want}"
                    );
                }
                assert_eq!(seen, 2);
            }
        }
    }
}
