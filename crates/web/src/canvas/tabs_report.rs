//! What a browser check reads of the painted `Tabs`.

use mikui_core::components::tabs::{self, Orientation, TabsPart, Variant};
use mikui_runtime::view_geometry::ElementAttributes;
use serde_json::{json, Value};

use super::*;

fn array(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
}

fn holds(rect: Rect, at: Point) -> bool {
    at.x >= rect.origin.x
        && at.y >= rect.origin.y
        && at.x < rect.width_end()
        && at.y < rect.height_end()
}

fn ink(color: mikui_graphics::Color) -> [f32; 4] {
    [color.r, color.g, color.b, color.a]
}

/// The blurred shadows cast by boxes in `within`, with the clip on each.
fn shadows(primitives: &[Primitive], within: Rect) -> Vec<Value> {
    let mut clips = Vec::new();
    let mut found = Vec::new();
    for primitive in primitives {
        match primitive {
            Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => clips.push(*rect),
            Primitive::PopClip => {
                clips.pop();
            }
            Primitive::Shadow(shadow) if holds(within, shadow.rect.center()) => {
                let radii = shadow.corner_radii;
                found.push(json!({
                    "rect": array(shadow.rect),
                    "blur": shadow.blur_radius,
                    "spread": shadow.spread,
                    "offset": [shadow.offset_x, shadow.offset_y],
                    "color": ink(shadow.color),
                    "radii": [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left],
                    "clip": clips.last().copied().map(array),
                }));
            }
            _ => {}
        }
    }
    found
}

/// The texts that start in `within`, with the alpha at which each shows.
fn texts(primitives: &[Primitive], within: Rect, linear: bool) -> Vec<Value> {
    primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text(text) if holds(within.expand(0.5), text.rect.origin) => {
                let color = text.style.color;
                Some(json!({
                    "text": text.content,
                    "color": ink(color),
                    "shown": mikui_graphics::debug_text_shown_alpha(color, linear),
                }))
            }
            _ => None,
        })
        .collect()
}

/// The colours of the paths that draw the icon in `within`.
fn drawn(primitives: &[Primitive], within: Rect) -> Vec<[f32; 4]> {
    primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::VectorPath(path) => {
                let at = Point::new(path.origin_px[0], path.origin_px[1]);
                holds(within.expand(1.), at)
                    .then(|| ink(path.fill_color.unwrap_or(path.stroke_color)))
            }
            Primitive::Icon(icon) => holds(within, icon.rect.center()).then(|| ink(icon.tint)),
            _ => None,
        })
        .collect()
}

pub(super) fn report(app: &CanvasApp, primitives: &[Primitive], linear: bool) -> Vec<Value> {
    let tree = app.core.tree();
    let rect_of = |id: NodeId| {
        app.layouts
            .iter()
            .find(|layout| layout.node == id)
            .map(|layout| layout.rect)
    };
    let part = |id: NodeId| {
        let rect = rect_of(id)?;
        let hits: Vec<_> = app
            .hit_tests
            .iter()
            .filter(|hit| hit.node == id)
            .map(|hit| array(hit.rect))
            .collect();
        let attributes: serde_json::Map<_, _> = tree
            .presentation::<ElementAttributes>(id)
            .map(|held| held.0.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|(name, value)| ((*name).to_owned(), json!(value)))
            .collect();
        Some(json!({
            "box": array(rect),
            "hits": hits,
            "focused": app.interaction.focused_node == Some(id),
            "ring": app.interaction.ring_focus(tree) == Some(id),
            "attributes": attributes,
        }))
    };
    app.layouts
        .iter()
        .filter(|layout| {
            tabs::element(tree, layout.node).is_some_and(|found| found.part == TabsPart::List)
        })
        .filter_map(|layout| {
            let reading = tabs::read(tree, layout.node)?;
            let root = tree.get(layout.node)?.parent?;
            let bounds = rect_of(root)?;
            let triggers: Vec<_> = reading
                .triggers
                .iter()
                .filter_map(|&id| {
                    let element = tabs::element(tree, id)?;
                    let mut found = part(id)?;
                    found["variant"] = json!(match element.variant {
                        Variant::Default => "default",
                        Variant::Line => "line",
                    });
                    found["orientation"] = json!(match element.orientation {
                        Orientation::Horizontal => "horizontal",
                        Orientation::Vertical => "vertical",
                    });
                    found["selected"] = json!(element.selected);
                    found["disabled"] = json!(element.disabled);
                    found["icon"] = tree
                        .get(id)?
                        .children
                        .iter()
                        .find(|&&child| {
                            matches!(
                                tree.get(child).map(|node| &node.kind),
                                Some(NodeKind::Icon(_))
                            )
                        })
                        .and_then(|&icon| {
                            let rect = rect_of(icon)?;
                            Some(json!({"box": array(rect), "colors": drawn(primitives, rect)}))
                        })
                        .unwrap_or(Value::Null);
                    found["texts"] = json!(texts(primitives, rect_of(id)?, linear));
                    Some(found)
                })
                .collect();
            let shown = reading
                .selected
                .and_then(|at| reading.panels.get(at).copied().flatten());
            let panel = shown.and_then(part).map(|mut found| {
                found["texts"] = shown
                    .and_then(rect_of)
                    .map_or(Value::Null, |rect| json!(texts(primitives, rect, linear)));
                found
            });
            // Every panel that shows, with the place of its tab.
            let panels: Vec<_> = reading
                .panels
                .iter()
                .enumerate()
                .filter_map(|(at, &id)| {
                    let id =
                        id.filter(|&id| !tree.is_hidden_at_viewport(id, app.logical_size.0))?;
                    let mut found = part(id)?;
                    found["panel"] = json!(at);
                    Some(found)
                })
                .collect();
            Some(json!({
                "panels": panels,
                "root": part(root)?,
                "list": part(layout.node)?,
                "triggers": triggers,
                "panel": panel,
                "shapes": painted_shapes(primitives, bounds, false),
                "shadows": shadows(primitives, bounds.expand(PAINT_REACH)),
            }))
        })
        .collect()
}
