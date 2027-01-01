//! The measured look of `Tabs`: its list, its triggers and the underline of
//! the line variant. The texts and icons are ordinary nodes, and a panel
//! paints nothing.

use super::tabs_motion::{Layers, Shown};
use super::*;
use crate::components::shadow::{emit_shadow, painter_falloff};
use crate::scene::Primitive;
use crate::BlendSpace;
use mikui_core::components::tabs::{self, Orientation, TabsElement, TabsPart, Variant};
use mikui_runtime::Direction;
use mikui_style::element::{Paint, Radius, Shadow};
use mikui_style::measured::shadcn_nova::{tabs as measured, tabs_trigger as trigger};

/// The shadow painter shows this part of a colour's alpha.
const SHADOW_ALPHA: f32 = 0.6;

/// A clear stroke: the renderer puts a stroked quad on whole pixels, as CSS
/// does a box.
const WHOLE_PIXELS: Stroke = Stroke {
    color: Color::TRANSPARENT,
    width: 1.,
};

/// What a trigger looks like in one state.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub fill: Paint,
    pub border: Paint,
    pub shadows: &'static [Shadow],
    pub outline: Option<(Paint, f32)>,
    pub text: Paint,
    /// The opacity of the underline.
    pub underline: f32,
    /// Of the whole trigger.
    pub opacity: f32,
}

pub(crate) fn look(
    variant: Variant,
    selected: bool,
    hover: bool,
    focus: bool,
    disabled: bool,
) -> Look {
    let variant = match variant {
        Variant::Default => trigger::Variant::Default,
        Variant::Line => trigger::Variant::Line,
    };
    Look {
        fill: trigger::root_fill(variant, selected),
        border: trigger::root_border_color(variant, selected, focus),
        shadows: trigger::root_shadows(variant, selected, focus),
        outline: (trigger::root_outline_style(focus) != "none").then(|| {
            (
                trigger::root_outline_color(focus),
                trigger::root_outline_width(focus),
            )
        }),
        text: trigger::root_text_color(selected, hover && !disabled),
        underline: trigger::underline_opacity(variant, selected),
        opacity: trigger::root_opacity(disabled),
    }
}

fn radii(radius: Radius, grown: f32) -> CornerRadii {
    let radius = match radius {
        Radius::Px(radius) => radius,
        Radius::Full => f32::MAX,
    };
    CornerRadii::all(if radius > 0. { radius + grown } else { 0. })
}

/// The underline of a trigger at `rect`. The measured insets count from the
/// padding box.
pub(crate) fn underline_rect(rect: Rect, orientation: Orientation, rtl: bool) -> Rect {
    let orientation = match orientation {
        Orientation::Horizontal => trigger::Orientation::Horizontal,
        Orientation::Vertical => trigger::Orientation::Vertical,
    };
    let border = trigger::ROOT_BORDER_WIDTH;
    let inner = Rect::new(
        Point::new(rect.origin.x + border, rect.origin.y + border),
        Size::new(
            rect.size.width - 2. * border,
            rect.size.height - 2. * border,
        ),
    );
    let inset = trigger::underline_inset(rtl, orientation);
    // One axis: its start and length, from the insets of both ends.
    let along = |start: f32, length: f32, low: Option<f32>, high: Option<f32>, size| match size {
        Some(size) => match low {
            Some(low) => (start + low, size),
            None => (start + length - high.unwrap_or(0.) - size, size),
        },
        None => {
            let (low, high) = (low.unwrap_or(0.), high.unwrap_or(0.));
            (start + low, length - low - high)
        }
    };
    let (x, width) = along(
        inner.origin.x,
        inner.size.width,
        inset.left,
        inset.right,
        trigger::underline_width(orientation),
    );
    let (y, height) = along(
        inner.origin.y,
        inner.size.height,
        inset.top,
        inset.bottom,
        trigger::underline_height(orientation),
    );
    Rect::new(Point::new(x, y), Size::new(width, height))
}

/// Whether the pointer on `id` is on an enabled trigger.
#[cfg(native_shell)]
pub(crate) fn hovers(tree: &AppTree, id: NodeId) -> bool {
    std::iter::successors(Some(id), |&id| tree.get(id)?.parent)
        .find_map(|id| tabs::element(tree, id))
        .is_some_and(|element| element.part == TabsPart::Trigger && !element.disabled)
}

/// A list or trigger whose box is painted and whose content is not yet.
pub(super) struct Painted {
    element: TabsElement,
    /// What the content lies on.
    pub backdrop: Color,
    pub foreground: Color,
    /// What the element lies on.
    around: Color,
    shown: Option<Shown>,
    rtl: bool,
    /// Where the box and then the content start among the primitives.
    boxed: usize,
    content: usize,
}

/// Paint what lies behind the content of `node`, if it is a list or a trigger.
pub(super) fn chrome(
    ctx: &mut WgpuRenderCtx<'_>,
    tree: &AppTree,
    node: NodeId,
    rect: Rect,
) -> Option<Painted> {
    let element = tabs::element(tree, node)?;
    let around = ctx.current_background;
    let rtl = tree.direction(node) == Direction::Rtl;
    let mut boxed = ctx.scene.primitives.len();
    let (fill, text, shown) = if element.part == TabsPart::List {
        let variant = match element.variant {
            Variant::Default => measured::Variant::Default,
            Variant::Line => measured::Variant::Line,
        };
        let fill = preformatted::color(measured::list_fill(variant), ctx.theme);
        if fill.a > 0. {
            ctx.scene.quad(Quad {
                rect,
                fill: crate::theme::css_neutral_fill(fill, around, ctx.blend_space),
                corner_radii: radii(measured::list_radius(variant), 0.),
                stroke: Some(WHOLE_PIXELS),
            });
        }
        let text = preformatted::color(measured::LIST_TEXT_COLOR, ctx.theme);
        (fill, text, None)
    } else {
        let hover = crate::components::hover::within(tree, ctx.hovered_node, node);
        let focus = ctx.focused_node == Some(node);
        let look = look(
            element.variant,
            element.selected,
            hover,
            focus,
            element.disabled,
        );
        let shown = super::tabs_motion::shown(ctx, tree, node, &look, focus);
        let (fill, border) = (shown.fill, shown.border);
        // A faded fill lets through what lies under it.
        let covers = fill.a >= 1. && shown.opacity >= 1.;
        shadows(ctx, rect, &shown.shadows, covers);
        boxed = ctx.scene.primitives.len();
        if fill.a > 0. || border.a > 0. {
            // The stroke also puts the box on whole pixels, as CSS does.
            ctx.scene.quad(Quad {
                rect,
                fill: crate::theme::css_neutral_fill(fill, around, ctx.blend_space),
                corner_radii: radii(trigger::ROOT_RADIUS, 0.),
                stroke: Some(Stroke {
                    color: crate::theme::stroke_for_blend_space(
                        border,
                        fill,
                        around,
                        ctx.blend_space,
                    ),
                    width: trigger::ROOT_BORDER_WIDTH,
                }),
            });
        }
        (fill, shown.text, Some(shown))
    };
    let backdrop = crate::theme::srgb_over(fill, around);
    // A faded text keeps its own colour and loses alpha: a paler mix of it
    // would be drawn as light text on a dark ground.
    let disabled = shown.is_some_and(|shown| shown.opacity < 1.);
    Some(Painted {
        element,
        backdrop,
        foreground: if disabled {
            text
        } else {
            crate::theme::srgb_over(text, backdrop)
        },
        around,
        shown,
        rtl,
        boxed,
        content: ctx.scene.primitives.len(),
    })
}

/// CSS draws no outer shadow under its own box, whose fill may be clear: a ring
/// is stroked, and a blurred shadow is cut to the outside unless the box
/// `covers` it. The cut is square, so it also takes the shadow of the corners.
fn shadows(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, shadows: &Layers, covers: bool) {
    // The first one listed lies on top.
    for shadow in shadows.iter().rev().filter(|shadow| shadow.color.a > 0.) {
        let color =
            crate::theme::css_neutral_fill(shadow.color, ctx.current_background, ctx.blend_space);
        if shadow.blur == 0. {
            ctx.scene.quad(Quad {
                rect: rect.expand(shadow.spread),
                fill: Color::TRANSPARENT,
                corner_radii: radii(trigger::ROOT_RADIUS, shadow.spread),
                stroke: Some(Stroke {
                    color,
                    width: shadow.spread,
                }),
            });
            continue;
        }
        let (blur_radius, spread) = painter_falloff(shadow.blur, shadow.spread);
        let shadow = crate::scene::Shadow {
            rect,
            blur_radius,
            spread,
            corner_radii: radii(trigger::ROOT_RADIUS, 0.),
            color: color.multiply_alpha(1. / SHADOW_ALPHA),
            offset_x: shadow.x,
            offset_y: shadow.y,
        };
        if covers {
            emit_shadow(ctx.scene, shadow);
            continue;
        }
        for band in select_list::around(rect) {
            ctx.scene.push_clip(band);
            emit_shadow(ctx.scene, shadow);
            ctx.scene.pop_clip();
        }
    }
}

/// What lies on the fill of a faded trigger. CSS fades the two as one, so
/// what lies there is solved against the faded fill, not against what is
/// around the trigger.
struct OnFill {
    /// The trigger's fill over `around`.
    fill: Color,
    around: Color,
    opacity: f32,
    space: BlendSpace,
}

impl OnFill {
    /// The faded fill, as it shows.
    fn under(&self) -> Color {
        crate::theme::srgb_over(self.fill.with_alpha(self.opacity), self.around)
    }

    /// `color`, with the alpha as CSS counts it that gives CSS's pixel over
    /// the faded fill.
    fn faded(&self, color: Color) -> Color {
        if self.fill == self.around {
            return color.multiply_alpha(self.opacity);
        }
        let seen = crate::theme::srgb_over(color, self.fill);
        let wanted = crate::theme::srgb_over(seen.with_alpha(self.opacity), self.around);
        let under = self.under();
        let along = [color.r - under.r, color.g - under.g, color.b - under.b];
        let span: f32 = along.iter().map(|v| v * v).sum();
        let way = [wanted.r - under.r, wanted.g - under.g, wanted.b - under.b];
        let alpha = if span > 1e-6 {
            (0..3).map(|i| way[i] * along[i]).sum::<f32>() / span
        } else {
            color.a * self.opacity
        };
        color.with_alpha(alpha.clamp(0., 1.))
    }

    fn painted(&self, color: Color) -> Color {
        crate::theme::css_neutral_fill(self.faded(color), self.under(), self.space)
    }

    /// Fade one primitive of the content, whose text is `text`.
    fn fade(&self, primitive: &mut Primitive, text: Color) {
        let written = |color| crate::theme::text_shown_at(color, self.painted(text).a, self.space);
        match primitive {
            Primitive::Text(found) => found.style.color = written(text),
            Primitive::PositionedText { color, .. } => *color = written(text),
            Primitive::Icon(icon) => icon.tint = self.painted(icon.tint),
            #[cfg(feature = "slug")]
            Primitive::VectorPath(path) => {
                path.stroke_color = self.painted(path.stroke_color);
                path.fill_color = path.fill_color.map(|color| self.painted(color));
            }
            #[cfg(feature = "slug")]
            Primitive::SlugGlyph(glyph) => {
                let color = written(text);
                glyph.color = [color.r, color.g, color.b, color.a];
            }
            _ => {}
        }
    }
}

impl Painted {
    pub(super) fn is_trigger(&self) -> bool {
        self.element.part == TabsPart::Trigger
    }

    /// Paint what lies over the content, then fade all of a disabled trigger.
    /// Its own paint starts at `first_primitive`.
    pub(super) fn finish(self, ctx: &mut WgpuRenderCtx<'_>, rect: Rect, first_primitive: usize) {
        let Some(look) = self.shown else { return };
        let end = ctx.scene.primitives.len();
        if look.underline > 0. {
            let color = preformatted::color(trigger::UNDERLINE_FILL, ctx.theme)
                .multiply_alpha(look.underline);
            ctx.scene.quad(Quad {
                rect: underline_rect(rect, self.element.orientation, self.rtl),
                fill: crate::theme::css_neutral_fill(color, self.around, ctx.blend_space),
                corner_radii: CornerRadii::all(0.),
                stroke: Some(WHOLE_PIXELS),
            });
        }
        if let Some((color, width)) = look.outline {
            ctx.scene.quad(Quad {
                rect: rect.expand(width),
                fill: Color::TRANSPARENT,
                corner_radii: radii(trigger::ROOT_RADIUS, width),
                stroke: Some(Stroke {
                    color: crate::theme::css_neutral_fill(color, self.around, ctx.blend_space),
                    width,
                }),
            });
        }
        if look.opacity < 1. {
            let space = ctx.blend_space;
            let primitives = &mut ctx.scene.primitives;
            for range in [first_primitive..self.content, end..primitives.len()] {
                select_list::fade(&mut primitives[range], look.opacity, self.around, space);
            }
            let on = OnFill {
                fill: self.backdrop,
                around: self.around,
                opacity: look.opacity,
                space,
            };
            // A box that nothing is painted for has no border either.
            if let Some(Primitive::Quad(quad)) = primitives[self.boxed..self.content].first_mut() {
                if let Some(stroke) = &mut quad.stroke {
                    stroke.color = on.painted(look.border);
                }
            }
            for primitive in &mut primitives[self.content..end] {
                on.fade(primitive, look.text);
            }
            // The ring runs under the underline. Fading each would let it show
            // through, where CSS fades them as one: a full underline is painted
            // in the colour it shows, which hides what is under it.
            let color = preformatted::color(trigger::UNDERLINE_FILL, ctx.theme);
            if look.underline * color.a >= 1. {
                if let Some(Primitive::Quad(quad)) = primitives.get_mut(end) {
                    quad.fill =
                        crate::theme::srgb_over(color.with_alpha(look.opacity), self.around);
                }
            }
        }
    }
}
