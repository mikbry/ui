use mikui_vector2d_svg::{Color, Gradient, GradientKind, Paint, Shape};

use crate::{PathPaint, PlacedStroke, PlacedVectorPath, Stroke, VectorPath};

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
    /// Resolved geometry in pre-transform path units. Stops carry
    /// straight-alpha sRGB and must have nondecreasing offsets in [0, 1].
    pub gradient: Gradient,
}

/// Lower parsed SVG shapes in document order, with each fill before its
/// stroke. The caller supplies the placement (including any viewBox mapping).
pub fn svg_path_paints(
    shapes: &[Shape],
    origin_px: [f32; 2],
    scale_px_per_unit: f32,
) -> Vec<PathPaint> {
    let place = |path: &VectorPath, stroke: Option<&Stroke>, paint: &Paint| match paint {
        Paint::Solid(color) => {
            let color = linear_rgba(*color);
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
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [linear(color.r), linear(color.g), linear(color.b), color.a]
}

/// Append paint words to the curve index buffer so gradients use the same
/// bind group as solids. The layout mirrors `slug_paint` in slug.wgsl:
/// radial flag, stop count, two affine rows, then (offset, RGBA) per stop.
/// The returned offset is one-based, reserving zero for solid paint.
pub(crate) fn pack_gradient(words: &mut Vec<u32>, placed: &PlacedGradientPath) -> u32 {
    let base = words.len() as u32 + 1;
    let (radial, rows) = gradient_mapping(placed);
    words.extend([u32::from(radial), placed.gradient.stops.len() as u32]);
    words.extend(rows.into_iter().flatten().map(f32::to_bits));
    for stop in &placed.gradient.stops {
        let Color { r, g, b, a } = stop.color;
        words.extend([stop.offset, r, g, b, a].map(f32::to_bits));
    }
    base
}

/// Map the transformed y-up sample from Slug to linear t or to unit-circle
/// coordinates. Do the composition in f64 so short gradients or small
/// transforms don't underflow when squared or inverted.
fn gradient_mapping(placed: &PlacedGradientPath) -> (bool, [[f32; 3]; 2]) {
    const LAST_STOP: (bool, [[f32; 3]; 2]) = (false, [[0.0, 0.0, 1.0], [0.0; 3]]);
    let (radial, center, axes) = match placed.gradient.kind {
        GradientKind::Linear { x1, y1, x2, y2 } => {
            let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(f64::from);
            let bounds = placed.path.bounds;
            let width = f64::from(bounds.width());
            let height = f64::from(bounds.height());
            // Project in object-bounding-box space so a diagonal gradient
            // keeps the SVG normal on non-square shapes. A collapsed axis
            // contributes no endpoint delta for geometry from the parser.
            let width = if width > 0.0 { width } else { 1.0 };
            let height = if height > 0.0 { height } else { 1.0 };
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
        gradient_mapping(gradient)
            .1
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
        for (glyph, next) in [(fill_gpu, stroke_gpu), (stroke_gpu, solid_gpu)] {
            let base = glyph.gradient_base as usize - 1;
            assert_eq!(next.index_base as usize, base + 18);
            assert_eq!(&packed.indices[base..base + 2], &[0, 2]);
            assert_eq!(f32::from_bits(packed.indices[base + 4]), 1.0);
            let stops: Vec<_> = packed.indices[base + 8..base + 18]
                .iter()
                .copied()
                .map(f32::from_bits)
                .collect();
            assert_eq!(stops, [0.5, 1.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0, 1.0, 0.25]);
        }
    }
}
