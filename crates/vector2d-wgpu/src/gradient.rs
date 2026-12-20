use mikui_vector2d_svg::{Color, Gradient, GradientKind, Paint, Shape, Stop};

use crate::{PathPaint, PlacedStroke, PlacedVectorPath, Stroke, VectorPath};

/// Coordinate system used to resolve the gradient into local path units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientUnits {
    /// Coordinates were resolved against the original path bounds.
    ObjectBoundingBox,
    /// Coordinates were resolved in the path's local user space.
    UserSpaceOnUse,
}

/// A path fill or stroke shaded with a resolved SVG gradient.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedGradientPath {
    /// Fill geometry or the original stroke centerline, in y-up units.
    pub path: VectorPath,
    /// Stroke parameters, or `None` to fill the path.
    pub stroke: Option<Stroke>,
    /// Screen position of the path origin, in y-down pixels.
    pub origin_px: [f32; 2],
    /// Pixels per path unit, applied after the path's own transform.
    pub scale_px_per_unit: f32,
    /// Units used before resolving the coordinates in `gradient`.
    pub units: GradientUnits,
    /// Resolved geometry in pre-transform path units. Stops carry
    /// straight-alpha sRGB and must have nondecreasing offsets in [0, 1].
    pub gradient: Gradient,
}

/// Lower parsed SVG shapes in document order, with each fill before its
/// stroke. The caller supplies the placement (including any viewBox mapping).
///
/// A `currentColor` paint resolves to opaque black (SVG's initial `color`)
/// times its opacity; use [`svg_path_paints_with_color`] to supply the colour.
pub fn svg_path_paints(
    shapes: &[Shape],
    origin_px: [f32; 2],
    scale_px_per_unit: f32,
) -> Vec<PathPaint> {
    svg_path_paints_with_color(shapes, origin_px, scale_px_per_unit, Color::BLACK)
}

/// [`svg_path_paints`] with the colour a `currentColor` fill or stroke
/// resolves to (straight-alpha sRGB). Its alpha is multiplied by the paint's
/// accumulated `opacity`.
pub fn svg_path_paints_with_color(
    shapes: &[Shape],
    origin_px: [f32; 2],
    scale_px_per_unit: f32,
    current_color: Color,
) -> Vec<PathPaint> {
    let place = |path: &VectorPath, stroke: Option<&Stroke>, paint: &Paint| match paint {
        Paint::Solid(_) | Paint::CurrentColor { .. } => {
            let color = match paint {
                Paint::Solid(color) => *color,
                Paint::CurrentColor { opacity } => current_color.with_opacity_multiplied(*opacity),
                Paint::Gradient(_) => unreachable!(),
            };
            let color = linear_rgba(color);
            match stroke {
                Some(stroke) => PathPaint::Stroke(PlacedStroke {
                    path: path.clone(),
                    stroke: stroke.clone(),
                    origin_px,
                    scale_px_per_unit,
                    color,
                }),
                None => PathPaint::Fill(PlacedVectorPath {
                    path: path.clone(),
                    origin_px,
                    scale_px_per_unit,
                    color,
                }),
            }
        }
        Paint::Gradient(gradient) => PathPaint::Gradient(PlacedGradientPath {
            path: path.clone(),
            stroke: stroke.cloned(),
            origin_px,
            scale_px_per_unit,
            units: GradientUnits::ObjectBoundingBox,
            gradient: gradient.clone(),
        }),
    };
    let mut paints = Vec::new();
    for shape in shapes {
        if let (Some(path), Some(paint)) = (&shape.fill_path, &shape.fill) {
            paints.push(place(path, None, paint));
        }
        if let Some((stroke, paint)) = &shape.stroke {
            paints.push(place(&shape.path, Some(stroke), paint));
        }
    }
    paints
}

fn linear_rgba(color: Color) -> [f32; 4] {
    // SVG solid paints are decoded without clamping their input.
    let linear = mikui_color::srgb_to_linear_unclamped;
    [linear(color.r), linear(color.g), linear(color.b), color.a]
}

#[derive(Clone, Copy)]
pub(crate) struct MappedGradient<'a> {
    radial: bool,
    rows: [[f32; 3]; 2],
    stops: &'a [Stop],
}

impl PlacedGradientPath {
    pub(crate) fn map_gradient(&self) -> Option<MappedGradient<'_>> {
        let stops = self.gradient.stops.as_slice();
        if stops.is_empty() {
            return None;
        }
        let dimensions = match self.units {
            GradientUnits::ObjectBoundingBox => {
                // SVG excludes stroke width and uses bounds in local path space.
                let bounds = self.path.bounds;
                if bounds.is_degenerate() {
                    return None;
                }
                [bounds.width(), bounds.height()].map(f64::from)
            }
            GradientUnits::UserSpaceOnUse => [1.0, 1.0],
        };
        let (radial, rows) = gradient_mapping(self, dimensions);
        Some(MappedGradient {
            radial,
            rows,
            stops,
        })
    }
}

impl MappedGradient<'_> {
    /// Append paint words to the per-batch paint stream. The layout mirrors `slug_paint` in slug.wgsl:
    /// radial flag, stop count, two affine rows, then (offset, RGBA) per stop.
    /// The returned offset is one-based, reserving zero for solid paint.
    pub(crate) fn pack(&self, words: &mut Vec<u32>) -> u32 {
        let base = words.len() as u32 + 1;
        words.extend([u32::from(self.radial), self.stops.len() as u32]);
        words.extend(self.rows.into_iter().flatten().map(f32::to_bits));
        for stop in self.stops {
            let Color { r, g, b, a } = stop.color;
            words.extend([stop.offset, r, g, b, a].map(f32::to_bits));
        }
        base
    }
}

/// Map the transformed y-up sample from Slug to linear t or to unit-circle
/// coordinates. Do the composition in f64 so short gradients or small
/// transforms don't underflow when squared or inverted.
fn gradient_mapping(
    placed: &PlacedGradientPath,
    [width, height]: [f64; 2],
) -> (bool, [[f32; 3]; 2]) {
    const LAST_STOP: (bool, [[f32; 3]; 2]) = (false, [[0.0, 0.0, 1.0], [0.0; 3]]);
    let (radial, center, axes) = match placed.gradient.kind {
        GradientKind::Linear { x1, y1, x2, y2 } => {
            let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(f64::from);
            // Project in the gradient's coordinate system so a diagonal
            // object-bounding-box gradient keeps its normal on non-square shapes.
            let dx = (x2 - x1) / width;
            let dy = (y2 - y1) / height;
            let length_sq = dx * dx + dy * dy;
            if length_sq == 0.0 {
                return LAST_STOP;
            }
            (
                false,
                [x1, y1],
                [[dx / length_sq / width, dy / length_sq / height], [0.0; 2]],
            )
        }
        GradientKind::Radial { cx, cy, rx, ry } => {
            let [cx, cy, rx, ry] = [cx, cy, rx, ry].map(f64::from);
            if rx <= 0.0 || ry <= 0.0 {
                return LAST_STOP;
            }
            (true, [cx, cy], [[rx.recip(), 0.0], [0.0, ry.recip()]])
        }
    };

    let transform = placed.path.transform;
    let [a, b, c, d, tx, ty] = [
        transform.a,
        transform.b,
        transform.c,
        transform.d,
        transform.tx,
        transform.ty,
    ]
    .map(f64::from);
    let det = a * d - b * c;
    let rows = axes.map(|[x, y]| {
        let u = (x * d - y * b) / det;
        let v = (y * a - x * c) / det;
        let offset = -(u * tx + v * ty + x * center[0] + y * center[1]);
        [u as f32, v as f32, offset as f32]
    });
    if rows
        .iter()
        .flatten()
        .all(|coefficient| coefficient.is_finite())
    {
        (radial, rows)
    } else {
        LAST_STOP
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pack_path_paints, PathCommand, Vec2};
    use mikui_vector2d_svg::parse_svg;

    fn sample_mapping(gradient: &PlacedGradientPath, local: Vec2) -> [f32; 2] {
        let p = gradient.path.transform.transform_point(local);
        gradient
            .map_gradient()
            .expect("drawable gradient")
            .rows
            .map(|[a, b, offset]| a * p.x + b * p.y + offset)
    }

    #[test]
    fn transformed_gradients_use_authored_bounds_and_follow_the_path() {
        let document = parse_svg(
            r##"<svg>
                <defs>
                  <linearGradient id="l" x2="100%" y2="100%">
                    <stop offset="0" stop-color="#000"/>
                    <stop offset="1" stop-color="#fff"/>
                  </linearGradient>
                  <radialGradient id="r" cx="25%" cy="75%">
                    <stop offset="0" stop-color="#000"/>
                    <stop offset="1" stop-color="#fff"/>
                  </radialGradient>
                </defs>
                <g transform="translate(11 23) rotate(25) skewX(15) scale(2 3)">
                  <rect width="100" height="40" fill="url(#l)"/>
                  <rect width="100" height="40" fill="url(#r)"/>
                </g>
            </svg>"##,
        )
        .unwrap();
        let paints = svg_path_paints(&document.shapes, [37.0, 52.0], 1.5);
        let [PathPaint::Gradient(linear), PathPaint::Gradient(radial)] = paints.as_slice() else {
            panic!("expected two gradients");
        };
        let linear_t = sample_mapping(linear, Vec2::new(0.0, -40.0))[0];
        assert!((linear_t - 0.5).abs() < 1e-5, "diagonal t = {linear_t}");
        let center = sample_mapping(radial, Vec2::new(25.0, -30.0));
        assert!(center[0].abs() < 1e-5 && center[1].abs() < 1e-5);
        for sample in [Vec2::new(50.0, -30.0), Vec2::new(25.0, -20.0)] {
            let [x, y] = sample_mapping(radial, sample);
            assert!((x.hypot(y) - 0.5).abs() < 1e-5);
        }
    }

    #[test]
    fn collapsed_bounds_skip_svg_gradients_but_allow_user_space_strokes() {
        for (tag, user_space_kind, radial, expected) in [
            (
                "linearGradient",
                GradientKind::Linear {
                    x1: 0.0,
                    y1: 0.0,
                    x2: 12.0,
                    y2: -12.0,
                },
                0,
                0.25,
            ),
            (
                "radialGradient",
                GradientKind::Radial {
                    cx: 0.0,
                    cy: 0.0,
                    rx: 12.0,
                    ry: 12.0,
                },
                1,
                0.5,
            ),
        ] {
            let doc = parse_svg(&format!(
                r##"<svg>
                    <defs>
                      <{tag} id="g">
                        <stop offset="0" stop-color="#000"/>
                        <stop offset="1" stop-color="#fff"/>
                      </{tag}>
                    </defs>
                    <path d="M0 0 H12" transform="rotate(30)" fill="url(#g)"
                          stroke="url(#g)" stroke-width="3"/>
                    <line y2="12" fill="none" stroke="url(#g)" stroke-width="3"/>
                    <line y2="12" fill="none" stroke="#fff" stroke-width="3"/>
                </svg>"##
            ))
            .unwrap();
            let paints = svg_path_paints(&doc.shapes, [0.0; 2], 1.0);
            let [PathPaint::Gradient(fill), PathPaint::Gradient(horizontal), PathPaint::Gradient(vertical), PathPaint::Stroke(solid)] =
                paints.as_slice()
            else {
                panic!("expected a gradient fill, two gradient strokes and a solid stroke");
            };
            assert!(fill.map_gradient().is_none(), "{tag} fill");
            let packed = pack_path_paints(&paints, 1.0);
            let [solid_gpu] = packed.glyphs.as_slice() else {
                panic!("expected only the solid stroke for {tag}");
            };
            assert_eq!(solid_gpu.gradient_base, 0);
            assert_eq!(solid_gpu.color, solid.color);

            for (stroke, sample) in [
                (horizontal, Vec2::new(6.0, 0.0)),
                (vertical, Vec2::new(0.0, -6.0)),
            ] {
                assert!(stroke.map_gradient().is_none(), "{tag} stroke");
                let mut user_space = stroke.clone();
                user_space.units = GradientUnits::UserSpaceOnUse;
                user_space.gradient.kind = user_space_kind;
                let [x, y] = sample_mapping(&user_space, sample);
                let t = if radial == 0 { x } else { x.hypot(y) };
                assert!((t - expected).abs() < 1e-5, "{tag} sample");
                let packed = pack_path_paints(&[PathPaint::Gradient(user_space)], 1.0);
                let [glyph] = packed.glyphs.as_slice() else {
                    panic!("expected a user-space {tag} stroke");
                };
                assert!(glyph.gradient_base > 0);
                let base = glyph.gradient_base as usize - 1;
                assert_eq!(&packed.paint[base..base + 2], &[radial, 2]);
            }
        }
    }

    #[test]
    fn current_color_stroke_lowers_with_the_given_colour_and_round_caps() {
        let doc = parse_svg(
            r##"<svg stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" opacity=".5">
                <path d="M0 0 L8 0 L8 8" fill="none"/>
            </svg>"##,
        )
        .unwrap();
        let color = Color {
            r: 1.0,
            g: 0.5,
            b: 0.0,
            a: 1.0,
        };
        let paints = svg_path_paints_with_color(&doc.shapes, [0.0; 2], 1.0, color);
        let [PathPaint::Stroke(stroke)] = paints.as_slice() else {
            panic!("expected one stroke");
        };
        assert_eq!(stroke.stroke.cap, mikui_vector2d::LineCap::Round);
        assert_eq!(stroke.stroke.join, mikui_vector2d::LineJoin::Round);
        assert_eq!(stroke.color, linear_rgba(Color { a: 0.5, ..color }));
        // The unparameterised entry point resolves to opaque black * opacity.
        let black_paints = svg_path_paints(&doc.shapes, [0.0; 2], 1.0);
        let [PathPaint::Stroke(black)] = black_paints.as_slice() else {
            panic!("expected one stroke");
        };
        assert_eq!(black.color, [0.0, 0.0, 0.0, 0.5]);
    }

    #[test]
    fn mixed_paints_keep_order_geometry_and_resolved_stop_alpha() {
        let doc = parse_svg(
            r##"<svg>
                <defs>
                  <linearGradient id="empty"/>
                  <linearGradient id="flat" x2="0">
                    <stop offset=".5" stop-color="#f00"/>
                    <stop offset=".25" stop-color="#00f" stop-opacity=".5"/>
                  </linearGradient>
                </defs>
                <rect width="12" height="12" fill="url(#empty)"/>
                <path d="M0 0 L12 0 L12 12" opacity=".5" fill-rule="evenodd"
                      fill="url(#flat)" stroke="url(#flat)"/>
                <rect x="14" width="12" height="12" fill="#808080" opacity=".75"/>
            </svg>"##,
        )
        .unwrap();
        let paints = svg_path_paints(&doc.shapes, [6.0, 24.0], 2.0);
        let [_, PathPaint::Gradient(fill), PathPaint::Gradient(stroke), PathPaint::Fill(solid)] =
            paints.as_slice()
        else {
            panic!("expected a fill, stroke and solid after the empty gradient");
        };
        assert_eq!(fill.path.commands.last(), Some(&PathCommand::Close));
        assert!(!matches!(
            stroke.path.commands.last(),
            Some(PathCommand::Close)
        ));
        assert!(stroke.stroke.is_some());
        assert_eq!(
            solid.color,
            linear_rgba(Color {
                r: 128.0 / 255.0,
                g: 128.0 / 255.0,
                b: 128.0 / 255.0,
                a: 0.75
            })
        );

        let packed = pack_path_paints(&paints, 1.0);
        let [fill_gpu, stroke_gpu, solid_gpu] = packed.glyphs.as_slice() else {
            panic!("expected three drawable operations");
        };
        assert_eq!(fill_gpu.fill_rule, 1);
        assert_eq!(stroke_gpu.fill_rule, 0);
        assert_eq!(solid_gpu.gradient_base, 0);
        assert_eq!(solid_gpu.color, solid.color);
        for (glyph, expected_base) in [(fill_gpu, 0), (stroke_gpu, 18)] {
            let base = glyph.gradient_base as usize - 1;
            assert_eq!(base, expected_base);
            assert_eq!(&packed.paint[base..base + 2], &[0, 2]);
            assert_eq!(f32::from_bits(packed.paint[base + 4]), 1.0);
            let stops: Vec<_> = packed.paint[base + 8..base + 18]
                .iter()
                .copied()
                .map(f32::from_bits)
                .collect();
            assert_eq!(stops, [0.5, 1.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0, 1.0, 0.25]);
        }
    }

    /// The decoder `linear_rgba` replaced, verbatim: it never clamped.
    fn old_linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    #[test]
    fn linear_rgba_matches_the_old_decoder_bit_for_bit() {
        let same = |a: f32, b: f32| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan());
        let inputs =
            (0..=255u8)
                .map(|b| f32::from(b) / 255.0)
                .chain([-1.0, -0.01, 1.01, 2.0, f32::NAN]);
        for c in inputs {
            let out = linear_rgba(Color {
                r: c,
                g: c,
                b: c,
                a: 0.25,
            });
            assert!(same(out[0], old_linear(c)), "{c}");
            assert!(same(out[1], old_linear(c)), "{c}");
            assert!(same(out[2], old_linear(c)), "{c}");
            assert_eq!(out[3], 0.25);
        }
    }
}
