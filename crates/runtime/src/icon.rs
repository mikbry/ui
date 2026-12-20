//! The image of an `Icon` element: parsed vector data, never SVG text (#1250).
//!
//! `mikui-core` parses no SVG, so an [`IconProps`](crate::IconProps) carries
//! the data an application (or the `mikui-svg` helper) already produced:
//!
//! - [`IconImage::Document`]: a [`mikui_vector::Document`], shared behind an
//!   `Arc` so cloning a tree does not copy the paths;
//! - [`IconImage::Status`]: the built-in status icon (a filled circle, with
//!   or without a halo), typed. Renderers get its data from
//!   [`status_document`], so every renderer draws the same circles.
//!
//! Both have a stable structured JSON form (see [`IconDocument`]) used by the
//! parity snapshot. That JSON is not SVG and is never parsed as SVG.

use std::sync::Arc;

use mikui_vector::{
    Affine2, Bounds, DashPattern, Document, FillRule, Gradient, GradientKind, LineCap, LineJoin,
    Paint, PathCommand, Shape, Stop, Stroke, Vec2, VectorPath, ViewBox,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// What an `Icon` element draws.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconImage {
    /// Vector data supplied by the caller.
    Document(IconDocument),
    /// The built-in status icon (`Icon::status`, `Icon::status_with_halo`): a
    /// filled circle painted with the icon's colour, and with `halo` an outer
    /// circle at 35 % opacity behind it. Its data is [`status_document`].
    Status { halo: bool },
}

impl IconImage {
    /// The vector data to draw: the caller's document, or the status icon's.
    pub fn to_document(&self) -> Arc<Document> {
        match self {
            Self::Document(document) => Arc::clone(document.shared()),
            Self::Status { halo } => Arc::new(status_document(*halo)),
        }
    }
}

/// A shared, comparable, serialisable [`mikui_vector::Document`].
///
/// Equality compares every float by its bit pattern, so [`Eq`] is lawful
/// (`NaN == NaN`, `0.0 != -0.0`). The JSON form is a structured object:
///
/// ```json
/// {
///   "width": null, "height": null,
///   "view_box": {"min_x": 0.0, "min_y": 0.0, "width": 24.0, "height": 24.0},
///   "shapes": [{
///     "path": {
///       "commands": [{"move_to": [20.0, -6.0]}, {"line_to": [9.0, -17.0]}, "close"],
///       "fill_rule": "non_zero",
///       "transform": [1.0, -0.0, -0.0, 1.0, 0.0, -0.0],
///       "bounds": {"min": [9.0, -17.0], "max": [20.0, -6.0]}
///     },
///     "fill": null,
///     "fill_path": null,
///     "stroke": {
///       "width": 2.0, "cap": "round", "join": "round", "dash": null,
///       "paint": {"current_color": {"opacity": 1.0}}
///     }
///   }]
/// }
/// ```
///
/// A document holding a non-finite number cannot be written as JSON.
#[derive(Clone, Debug)]
pub struct IconDocument(Arc<Document>);

impl IconDocument {
    pub fn new(document: Document) -> Self {
        Self(Arc::new(document))
    }

    pub fn document(&self) -> &Document {
        &self.0
    }

    /// The shared handle; renderers key their caches on its pointer.
    pub fn shared(&self) -> &Arc<Document> {
        &self.0
    }
}

impl From<Document> for IconDocument {
    fn from(document: Document) -> Self {
        Self::new(document)
    }
}

impl PartialEq for IconDocument {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || document_eq(&self.0, &other.0)
    }
}

impl Eq for IconDocument {}

// ---- the status icon ----------------------------------------------------

/// The circles of a status icon, outermost first, as
/// `(diameter as a fraction of the icon's side, opacity)`, or `None` when
/// `image` is not the status icon.
///
/// For renderers that draw the status icon without a vector lane (Graphics
/// without the `slug` feature draws each circle as a fully rounded quad).
#[doc(hidden)]
pub fn status_circles(image: &IconImage) -> Option<&'static [(f32, f32)]> {
    match image {
        IconImage::Status { halo: false } => Some(&[(1.0, 1.0)]),
        IconImage::Status { halo: true } => Some(&[(1.0, 0.35), (2.0 / 3.0, 1.0)]),
        IconImage::Document(_) => None,
    }
}

/// The data of the status icon, built directly from paths: a filled circle of
/// radius 8 in a 16-unit box, or with `halo` a 24-unit box holding an outer
/// circle of radius 12 at 35 % opacity behind the radius-8 circle. Both are
/// painted with `currentColor`.
///
/// The circles use the four-cubic approximation, the y-flip and the transform
/// that `mikui_svg::parse_svg` gives a `<circle>`, so this is bit-for-bit the
/// document the former SVG text parsed to (`mikui-svg`'s `icon_from_source`
/// test pins that).
pub fn status_document(halo: bool) -> Document {
    if halo {
        Document {
            width: None,
            height: None,
            view_box: Some(ViewBox {
                min_x: 0.0,
                min_y: 0.0,
                width: 24.0,
                height: 24.0,
            }),
            shapes: vec![
                circle_shape(12.0, 12.0, 12.0, 0.35),
                circle_shape(12.0, 12.0, 8.0, 1.0),
            ],
        }
    } else {
        Document {
            width: None,
            height: None,
            view_box: Some(ViewBox {
                min_x: 0.0,
                min_y: 0.0,
                width: 16.0,
                height: 16.0,
            }),
            shapes: vec![circle_shape(8.0, 8.0, 8.0, 1.0)],
        }
    }
}

/// A `currentColor`-filled circle, in `mikui-vector`'s y-up space.
fn circle_shape(cx: f32, cy: f32, r: f32, opacity: f32) -> Shape {
    const K: f32 = 0.552_284_8;
    let k = K * r;
    // Authored in y-down space, then flipped: the same two steps the parser takes.
    let authored = [
        PathCommand::MoveTo(Vec2::new(cx + r, cy)),
        PathCommand::CubicTo {
            control1: Vec2::new(cx + r, cy + k),
            control2: Vec2::new(cx + k, cy + r),
            to: Vec2::new(cx, cy + r),
        },
        PathCommand::CubicTo {
            control1: Vec2::new(cx - k, cy + r),
            control2: Vec2::new(cx - r, cy + k),
            to: Vec2::new(cx - r, cy),
        },
        PathCommand::CubicTo {
            control1: Vec2::new(cx - r, cy - k),
            control2: Vec2::new(cx - k, cy - r),
            to: Vec2::new(cx, cy - r),
        },
        PathCommand::CubicTo {
            control1: Vec2::new(cx + k, cy - r),
            control2: Vec2::new(cx + r, cy - k),
            to: Vec2::new(cx + r, cy),
        },
        PathCommand::Close,
    ];
    let flip = |p: Vec2| Vec2::new(p.x, -p.y);
    let commands: Vec<PathCommand> = authored
        .iter()
        .map(|command| match *command {
            PathCommand::MoveTo(p) => PathCommand::MoveTo(flip(p)),
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => PathCommand::CubicTo {
                control1: flip(control1),
                control2: flip(control2),
                to: flip(to),
            },
            other => other,
        })
        .collect();
    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for command in &commands {
        let mut visit = |p: Vec2| {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        };
        match *command {
            PathCommand::MoveTo(p) => visit(p),
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => {
                visit(control1);
                visit(control2);
                visit(to);
            }
            _ => {}
        }
    }
    let path = VectorPath {
        commands,
        fill: FillRule::NonZero,
        // The y-flip of the identity: `-0.0` entries, exactly as the parser writes them.
        transform: Affine2 {
            a: 1.0,
            b: -0.0,
            c: -0.0,
            d: 1.0,
            tx: 0.0,
            ty: -0.0,
        },
        bounds: Bounds::new(Vec2::new(min_x, min_y), Vec2::new(max_x, max_y)),
    };
    Shape {
        // A circle is closed, so its fill outline is its centerline.
        fill_path: Some(path.clone()),
        path,
        fill: Some(Paint::CurrentColor { opacity }),
        stroke: None,
    }
}

// ---- equality (floats by bit pattern) -----------------------------------

fn fb(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

fn opt_eq<T>(a: &Option<T>, b: &Option<T>, eq: impl Fn(&T, &T) -> bool) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn vec_eq<T>(a: &[T], b: &[T], eq: impl Fn(&T, &T) -> bool) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| eq(a, b))
}

fn document_eq(a: &Document, b: &Document) -> bool {
    opt_eq(&a.width, &b.width, |a, b| fb(*a, *b))
        && opt_eq(&a.height, &b.height, |a, b| fb(*a, *b))
        && opt_eq(&a.view_box, &b.view_box, |a, b| {
            fb(a.min_x, b.min_x)
                && fb(a.min_y, b.min_y)
                && fb(a.width, b.width)
                && fb(a.height, b.height)
        })
        && vec_eq(&a.shapes, &b.shapes, shape_eq)
}

fn shape_eq(a: &Shape, b: &Shape) -> bool {
    path_eq(&a.path, &b.path)
        && opt_eq(&a.fill, &b.fill, paint_eq)
        && opt_eq(&a.fill_path, &b.fill_path, path_eq)
        && opt_eq(&a.stroke, &b.stroke, |a, b| {
            stroke_eq(&a.0, &b.0) && paint_eq(&a.1, &b.1)
        })
}

fn vec2_eq(a: Vec2, b: Vec2) -> bool {
    fb(a.x, b.x) && fb(a.y, b.y)
}

fn command_eq(a: &PathCommand, b: &PathCommand) -> bool {
    match (a, b) {
        (PathCommand::MoveTo(a), PathCommand::MoveTo(b))
        | (PathCommand::LineTo(a), PathCommand::LineTo(b)) => vec2_eq(*a, *b),
        (
            PathCommand::QuadTo {
                control: ca,
                to: ta,
            },
            PathCommand::QuadTo {
                control: cb,
                to: tb,
            },
        ) => vec2_eq(*ca, *cb) && vec2_eq(*ta, *tb),
        (
            PathCommand::CubicTo {
                control1: c1a,
                control2: c2a,
                to: ta,
            },
            PathCommand::CubicTo {
                control1: c1b,
                control2: c2b,
                to: tb,
            },
        ) => vec2_eq(*c1a, *c1b) && vec2_eq(*c2a, *c2b) && vec2_eq(*ta, *tb),
        (PathCommand::Close, PathCommand::Close) => true,
        // `PathCommand` is `#[non_exhaustive]`: a command this crate does not
        // know falls back to its own `PartialEq`.
        _ => a == b,
    }
}

fn path_eq(a: &VectorPath, b: &VectorPath) -> bool {
    vec_eq(&a.commands, &b.commands, command_eq)
        && a.fill == b.fill
        && [a.transform.a, a.transform.b, a.transform.c, a.transform.d]
            .into_iter()
            .chain([a.transform.tx, a.transform.ty])
            .zip(
                [b.transform.a, b.transform.b, b.transform.c, b.transform.d]
                    .into_iter()
                    .chain([b.transform.tx, b.transform.ty]),
            )
            .all(|(a, b)| fb(a, b))
        && vec2_eq(a.bounds.min, b.bounds.min)
        && vec2_eq(a.bounds.max, b.bounds.max)
}

fn color_eq(a: &mikui_vector::Color, b: &mikui_vector::Color) -> bool {
    fb(a.r, b.r) && fb(a.g, b.g) && fb(a.b, b.b) && fb(a.a, b.a)
}

fn paint_eq(a: &Paint, b: &Paint) -> bool {
    match (a, b) {
        (Paint::Solid(a), Paint::Solid(b)) => color_eq(a, b),
        (Paint::CurrentColor { opacity: a }, Paint::CurrentColor { opacity: b }) => fb(*a, *b),
        (Paint::Gradient(a), Paint::Gradient(b)) => gradient_eq(a, b),
        _ => false,
    }
}

fn gradient_eq(a: &Gradient, b: &Gradient) -> bool {
    let kind = match (a.kind, b.kind) {
        (
            GradientKind::Linear {
                x1: a1,
                y1: b1,
                x2: c1,
                y2: d1,
            },
            GradientKind::Linear {
                x1: a2,
                y1: b2,
                x2: c2,
                y2: d2,
            },
        ) => fb(a1, a2) && fb(b1, b2) && fb(c1, c2) && fb(d1, d2),
        (
            GradientKind::Radial {
                cx: a1,
                cy: b1,
                rx: c1,
                ry: d1,
            },
            GradientKind::Radial {
                cx: a2,
                cy: b2,
                rx: c2,
                ry: d2,
            },
        ) => fb(a1, a2) && fb(b1, b2) && fb(c1, c2) && fb(d1, d2),
        _ => false,
    };
    kind && vec_eq(&a.stops, &b.stops, |a, b| {
        fb(a.offset, b.offset) && color_eq(&a.color, &b.color)
    })
}

fn stroke_eq(a: &Stroke, b: &Stroke) -> bool {
    fb(a.width_px, b.width_px)
        && a.cap == b.cap
        && a.join == b.join
        && opt_eq(&a.dash, &b.dash, |a, b| {
            fb(a.offset, b.offset) && vec_eq(&a.intervals, &b.intervals, |a, b| fb(*a, *b))
        })
}

// ---- JSON form ----------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct DocumentJson {
    width: Option<f32>,
    height: Option<f32>,
    view_box: Option<ViewBoxJson>,
    shapes: Vec<ShapeJson>,
}

#[derive(Serialize, Deserialize)]
struct ViewBoxJson {
    min_x: f32,
    min_y: f32,
    width: f32,
    height: f32,
}

#[derive(Serialize, Deserialize)]
struct ShapeJson {
    path: PathJson,
    fill: Option<PaintJson>,
    fill_path: Option<PathJson>,
    stroke: Option<StrokeJson>,
}

#[derive(Serialize, Deserialize)]
struct PathJson {
    commands: Vec<CommandJson>,
    fill_rule: FillRuleJson,
    /// `[a, b, c, d, tx, ty]`.
    transform: [f32; 6],
    bounds: BoundsJson,
}

#[derive(Serialize, Deserialize)]
struct BoundsJson {
    min: [f32; 2],
    max: [f32; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CommandJson {
    MoveTo([f32; 2]),
    LineTo([f32; 2]),
    QuadTo {
        control: [f32; 2],
        to: [f32; 2],
    },
    CubicTo {
        control1: [f32; 2],
        control2: [f32; 2],
        to: [f32; 2],
    },
    Close,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FillRuleJson {
    NonZero,
    EvenOdd,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CapJson {
    Butt,
    Round,
    Square,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum JoinJson {
    Miter,
    Round,
    Bevel,
}

#[derive(Serialize, Deserialize)]
struct StrokeJson {
    width: f32,
    cap: CapJson,
    join: JoinJson,
    dash: Option<DashJson>,
    paint: PaintJson,
}

#[derive(Serialize, Deserialize)]
struct DashJson {
    intervals: Vec<f32>,
    offset: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PaintJson {
    /// `[r, g, b, a]`, straight alpha.
    Solid([f32; 4]),
    CurrentColor {
        opacity: f32,
    },
    Gradient(GradientJson),
}

#[derive(Serialize, Deserialize)]
struct GradientJson {
    kind: GradientKindJson,
    stops: Vec<StopJson>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum GradientKindJson {
    Linear { x1: f32, y1: f32, x2: f32, y2: f32 },
    Radial { cx: f32, cy: f32, rx: f32, ry: f32 },
}

#[derive(Serialize, Deserialize)]
struct StopJson {
    offset: f32,
    color: [f32; 4],
}

fn p(v: Vec2) -> [f32; 2] {
    [v.x, v.y]
}

fn v([x, y]: [f32; 2]) -> Vec2 {
    Vec2::new(x, y)
}

fn rgba(c: &mikui_vector::Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

fn unrgba([r, g, b, a]: [f32; 4]) -> mikui_vector::Color {
    mikui_vector::Color { r, g, b, a }
}

/// `Err` names the part of a document the JSON form has no spelling for (the
/// vector enums are `#[non_exhaustive]`).
fn document_to_json(d: &Document) -> Result<DocumentJson, &'static str> {
    Ok(DocumentJson {
        width: d.width,
        height: d.height,
        view_box: d.view_box.map(|b| ViewBoxJson {
            min_x: b.min_x,
            min_y: b.min_y,
            width: b.width,
            height: b.height,
        }),
        shapes: d
            .shapes
            .iter()
            .map(shape_to_json)
            .collect::<Result<_, _>>()?,
    })
}

fn shape_to_json(s: &Shape) -> Result<ShapeJson, &'static str> {
    Ok(ShapeJson {
        path: path_to_json(&s.path)?,
        fill: s.fill.as_ref().map(paint_to_json),
        fill_path: s.fill_path.as_ref().map(path_to_json).transpose()?,
        stroke: s
            .stroke
            .as_ref()
            .map(|(stroke, paint)| {
                Ok(StrokeJson {
                    width: stroke.width_px,
                    cap: match stroke.cap {
                        LineCap::Butt => CapJson::Butt,
                        LineCap::Round => CapJson::Round,
                        LineCap::Square => CapJson::Square,
                        _ => return Err("unsupported line cap"),
                    },
                    join: match stroke.join {
                        LineJoin::Miter => JoinJson::Miter,
                        LineJoin::Round => JoinJson::Round,
                        LineJoin::Bevel => JoinJson::Bevel,
                        _ => return Err("unsupported line join"),
                    },
                    dash: stroke.dash.as_ref().map(|d| DashJson {
                        intervals: d.intervals.clone(),
                        offset: d.offset,
                    }),
                    paint: paint_to_json(paint),
                })
            })
            .transpose()?,
    })
}

fn path_to_json(path: &VectorPath) -> Result<PathJson, &'static str> {
    let t = path.transform;
    Ok(PathJson {
        commands: path
            .commands
            .iter()
            .map(|command| match *command {
                PathCommand::MoveTo(a) => Ok(CommandJson::MoveTo(p(a))),
                PathCommand::LineTo(a) => Ok(CommandJson::LineTo(p(a))),
                PathCommand::QuadTo { control, to } => Ok(CommandJson::QuadTo {
                    control: p(control),
                    to: p(to),
                }),
                PathCommand::CubicTo {
                    control1,
                    control2,
                    to,
                } => Ok(CommandJson::CubicTo {
                    control1: p(control1),
                    control2: p(control2),
                    to: p(to),
                }),
                PathCommand::Close => Ok(CommandJson::Close),
                _ => Err("unsupported path command"),
            })
            .collect::<Result<_, _>>()?,
        fill_rule: match path.fill {
            FillRule::NonZero => FillRuleJson::NonZero,
            FillRule::EvenOdd => FillRuleJson::EvenOdd,
            _ => return Err("unsupported fill rule"),
        },
        transform: [t.a, t.b, t.c, t.d, t.tx, t.ty],
        bounds: BoundsJson {
            min: p(path.bounds.min),
            max: p(path.bounds.max),
        },
    })
}

fn paint_to_json(paint: &Paint) -> PaintJson {
    match paint {
        Paint::Solid(c) => PaintJson::Solid(rgba(c)),
        Paint::CurrentColor { opacity } => PaintJson::CurrentColor { opacity: *opacity },
        Paint::Gradient(g) => PaintJson::Gradient(GradientJson {
            kind: match g.kind {
                GradientKind::Linear { x1, y1, x2, y2 } => {
                    GradientKindJson::Linear { x1, y1, x2, y2 }
                }
                GradientKind::Radial { cx, cy, rx, ry } => {
                    GradientKindJson::Radial { cx, cy, rx, ry }
                }
            },
            stops: g
                .stops
                .iter()
                .map(|s| StopJson {
                    offset: s.offset,
                    color: rgba(&s.color),
                })
                .collect(),
        }),
    }
}

fn document_from_json(d: DocumentJson) -> Document {
    Document {
        width: d.width,
        height: d.height,
        view_box: d.view_box.map(|b| ViewBox {
            min_x: b.min_x,
            min_y: b.min_y,
            width: b.width,
            height: b.height,
        }),
        shapes: d.shapes.into_iter().map(shape_from_json).collect(),
    }
}

fn shape_from_json(s: ShapeJson) -> Shape {
    Shape {
        path: path_from_json(s.path),
        fill: s.fill.map(paint_from_json),
        fill_path: s.fill_path.map(path_from_json),
        stroke: s.stroke.map(|s| {
            let stroke = Stroke {
                width_px: s.width,
                cap: match s.cap {
                    CapJson::Butt => LineCap::Butt,
                    CapJson::Round => LineCap::Round,
                    CapJson::Square => LineCap::Square,
                },
                join: match s.join {
                    JoinJson::Miter => LineJoin::Miter,
                    JoinJson::Round => LineJoin::Round,
                    JoinJson::Bevel => LineJoin::Bevel,
                },
                dash: s.dash.map(|d| DashPattern::new(d.intervals, d.offset)),
            };
            (stroke, paint_from_json(s.paint))
        }),
    }
}

fn path_from_json(path: PathJson) -> VectorPath {
    let [a, b, c, d, tx, ty] = path.transform;
    VectorPath {
        commands: path
            .commands
            .into_iter()
            .map(|command| match command {
                CommandJson::MoveTo(a) => PathCommand::MoveTo(v(a)),
                CommandJson::LineTo(a) => PathCommand::LineTo(v(a)),
                CommandJson::QuadTo { control, to } => PathCommand::QuadTo {
                    control: v(control),
                    to: v(to),
                },
                CommandJson::CubicTo {
                    control1,
                    control2,
                    to,
                } => PathCommand::CubicTo {
                    control1: v(control1),
                    control2: v(control2),
                    to: v(to),
                },
                CommandJson::Close => PathCommand::Close,
            })
            .collect(),
        fill: match path.fill_rule {
            FillRuleJson::NonZero => FillRule::NonZero,
            FillRuleJson::EvenOdd => FillRule::EvenOdd,
        },
        transform: Affine2 { a, b, c, d, tx, ty },
        bounds: Bounds::new(v(path.bounds.min), v(path.bounds.max)),
    }
}

fn paint_from_json(paint: PaintJson) -> Paint {
    match paint {
        PaintJson::Solid(c) => Paint::Solid(unrgba(c)),
        PaintJson::CurrentColor { opacity } => Paint::CurrentColor { opacity },
        PaintJson::Gradient(g) => Paint::Gradient(Gradient {
            kind: match g.kind {
                GradientKindJson::Linear { x1, y1, x2, y2 } => {
                    GradientKind::Linear { x1, y1, x2, y2 }
                }
                GradientKindJson::Radial { cx, cy, rx, ry } => {
                    GradientKind::Radial { cx, cy, rx, ry }
                }
            },
            stops: g
                .stops
                .into_iter()
                .map(|s| Stop {
                    offset: s.offset,
                    color: unrgba(s.color),
                })
                .collect(),
        }),
    }
}

impl Serialize for IconDocument {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        document_to_json(&self.0)
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for IconDocument {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        DocumentJson::deserialize(deserializer).map(|json| Self::new(document_from_json(json)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroked() -> Document {
        let path = VectorPath {
            commands: vec![
                PathCommand::MoveTo(Vec2::new(20.0, -6.0)),
                PathCommand::LineTo(Vec2::new(9.0, -17.0)),
                PathCommand::QuadTo {
                    control: Vec2::new(0.1, 0.2),
                    to: Vec2::new(1.0 / 3.0, -0.0),
                },
                PathCommand::CubicTo {
                    control1: Vec2::new(1.5, 2.5),
                    control2: Vec2::new(-3.25, 4.0),
                    to: Vec2::new(5.0, 6.0),
                },
                PathCommand::Close,
            ],
            fill: FillRule::EvenOdd,
            transform: Affine2 {
                a: 1.0,
                b: -0.0,
                c: -0.0,
                d: 1.0,
                tx: 0.125,
                ty: -0.0,
            },
            bounds: Bounds::new(Vec2::new(-3.25, -17.0), Vec2::new(20.0, 6.0)),
        };
        let mut stroke = Stroke::new(2.0);
        stroke.cap = LineCap::Round;
        stroke.join = LineJoin::Bevel;
        stroke.dash = Some(DashPattern::new(vec![4.0, 2.0], 1.0));
        Document {
            width: Some(24.0),
            height: None,
            view_box: Some(ViewBox {
                min_x: 0.0,
                min_y: -1.0,
                width: 24.0,
                height: 24.0,
            }),
            shapes: vec![
                Shape {
                    path: path.clone(),
                    fill: Some(Paint::Solid(mikui_vector::Color {
                        r: 1.0,
                        g: 0.5,
                        b: 0.25,
                        a: 0.7,
                    })),
                    fill_path: Some(path.clone()),
                    stroke: Some((stroke, Paint::CurrentColor { opacity: 0.35 })),
                },
                Shape {
                    path: path.clone(),
                    fill: Some(Paint::Gradient(Gradient {
                        kind: GradientKind::Radial {
                            cx: 0.5,
                            cy: 0.5,
                            rx: 0.5,
                            ry: 0.25,
                        },
                        stops: vec![
                            Stop {
                                offset: 0.0,
                                color: mikui_vector::Color::BLACK,
                            },
                            Stop {
                                offset: 1.0,
                                color: mikui_vector::Color {
                                    r: 0.3,
                                    g: 0.2,
                                    b: 0.1,
                                    a: 1.0,
                                },
                            },
                        ],
                    })),
                    fill_path: Some(path),
                    stroke: None,
                },
            ],
        }
    }

    #[test]
    fn the_json_form_round_trips_bit_for_bit() {
        for document in [
            stroked(),
            status_document(false),
            status_document(true),
            Document {
                width: None,
                height: None,
                view_box: None,
                shapes: vec![],
            },
        ] {
            let image = IconImage::Document(IconDocument::new(document));
            let json = serde_json::to_string(&image).unwrap();
            let back: IconImage = serde_json::from_str(&json).unwrap();
            assert_eq!(back, image, "{json}");
        }
        let status = IconImage::Status { halo: true };
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, r#"{"Status":{"halo":true}}"#);
        assert_eq!(serde_json::from_str::<IconImage>(&json).unwrap(), status);
    }

    #[test]
    fn arbitrary_finite_floats_survive_the_json_round_trip() {
        // A cheap xorshift over bit patterns: every finite f32 must come back
        // with the same bits.
        let mut state = 0x9E37_79B9u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let mut commands = Vec::new();
        while commands.len() < 2000 {
            let (x, y) = (f32::from_bits(next()), f32::from_bits(next()));
            if x.is_finite() && y.is_finite() {
                commands.push(PathCommand::LineTo(Vec2::new(x, y)));
            }
        }
        let mut document = stroked();
        document.shapes[0].path.commands = commands;
        let image = IconImage::Document(IconDocument::new(document));
        let json = serde_json::to_string(&image).unwrap();
        assert_eq!(serde_json::from_str::<IconImage>(&json).unwrap(), image);
    }

    #[test]
    fn equality_compares_floats_by_bits() {
        let a = IconDocument::new(stroked());
        assert_eq!(a, IconDocument::new(stroked()));
        let mut other = stroked();
        other.shapes[0].path.transform.tx = -0.125;
        assert_ne!(a, IconDocument::new(other));
        let mut zero = stroked();
        zero.shapes[0].path.transform.a = -0.0;
        assert_ne!(a, IconDocument::new(zero), "0.0 and -0.0 differ");
        let mut nan = stroked();
        nan.width = Some(f32::NAN);
        let nan = IconDocument::new(nan);
        assert_eq!(nan, IconDocument::new(nan.document().clone()), "NaN == NaN");
    }

    #[test]
    fn a_status_image_is_typed_and_has_circles_and_data() {
        let plain = IconImage::Status { halo: false };
        let halo = IconImage::Status { halo: true };
        assert_eq!(status_circles(&plain), Some(&[(1.0, 1.0)][..]));
        assert_eq!(
            status_circles(&halo),
            Some(&[(1.0, 0.35), (2.0 / 3.0, 1.0)][..])
        );
        let custom = IconImage::Document(IconDocument::new(status_document(false)));
        assert_eq!(status_circles(&custom), None);
        assert_eq!(plain.to_document().shapes.len(), 1);
        assert_eq!(halo.to_document().shapes.len(), 2);
    }
}
