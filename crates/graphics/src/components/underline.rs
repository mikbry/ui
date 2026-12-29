//! The one painter of text underlines: a line per visual line, placed from
//! the shaped baseline.

use mikui_runtime::{AppTree, NodeId};
use mikui_style::element::{HoverUnderline, Underline};
#[cfg(feature = "slug")]
use mikui_text::TextSystem;
use mikui_text::{FontId, LayoutRun, LayoutSpec};

use crate::bridge::WgpuRenderCtx;
#[cfg(feature = "slug")]
use crate::slug_text::Baselines;
use crate::tessellation::map_align;
#[cfg(feature = "slug")]
use crate::types::Primitive;
use crate::types::{Color, CornerRadii, Point, Quad, Rect, Scene, Size, Text};

/// The underline `node` shows because the pointer is over it. A renderer
/// whose own disabled state is not a tree scope filters on that as well.
pub(crate) fn hovered(tree: &AppTree, pointer: Option<NodeId>, node: NodeId) -> Option<Underline> {
    tree.presentation::<HoverUnderline>(node)
        .filter(|_| pointer == Some(node) && !tree.inherits_disabled(node))
        .map(|line| line.0)
}

/// Whether what `scene` takes next is placed by no transform.
#[cfg(feature = "slug")]
fn upright(scene: &Scene) -> bool {
    let mut stack = Vec::new();
    for primitive in &scene.primitives {
        if matches!(
            primitive,
            Primitive::PushTransform(_) | Primitive::PopTransform
        ) {
            crate::render::apply_transform_primitive(primitive, &mut stack);
        }
    }
    stack
        .last()
        .is_none_or(|t| t.affine == crate::types::Affine2::IDENTITY)
}

/// The baselines the painter gives the lines of `runs`, when it draws them
/// from their outlines.
#[cfg(feature = "slug")]
pub(crate) fn painted<'a>(
    scene: &Scene,
    runs: impl Iterator<Item = (&'a LayoutRun, Point)> + Clone,
    faces: &[Option<FontId>],
    text_system: &dyn TextSystem,
    device_pixel_ratio: f32,
) -> Baselines {
    let upright = upright(scene);
    Baselines::read(
        runs.filter(|_| upright),
        faces,
        text_system,
        device_pixel_ratio,
    )
}

/// Draw the lines under shaped `runs`, each given with its paint origin.
/// Runs that share a baseline make one line. `content` is the runs' source
/// text: like a browser, the line leaves out the spaces that end a wrapped
/// line. Descenders do not interrupt it.
pub(crate) fn runs<'a>(
    scene: &mut Scene,
    runs: impl IntoIterator<Item = (&'a LayoutRun, Point)>,
    content: &str,
    color: Color,
    underline: Underline,
    #[cfg(feature = "slug")] painted: &Baselines,
) {
    let chars: Vec<char> = content.chars().collect();
    // (baseline, left, right, top of the line under it, font size) of each
    // visual line.
    let mut lines: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
    for (run, origin) in runs {
        let baseline = origin.y + run.line_y_baseline_px;
        for glyph in &run.glyphs {
            if chars
                .get(glyph.cluster as usize)
                .is_some_and(|c| c.is_whitespace())
            {
                continue;
            }
            let left = origin.x + run.origin_x_px + glyph.x_px;
            let right = left + glyph.x_advance_px;
            match lines
                .iter_mut()
                .find(|line| (line.0 - baseline).abs() < 0.5)
            {
                Some(line) => {
                    line.1 = line.1.min(left);
                    line.2 = line.2.max(right);
                }
                None => {
                    #[cfg(feature = "slug")]
                    let top = painted.underline_top(origin, run, underline);
                    #[cfg(not(feature = "slug"))]
                    let top: Option<f32> = None;
                    let top = top.unwrap_or_else(|| {
                        (baseline + underline.resolve(run.font_size_px).0).round()
                    });
                    lines.push((baseline, left, right, top, run.font_size_px));
                }
            }
        }
    }
    for (_, left, right, top, font_size) in lines {
        let (_, thickness) = underline.resolve(font_size);
        scene.quad(Quad {
            rect: Rect::new(Point::new(left, top), Size::new(right - left, thickness)),
            fill: color,
            corner_radii: CornerRadii::all(0.),
            stroke: None,
        });
    }
}

/// Emit a component's `label`, and its underline when it has one. The text
/// primitive is the same either way, so the glyphs cannot move between the
/// two. The lines come from the layout the render pass makes of that
/// primitive (`slug_text::expand_slug_text`).
pub(crate) fn label(ctx: &mut WgpuRenderCtx<'_>, label: Text, underline: Option<Underline>) {
    if let Some(underline) = underline {
        let line_height = label.style.line_height_px.max(1.);
        let faces = ctx.registry.text_faces.get();
        let face = faces.for_weight(label.style.weight);
        let spec = LayoutSpec {
            font_id: face.unwrap_or(FontId::BITMAP),
            font_size_px: label.style.font_size_px,
            line_height_px: line_height,
            align: map_align(label.style.align),
            max_lines: Some((label.rect.size.height / line_height).floor().max(1.) as usize),
            ..LayoutSpec::default()
        };
        let shaped = ctx
            .text_system
            .layout(&label.content, &spec, Some(label.rect.size.width));
        let color = label.style.color;
        let origin = label.rect.origin;
        let content = label.content.clone();
        #[cfg(feature = "slug")]
        let painted = {
            let outlines =
                crate::slug_text::draws_outlines(&shaped, label.rect.size.width, ctx.text_system);
            painted(
                ctx.scene,
                shaped.iter().filter(|_| outlines).map(|run| (run, origin)),
                &[face],
                ctx.text_system,
                ctx.registry.device_pixel_ratio,
            )
        };
        ctx.scene.text(label);
        runs(
            ctx.scene,
            shaped.iter().map(|run| (run, origin)),
            &content,
            color,
            underline,
            #[cfg(feature = "slug")]
            &painted,
        );
    } else {
        ctx.scene.text(label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_text::{BitmapTextSystem, TextSystem};

    /// Glyphs come in any order (a right-to-left run), and a space that ends
    /// a line is not underlined.
    #[test]
    fn a_line_spans_the_inked_glyphs_whatever_their_order() {
        let mut shaped = BitmapTextSystem::new().layout("ab", &LayoutSpec::default(), None);
        let glyphs = &mut shaped[0].glyphs;
        let width = glyphs[1].x_px + glyphs[1].x_advance_px - glyphs[0].x_px;
        let mut space = glyphs[1];
        space.x_px += space.x_advance_px;
        space.cluster = 2;
        glyphs.push(space);
        glyphs.reverse();

        let mut scene = Scene::new(Size::new(100., 100.));
        let origin = Point::new(10., 20.);
        runs(
            &mut scene,
            shaped.iter().map(|run| (run, origin)),
            "ab ",
            Color::TRANSPARENT,
            Underline::AUTO,
            #[cfg(feature = "slug")]
            &Baselines::read(std::iter::empty(), &[], &BitmapTextSystem::new(), 1.),
        );
        let [crate::types::Primitive::Quad(line)] = scene.primitives.as_slice() else {
            panic!("one line: {:?}", scene.primitives);
        };
        assert_eq!(line.rect.size.width, width);
    }

    /// An underline keeps the browser's distance from the glyphs, wherever
    /// the box stands.
    #[cfg(feature = "slug")]
    #[test]
    fn a_line_keeps_its_distance_from_the_painted_glyphs() {
        use crate::types::{FontFaceId, FontWeight, TextAlign, TextStyle};
        use mikui_text::{CompositeTextSystem, HintingMode};

        const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut sys = CompositeTextSystem::new();
        let face = sys
            .register_sfnt_face(std::sync::Arc::from(LATO), 0)
            .unwrap();
        // (top, size, line height, scale, offset, glyphs' baseline and the
        // line's top in device pixels), as a browser paints them.
        for (top, size, line, dpr, underline, baseline, expected) in [
            (30., 14., 20., 1., Underline::AUTO, 45., 46.),
            (51.25, 14., 20., 1., Underline::AUTO, 66., 67.),
            (51.25, 14., 20., 1., Underline::offset(4.), 66., 70.),
            (51.5, 14., 20., 1., Underline::offset(4.), 67., 71.),
            (30., 14., 20., 2., Underline::AUTO, 91., 93.),
            (51.25, 14., 20., 2., Underline::AUTO, 134., 136.),
            (51.25, 14., 20., 2., Underline::offset(4.), 134., 142.),
            (30., 24., 32., 2., Underline::AUTO, 110., 113.),
        ] {
            let text = Text {
                rect: Rect::new(Point::new(8., top), Size::new(200., line)),
                content: "HHHH".into(),
                style: TextStyle {
                    font: FontFaceId(0),
                    font_size_px: size,
                    line_height_px: line,
                    color: Color::TRANSPARENT,
                    align: TextAlign::Start,
                    weight: FontWeight::Regular,
                },
            };
            let spec = LayoutSpec {
                font_id: face,
                font_size_px: size,
                line_height_px: line,
                ..LayoutSpec::default()
            };
            let shaped = sys.layout(&text.content, &spec, Some(200.));
            let mut scene = Scene::new(Size::new(300., 200.));
            let lines = shaped.iter().map(|run| (run, text.rect.origin));
            let baselines = painted(&scene, lines.clone(), &[Some(face)], &sys, dpr);
            runs(
                &mut scene,
                lines,
                &text.content,
                Color::TRANSPARENT,
                underline,
                &baselines,
            );
            let [Primitive::Quad(quad)] = scene.primitives.as_slice() else {
                panic!("one line: {:?}", scene.primitives);
            };
            let glyph = crate::slug_text::expand_slug_text(
                &[Primitive::Text(text)],
                Some(face),
                None,
                None,
                HintingMode::None,
                dpr,
                &sys,
                &mut mikui_vector::SlugBlobCache::new(mikui_vector::SlugConfig::new(16, 16, 1)),
            )
            .into_iter()
            .find_map(|p| match p {
                Primitive::SlugGlyph(glyph) => Some(glyph.origin_px[1]),
                _ => None,
            })
            .expect("a glyph");
            let painted = ((glyph * dpr).round(), quad.rect.origin.y * dpr);
            assert_eq!(painted, (baseline, expected), "top {top} at {dpr}x");
        }
    }
}
