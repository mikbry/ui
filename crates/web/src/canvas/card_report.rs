//! What each Card was painted with, for tests: every shape on or around it,
//! in paint order, with the clips in effect. Reading it changes nothing.

use mikui_graphics::{Color, CornerRadii, NodeLayout, Primitive, Rect};
use mikui_runtime::{AppTree, NodeId};
use mikui_vector::PathCommand;
use serde_json::{json, Value};

use super::{contours, view_input, ActiveTransform, PaintedShape, PAINT_REACH};

/// For each Card in layout order, its box, its `data-size`, the boxes of its
/// parts by `data-slot` (and of its cover) and the shapes painted for it. Text
/// is left out.
pub(super) fn painted_cards(
    tree: &AppTree,
    layouts: &[NodeLayout],
    primitives: &[Primitive],
) -> Vec<Value> {
    let slot = |id| view_input::attribute_ref(tree, id, "data-slot");
    let rect_of = |id: NodeId| {
        let layout = layouts.iter().find(|layout| layout.node == id)?;
        Some(layout.rect)
    };
    layouts
        .iter()
        .filter(|layout| slot(layout.node) == Some("card"))
        .filter_map(|layout| {
            let node = tree.get(layout.node)?;
            let mut parts = serde_json::Map::new();
            let mut pending = node.children.clone();
            while let Some(id) = pending.pop() {
                let Some(child) = tree.get(id) else { continue };
                if let (Some(name), Some(rect)) = (slot(id), rect_of(id)) {
                    parts.insert(name.into(), json!(array(rect)));
                }
                pending.extend(child.children.iter().copied());
            }
            // A cover has no slot: it is the first child of a Card that has one.
            let covered = node
                .class
                .raw()
                .split_whitespace()
                .any(|class| class == "card-has-cover");
            if let Some(rect) = node
                .children
                .first()
                .filter(|_| covered)
                .and_then(|&id| rect_of(id))
            {
                parts.insert("card-cover".into(), json!(array(rect)));
            }
            Some(json!({
                "box": array(layout.rect),
                "size": view_input::attribute_ref(tree, layout.node, "data-size"),
                "parts": parts,
                "shapes": shapes(primitives, layout.rect),
            }))
        })
        .collect()
}

pub(super) fn array(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
}

fn color(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

/// Top left, top right, bottom right, bottom left.
fn corners(radii: CornerRadii) -> [f32; 4] {
    [
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
    ]
}

/// Each corner of a rounded box's contour, which starts after its top left one.
fn path_corners(contour: &[PathCommand]) -> Option<[f32; 4]> {
    let [PathCommand::MoveTo(_), edges @ .., PathCommand::Close] = contour else {
        return None;
    };
    if edges.len() != 8 {
        return None;
    }
    let mut found = [0.0; 4];
    for (at, pair) in edges.chunks(2).enumerate() {
        let [PathCommand::LineTo(from), PathCommand::CubicTo { to, .. }] = pair else {
            return None;
        };
        found[(at + 1) % 4] = (to.x - from.x).abs();
    }
    Some(found)
}

pub(super) fn shapes(primitives: &[Primitive], within: Rect) -> Vec<Value> {
    let reach = within.expand(PAINT_REACH);
    let mut transforms = vec![ActiveTransform::IDENTITY];
    let mut clips: Vec<(Rect, [f32; 4])> = Vec::new();
    let mut layers = 0_usize;
    let mut found = Vec::new();
    for primitive in primitives {
        let active = transforms[transforms.len() - 1];
        let scale = active.affine.a.hypot(active.affine.b);
        let placed = |rect| active.affine.transform_rect_bounds(rect);
        let path = |path: &mikui_graphics::PlacedVectorPath| {
            let radii = contours(&path.path.commands)
                .first()
                .and_then(|outer| path_corners(outer))
                .map(|radii| radii.map(|radius| radius * path.scale_px_per_unit));
            let shape =
                PaintedShape::path(path).map(|shape| (shape.rect, shape.fill, shape.border));
            // A path with no fill is a stroke, and is reported too.
            let (rect, fill, border) = shape.unwrap_or_else(|| {
                let bounds = path.path.bounds;
                let unit = path.scale_px_per_unit;
                let rect = Rect::new(
                    mikui_graphics::Point::new(
                        path.origin_px[0] + bounds.min.x * unit,
                        path.origin_px[1] - bounds.max.y * unit,
                    ),
                    mikui_graphics::Size::new(
                        (bounds.max.x - bounds.min.x) * unit,
                        (bounds.max.y - bounds.min.y) * unit,
                    ),
                );
                let stroke = path.stroke.as_ref();
                (
                    rect,
                    None,
                    stroke.map(|stroke| (path.stroke_color, stroke.width_px)),
                )
            });
            ("path", rect, fill, border, radii, None)
        };
        let shadow = |shadow: &mikui_graphics::Shadow| {
            let lift = json!({
                "blur": shadow.blur_radius,
                "spread": shadow.spread,
                "offset": [shadow.offset_x, shadow.offset_y],
            });
            (
                "shadow",
                shadow.rect,
                Some(shadow.color),
                None,
                Some(corners(shadow.corner_radii)),
                Some(lift),
            )
        };
        let shape = match primitive {
            Primitive::PushTransform(local) => {
                transforms.push(active.compose_local(*local));
                continue;
            }
            Primitive::PopTransform => {
                transforms.pop();
                continue;
            }
            Primitive::PushLayer(_) => {
                layers += 1;
                continue;
            }
            Primitive::PopLayer => {
                layers = layers.saturating_sub(1);
                continue;
            }
            // One `PopClip` closes any of these three.
            Primitive::PushClip(rect) | Primitive::PushSelectionPass(rect, _) => {
                clips.push((placed(*rect), [0.0; 4]));
                continue;
            }
            Primitive::PushClipRounded(rect, radii) => {
                clips.push((placed(*rect), corners(*radii).map(|r| r * scale)));
                continue;
            }
            Primitive::PopClip => {
                clips.pop();
                continue;
            }
            Primitive::Quad(quad) => (
                "quad",
                quad.rect,
                Some(quad.fill),
                quad.stroke.map(|stroke| (stroke.color, stroke.width)),
                Some(corners(quad.corner_radii)),
                None,
            ),
            Primitive::VectorPath(one) => path(one),
            Primitive::VectorPathWithBorder {
                fill,
                border,
                border_color,
            } => {
                let mut shape = path(fill);
                shape.3 = contours(&border.commands)
                    .get(1)
                    .map(|inner| (*border_color, super::left(inner) - fill.path.bounds.min.x));
                shape
            }
            Primitive::Shadow(one) => shadow(one),
            Primitive::BackdropWithShadow { shadow: one, .. } => shadow(one),
            Primitive::Backdrop(one) => (
                "backdrop",
                one.rect,
                None,
                None,
                Some(corners(one.corner_radii)),
                None,
            ),
            Primitive::Image(image) => (
                "image",
                image.rect,
                None,
                None,
                Some(corners(image.corner_radii)),
                None,
            ),
            _ => continue,
        };
        let (kind, rect, fill, border, radii, lift) = shape;
        if rect.origin.x < reach.origin.x
            || rect.origin.y < reach.origin.y
            || rect.width_end() > reach.width_end()
            || rect.height_end() > reach.height_end()
        {
            continue;
        }
        let clips: Vec<_> = clips
            .iter()
            .map(|&(rect, radii)| json!({"rect": array(rect), "radii": radii}))
            .collect();
        found.push(json!({
            "kind": kind,
            "rect": array(placed(rect)),
            "fill": fill.map(color),
            "border": border.map(|(ink, width)| json!({"color": color(ink), "width": width * scale})),
            "radii": radii.map(|radii| radii.map(|radius| radius * scale)),
            "shadow": lift,
            "opacity": active.opacity,
            "layers": layers,
            "clips": clips,
        }));
    }
    found
}
