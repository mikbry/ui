//! How a trigger of `Tabs` gets from one look to the next.

use mikui_runtime::{AppTree, NodeId};
use mikui_style::element::Shadow;
use mikui_style::measured::shadcn_nova::tabs_trigger as trigger;

use super::preformatted;
use super::tabs::Look;
use super::WgpuRenderCtx;
use crate::transitions::{Channel, Transitions};
use crate::types::Color;

/// One layer of a shown `box-shadow`. All zero and clear is no layer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layer {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

const NONE: Layer = Layer {
    x: 0.,
    y: 0.,
    blur: 0.,
    spread: 0.,
    color: Color::TRANSPARENT,
};

/// The ring, then the two layers of the drop shadow.
pub(super) type Layers = [Layer; 3];

/// What a trigger shows in this frame.
#[derive(Clone, Copy)]
pub(super) struct Shown {
    pub fill: Color,
    pub border: Color,
    pub shadows: Layers,
    pub outline: Option<(Color, f32)>,
    pub text: Color,
    pub underline: f32,
    pub opacity: f32,
}

const PARTS: [[&str; 2]; 3] = [
    ["ring", "ring color"],
    ["shadow", "shadow color"],
    ["second shadow", "second shadow color"],
];

/// The reference keeps its ring and its drop shadow in places of their own in
/// one `box-shadow` list, so a ring is never mixed with a drop shadow.
fn layers(shadows: &[Shadow], ctx: &WgpuRenderCtx<'_>) -> Layers {
    let mut layers = [NONE; 3];
    let mut drop = 1;
    for shadow in shadows {
        let ring = shadow.x == 0. && shadow.y == 0. && shadow.blur == 0.;
        let at = if ring {
            0
        } else {
            drop += 1;
            drop - 1
        };
        layers[at] = Layer {
            x: shadow.x,
            y: shadow.y,
            blur: shadow.blur,
            spread: shadow.spread,
            color: preformatted::color(shadow.color, ctx.theme),
        };
    }
    layers
}

fn moved_layers(
    motion: &mut Transitions,
    channel: impl Fn(&'static str, &'static str) -> Channel,
    target: Layers,
) -> Layers {
    std::array::from_fn(|i| {
        let [geometry, color] = PARTS[i];
        let to = target[i];
        let [x, y, blur, spread] = motion.numbers(
            channel(geometry, "box-shadow"),
            [to.x, to.y, to.blur, to.spread],
            &trigger::ROOT_TRANSITION,
        );
        let color = motion.color(
            channel(color, "box-shadow"),
            to.color,
            &trigger::ROOT_TRANSITION,
        );
        Layer {
            x,
            y,
            blur,
            spread,
            color,
        }
    })
}

/// What shows of `look`. Every value is asked for on every walk, so that a
/// change moves.
pub(super) fn shown(
    ctx: &WgpuRenderCtx<'_>,
    tree: &AppTree,
    node: NodeId,
    look: &Look,
    focus: bool,
) -> Shown {
    let resolve = |paint| preformatted::color(paint, ctx.theme);
    let shadows = layers(look.shadows, ctx);
    let scale = ctx.registry.device_pixel_ratio;
    let mut motion = ctx.registry.transitions.borrow_mut();
    let channel = |part, property| Channel::new(tree, node, part, property);
    let all = &trigger::ROOT_TRANSITION;
    let color = |motion: &mut Transitions, property, paint| {
        motion.color(channel("trigger", property), resolve(paint), all)
    };
    let fill = color(&mut motion, "background-color", look.fill);
    let border = color(&mut motion, "border-color", look.border);
    let text = color(&mut motion, "color", look.text);
    // As in a browser: the style of an outline changes at once, its width and
    // colour move, and a width on the way is cut to whole device pixels.
    let outline_color = color(
        &mut motion,
        "outline-color",
        trigger::root_outline_color(focus),
    );
    let outline_width = motion.number(
        channel("trigger", "outline-width"),
        trigger::root_outline_width(focus),
        all,
    );
    Shown {
        fill,
        border,
        shadows: moved_layers(&mut motion, channel, shadows),
        outline: look.outline.map(|_| {
            (
                outline_color,
                (outline_width * scale).floor().max(1.) / scale,
            )
        }),
        text,
        underline: motion.number(
            channel("underline", "opacity"),
            look.underline,
            &trigger::UNDERLINE_TRANSITION,
        ),
        opacity: motion.number(channel("trigger", "opacity"), look.opacity, all),
    }
}
