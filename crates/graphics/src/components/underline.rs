//! The one painter of text underlines: a line per visual line, placed from
//! the shaped baseline.

use mikui_runtime::{AppTree, NodeId};
use mikui_style::element::{HoverUnderline, Underline};
use mikui_text::{FontId, LayoutRun, LayoutSpec};

use crate::bridge::WgpuRenderCtx;
use crate::tessellation::map_align;
use crate::types::{Color, CornerRadii, Point, Quad, Rect, Scene, Size, Text};

/// The underline `node` shows because the pointer is over it. A renderer
/// whose own disabled state is not a tree scope filters on that as well.
pub(crate) fn hovered(tree: &AppTree, pointer: Option<NodeId>, node: NodeId) -> Option<Underline> {
    tree.presentation::<HoverUnderline>(node)
        .filter(|_| pointer == Some(node) && !tree.inherits_disabled(node))
        .map(|line| line.0)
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
) {
    let chars: Vec<char> = content.chars().collect();
    // (baseline, left, right, font size) of each visual line.
    let mut lines: Vec<(f32, f32, f32, f32)> = Vec::new();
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
                None => lines.push((baseline, left, right, run.font_size_px)),
            }
        }
    }
    for (baseline, left, right, font_size) in lines {
        let (offset, thickness) = underline.resolve(font_size);
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(left, (baseline + offset).round()),
                Size::new(right - left, thickness),
            ),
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
        let spec = LayoutSpec {
            font_id: ctx
                .registry
                .text_faces
                .get()
                .for_weight(label.style.weight)
                .unwrap_or(FontId::BITMAP),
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
        ctx.scene.text(label);
        runs(
            ctx.scene,
            shaped.iter().map(|run| (run, origin)),
            &content,
            color,
            underline,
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
        );
        let [crate::types::Primitive::Quad(line)] = scene.primitives.as_slice() else {
            panic!("one line: {:?}", scene.primitives);
        };
        assert_eq!(line.rect.size.width, width);
    }
}
