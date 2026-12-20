//! The parsed-document data types. Moved from `mikui-svg` (#1250); the XML
//! walk, the allowlist and `parse_svg` stay there.

use crate::paint::Paint;
use crate::path::VectorPath;
use crate::stroke::Stroke;

/// A parsed, render-ready sanitized-subset document.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// The root `<svg>` element's declared size/viewBox, if any — carried
    /// through for a host's own placement math; this crate applies no
    /// implicit viewBox→viewport scale itself (no `preserveAspectRatio`
    /// support, see the module docs).
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub view_box: Option<ViewBox>,
    /// Every renderable shape, in document order. A shape inside `<defs>`
    /// is validated but never appears here.
    pub shapes: Vec<Shape>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewBox {
    pub min_x: f32,
    pub min_y: f32,
    pub width: f32,
    pub height: f32,
}

/// One lowered, paintable shape. Geometry is already in `mikui-vector`'s
/// y-up convention — see the crate-level y-flip note in `mikui_svg::transform`.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The centerline exactly as authored — use this (with `stroke`) to
    /// stroke the shape. An open subpath (no `Z`) stays open here.
    pub path: VectorPath,
    pub fill: Option<Paint>,
    /// `path`'s geometry with every open subpath implicitly closed for area
    /// computation, per SVG's "closed for filling, open for stroking" rule.
    /// `Some` exactly when `fill` is `Some`; use this one (never `path`) to
    /// fill the shape.
    pub fill_path: Option<VectorPath>,
    pub stroke: Option<(Stroke, Paint)>,
}
