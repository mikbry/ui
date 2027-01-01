//! The reference's `transition-all` on a Button. The CSS paints of its state
//! move, and each frame composites them as a settled one does.

use mikui_runtime::{AppTree, NodeId};
use mikui_style::measured::shadcn_nova::{button, button_link};
use mikui_style::motion::Transition;

use crate::components::BlendSpace;
use crate::transitions::{Channel, Transitions};
use crate::types::Color;

/// The CSS paints of a state, before anything is composited.
#[derive(Clone, Copy)]
pub(super) struct Paints {
    pub(super) fill: Color,
    pub(super) border: Color,
    pub(super) label: Color,
    /// The focus or invalid ring; transparent and 0 wide without one.
    pub(super) ring: Color,
    pub(super) ring_width: f32,
}

/// What a frame shows. A paint is `None` where it is still.
pub(super) struct Moved {
    pub(super) fill: Option<Color>,
    pub(super) border: Option<Color>,
    pub(super) label: Option<Color>,
    /// Whether CSS has the fill opaque in this frame.
    pub(super) opaque: bool,
    /// The raw border, while it or the ring under it moves.
    pub(super) border_under_ring: Option<Color>,
    pub(super) ring: Color,
    pub(super) ring_width: f32,
}

fn timing(link: bool) -> &'static Transition {
    if link {
        &button_link::ROOT_TRANSITION
    } else {
        &button::ROOT_TRANSITION
    }
}

fn channel(tree: &AppTree, node: NodeId, part: &'static str, property: &'static str) -> Channel {
    // Each target follows from what the walk cache is keyed, evicted or
    // flushed for.
    Channel::new(tree, node, part, property).replayable()
}

/// Ask for every paint.
pub(super) fn paints(
    motion: &mut Transitions,
    tree: &AppTree,
    node: NodeId,
    link: bool,
    wanted: Paints,
) -> Moved {
    let timing = timing(link);
    let mut color = |part, property, target: Color| {
        let found = motion.color(channel(tree, node, part, property), target, timing);
        (found, (found != target).then_some(found))
    };
    let (_, fill) = color("fill", "background-color", wanted.fill);
    let (_, label) = color("label", "color", wanted.label);
    let (raw_border, border) = color("border", "border-color", wanted.border);
    let (ring, moving_ring) = color("ring", "box-shadow", wanted.ring);
    let ring_width = motion.number(
        channel(tree, node, "ring width", "box-shadow"),
        wanted.ring_width,
        timing,
    );
    // The fill's opacity in CSS moves with it: a token that stands for an
    // opaque colour may have less here.
    let css_alpha = if wanted.fill.a >= super::OPAQUE {
        1.0
    } else {
        wanted.fill.a
    };
    let alpha = motion.number(
        channel(tree, node, "fill opacity", "background-color"),
        css_alpha,
        timing,
    );
    let under_moves = border.is_some() || moving_ring.is_some() || ring_width != wanted.ring_width;
    Moved {
        fill,
        border,
        label,
        opaque: alpha >= 1.0 - 1e-4,
        border_under_ring: under_moves.then_some(raw_border),
        ring,
        ring_width,
    }
}

/// How far down the box, label and icons are shown.
pub(super) fn press(
    motion: &mut Transitions,
    tree: &AppTree,
    node: NodeId,
    link: bool,
    target: f32,
) -> f32 {
    let channel = channel(tree, node, "press", "translate");
    motion.number(channel, target, timing(link))
}

/// A raw paint over `under`, as CSS blends it. The linear-light approximation
/// holds for greys; a coloured paint over an opaque ground is composited per
/// channel.
pub(super) fn composite(color: Color, under: Color, space: BlendSpace) -> Color {
    if color.a == 0.0 {
        return color;
    }
    let channels = [color.r, color.g, color.b];
    let grey = channels.iter().all(|c| (c - color.r).abs() < 0.1);
    if !grey && under.a >= 1.0 {
        crate::theme::srgb_over(color, under)
    } else {
        crate::theme::css_neutral_fill(color, under, space)
    }
}
