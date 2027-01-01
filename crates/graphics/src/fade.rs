//! The opacity of a filled shape, painted as a browser blends it.

use mikui_runtime::view_geometry::GroupOpacity;
use mikui_runtime::{AppTree, NodeId};

use crate::components::{composite_over, BlendSpace};
use crate::theme::css_neutral_fill;
use crate::types::{Color, CornerRadii, Primitive, Quad, Rect};

/// What CSS `opacity` on a group shows of `color`, which lies over `under` in
/// the group, over an opaque `backdrop`. The result is opaque, so a target that
/// blends in linear light shows it too; only partly covered pixels differ.
pub(crate) fn dimmed_color(color: Color, under: Color, backdrop: Color, opacity: f32) -> Color {
    if color.a <= 0.0 {
        return color;
    }
    let over = |color, under| composite_over(color, under, BlendSpace::SrgbDirect);
    over(over(color, under).multiply_alpha(opacity), backdrop)
}

/// The box a Slider's thumb ring shows over what was painted before it. The
/// ring is one shape of one colour, corrected for the page: where it crosses an
/// opaque shape that does not hold all of it, such as the track or the range,
/// paint over that part what CSS shows there, inside the same round clips.
pub(crate) fn ring_crossings(painted: &[Primitive], ring: Quad, color: Color) -> Vec<Primitive> {
    let mut patches = Vec::new();
    let start = painted
        .iter()
        .rposition(|primitive| match primitive {
            Primitive::Quad(quad) => {
                quad.rect.intersect(ring.rect) == ring.rect && quad.fill.a >= 1.0
            }
            Primitive::PushClip(_)
            | Primitive::PushClipRounded(..)
            | Primitive::PopClip
            | Primitive::PushTextSmoothing(_)
            | Primitive::PopTextSmoothing => false,
            _ => true,
        })
        .map_or(0, |index| index + 1);
    let mut clips: Vec<(Rect, Option<CornerRadii>)> = Vec::new();
    let mut crossed = Vec::new();
    for primitive in &painted[start..] {
        match primitive {
            Primitive::PushClip(rect) => clips.push((*rect, None)),
            Primitive::PushClipRounded(rect, radii) => clips.push((*rect, Some(*radii))),
            Primitive::PopClip => {
                clips.pop();
            }
            Primitive::Quad(under) if under.fill.a >= 1.0 => {
                let shown = clips
                    .iter()
                    .fold(under.rect, |rect, &(clip, _)| rect.intersect(clip));
                let both = shown.intersect(ring.rect);
                if both.size.width > 0.0 && both.size.height > 0.0 {
                    let round = clips
                        .iter()
                        .filter_map(|&(clip, radii)| Some((clip, radii?)));
                    let masks: Vec<_> = round.chain([(shown, under.corner_radii)]).collect();
                    crossed.push((masks, under.fill));
                }
            }
            _ => {}
        }
    }
    for (masks, under) in crossed {
        let depth = masks.len();
        patches.extend(
            masks
                .into_iter()
                .map(|(rect, radii)| Primitive::PushClipRounded(rect, radii)),
        );
        patches.push(Primitive::Quad(Quad {
            fill: composite_over(color, under, BlendSpace::SrgbDirect),
            ..ring
        }));
        patches.extend(std::iter::repeat_n(Primitive::PopClip, depth));
    }
    patches
}

/// Whether the walker gives the colours of `node`, a marked group at `opacity`,
/// to [`dim_group`]: that needs a flat backdrop. What paints such a group hands
/// over the CSS colours, not ones corrected for the target.
pub(crate) fn dims_as_group(tree: &AppTree, node: NodeId, opacity: f32, backdrop: Color) -> bool {
    opacity > 0.
        && opacity < 1.
        && backdrop.a >= 1.
        && tree.presentation::<GroupOpacity>(node).is_some()
}

/// Give a group's colours what CSS `opacity` shows of them. `false` if it holds
/// something with no colour of its own to change, and nothing was changed.
pub(crate) fn dim_group(painted: &mut [Primitive], opacity: f32, backdrop: Color) -> bool {
    let fixed = |primitive: &Primitive| {
        !matches!(
            primitive,
            Primitive::PushTransform(_)
                | Primitive::PopTransform
                | Primitive::PushTextSmoothing(_)
                | Primitive::PopTextSmoothing
                | Primitive::PushClip(_)
                | Primitive::PushClipRounded(..)
                | Primitive::PopClip
                | Primitive::Shadow(_)
                | Primitive::Quad(_)
                | Primitive::Text(_)
                | Primitive::PositionedText { .. }
                | Primitive::Icon(_)
        )
    };
    #[cfg(feature = "slug")]
    let fixed = |primitive: &Primitive| {
        fixed(primitive)
            && !matches!(
                primitive,
                Primitive::VectorPath(_) | Primitive::SlugGlyph(_)
            )
    };
    if painted.iter().any(fixed) {
        return false;
    }
    // What the group itself has painted so far, over the backdrop.
    let mut filled_so_far: Vec<(Rect, Color)> = Vec::new();
    let beneath = |filled: &[(Rect, Color)], rect: Rect| {
        filled
            .iter()
            .rev()
            .find(|(held, _)| held.intersect(rect) == rect)
            .map_or(backdrop, |&(_, color)| color)
    };
    let middle = |rect: Rect| Rect::new(rect.center(), crate::types::Size::new(0.0, 0.0));
    for primitive in painted {
        let under = match primitive {
            Primitive::Quad(quad) => beneath(&filled_so_far, quad.rect),
            Primitive::Text(text) => beneath(&filled_so_far, middle(text.rect)),
            Primitive::PositionedText { .. } | Primitive::Icon(_) => {
                filled_so_far.last().map_or(backdrop, |&(_, color)| color)
            }
            _ => backdrop,
        };
        let dim = |color| dimmed_color(color, under, backdrop, opacity);
        match primitive {
            // A shadow lets what is under it through.
            Primitive::Shadow(shadow) => shadow.color = shadow.color.multiply_alpha(opacity),
            Primitive::Quad(quad) => {
                let filled = composite_over(quad.fill, under, BlendSpace::SrgbDirect);
                if let Some(stroke) = &mut quad.stroke {
                    stroke.color = dimmed_color(stroke.color, filled, backdrop, opacity);
                }
                quad.fill = dim(quad.fill);
                filled_so_far.push((quad.rect, filled));
            }
            Primitive::Text(text) => text.style.color = dim(text.style.color),
            Primitive::PositionedText { color, .. } => *color = dim(*color),
            Primitive::Icon(icon) => icon.tint = dim(icon.tint),
            #[cfg(feature = "slug")]
            Primitive::VectorPath(path) => {
                path.stroke_color = dim(path.stroke_color);
                path.fill_color = path.fill_color.map(dim);
            }
            #[cfg(feature = "slug")]
            Primitive::SlugGlyph(glyph) => {
                let [r, g, b, a] = glyph.color;
                let color = dim(Color::rgba(r, g, b, a));
                glyph.color = [color.r, color.g, color.b, color.a];
            }
            _ => {}
        }
    }
    true
}

/// What a transform's opacity has to know about the shape it fades.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fade {
    pub fill: Color,
    pub backdrop: Color,
    pub space: BlendSpace,
}

impl Fade {
    /// The transform opacity that shows CSS `opacity`. CSS blends in encoded
    /// sRGB, so a linear target needs another alpha for the same pixel. With a
    /// translucent backdrop the real pixel under the shape is unknown.
    pub fn painted(&self, opacity: f32) -> f32 {
        if self.backdrop.a < 1.0 || self.fill.a <= 0.0 {
            return opacity;
        }
        let alpha =
            |alpha| css_neutral_fill(self.fill.with_alpha(alpha), self.backdrop, self.space).a;
        alpha(self.fill.a * opacity) / alpha(self.fill.a)
    }
}
