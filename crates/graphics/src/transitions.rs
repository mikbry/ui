//! CSS transitions of what the walk paints, kept between scene rebuilds.
//!
//! The host names the time of a frame, the walk asks for the value of each
//! thing that may move, and the host commits what the frame showed. Only that is
//! a start of the next move, so a first paint and a node that appears are still.
//! Without a frame, or with reduced motion, every value is the one asked for.

use std::collections::HashMap;
use std::time::Duration;

use mikui_color::{Oklch, Srgb};
use mikui_core::components::overlay::{Bounds, Layer};
use mikui_core::components::select::ListState;
use mikui_runtime::animation::reduced_motion;
use mikui_runtime::{AppTree, NodeId};
use mikui_style::measured::shadcn_nova::select_motion;
use mikui_style::motion::Transition;

use crate::types::Color;

/// One thing that moves: a property of a part of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Channel {
    tree: usize,
    node: NodeId,
    part: &'static str,
    property: &'static str,
}

impl Channel {
    /// `property` is the CSS name that the reference's transition has to list.
    pub(crate) fn new(
        tree: &AppTree,
        node: NodeId,
        part: &'static str,
        property: &'static str,
    ) -> Self {
        Self {
            tree: tree as *const AppTree as usize,
            node,
            part,
            property,
        }
    }
}

/// Values are mixed number by number.
type Value = [f32; 4];

#[derive(Clone, Copy, Debug)]
struct Run {
    from: Value,
    to: Value,
    start: Duration,
    /// The measured one, or shorter for a return.
    timing: Transition,
    /// What a return goes back to, and how much of the way there was done.
    reversing_from: Value,
    shortening: f32,
}

impl Run {
    fn settled(value: Value, timing: &Transition) -> Self {
        Self {
            from: value,
            to: value,
            start: Duration::ZERO,
            timing: *timing,
            reversing_from: value,
            shortening: 1.,
        }
    }

    fn running(&self, now: Duration) -> bool {
        self.from != self.to && !self.timing.finished_at(now.saturating_sub(self.start))
    }

    fn at(&self, now: Duration) -> Value {
        if !self.running(now) {
            return self.to;
        }
        let share = self.timing.progress(now.saturating_sub(self.start));
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * share)
    }

    /// The run that shows from `now`, when `target` is wanted. A change in the
    /// middle starts at what is shown, and a return to where the last move came
    /// from takes as long as that move got, as CSS has it.
    fn toward(&self, target: Value, now: Duration, timing: &Transition) -> Self {
        if target == self.to {
            return *self;
        }
        let shown = self.at(now);
        if shown == target || timing.duration.is_zero() {
            return Self::settled(target, timing);
        }
        let mut next = Self {
            from: shown,
            to: target,
            start: now,
            timing: *timing,
            reversing_from: shown,
            shortening: 1.,
        };
        if self.running(now) && target == self.reversing_from {
            let done = self.timing.progress(now.saturating_sub(self.start));
            next.shortening = (done * self.shortening + 1. - self.shortening)
                .abs()
                .min(1.);
            next.timing.duration = timing.duration.mul_f32(next.shortening);
            next.reversing_from = self.to;
        }
        next
    }
}

/// The list of a Select, as the last frame showed it.
#[derive(Clone, Copy, Debug)]
struct Shown {
    open: bool,
    /// When it opened or closed, if that is to be seen.
    since: Option<Duration>,
}

/// Where an open list was, which is where it closes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed {
    pub(crate) layer: Layer,
    pub(crate) state: ListState,
    pub(crate) anchor: Bounds,
    /// Aligned with its item, a list opens and closes at once.
    pub(crate) align: bool,
    /// How far its viewport was scrolled.
    pub(crate) scroll: f32,
}

/// How much of its opening or closing keyframes a list has behind it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ListMove {
    pub(crate) closing: bool,
    pub(crate) elapsed: Duration,
}

fn list_duration(closing: bool, align: bool) -> Option<Duration> {
    let opacity = if closing {
        select_motion::panel_leave_opacity(align)
    } else {
        select_motion::panel_enter_opacity(align)
    };
    opacity.map(|animation| animation.duration)
}

type ListKey = (usize, NodeId);

#[derive(Default)]
struct Kept {
    values: HashMap<Channel, Run>,
    lists: HashMap<ListKey, Shown>,
    places: HashMap<ListKey, Placed>,
}

#[derive(Default)]
pub(crate) struct Transitions {
    /// The time of the frame being walked.
    frame: Option<Duration>,
    shown: Kept,
    next: Kept,
    running: bool,
    /// How many values were ever asked for.
    asked: u64,
}

impl Transitions {
    /// Start a walk for the frame shown at `now`. Walking the same frame again
    /// forgets what the last walk of it asked for.
    pub(crate) fn begin(&mut self, now: Duration) {
        self.frame = Some(now);
        self.next = Kept::default();
    }

    /// The last walk is the frame that shows. What it did not paint is gone.
    pub(crate) fn commit(&mut self) {
        let Some(now) = self.frame.take() else {
            return;
        };
        self.shown = std::mem::take(&mut self.next);
        self.running = !reduced_motion()
            && (self.shown.values.values().any(|run| run.running(now))
                || self.shown.lists.iter().any(|(key, list)| {
                    let align = self.shown.places.get(key).map(|placed| placed.align);
                    list.since.zip(align).is_some_and(|(since, align)| {
                        list_duration(!list.open, align)
                            .is_some_and(|duration| now.saturating_sub(since) < duration)
                    })
                }));
    }

    /// Whether the last frame has to be followed by another one.
    pub(crate) fn running(&self) -> bool {
        self.running
    }

    /// Forget every move: the next frame shows each value as it is.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Grows with every value asked for. What asked has to be walked again for
    /// the next frame, not replayed, or its value is forgotten.
    pub(crate) fn asked(&self) -> u64 {
        self.asked
    }

    fn value(&mut self, channel: Channel, target: Value, timing: &Transition) -> Value {
        self.asked += 1;
        let Some(now) = self.frame else {
            return target;
        };
        let run = match self.shown.values.get(&channel) {
            Some(run) if !reduced_motion() && timing.moves(channel.property) => {
                run.toward(target, now, timing)
            }
            _ => Run::settled(target, timing),
        };
        self.next.values.insert(channel, run);
        run.at(now)
    }

    /// The number to paint for `target`.
    pub(crate) fn number(&mut self, channel: Channel, target: f32, timing: &Transition) -> f32 {
        self.value(channel, [target, 0., 0., 0.], timing)[0]
    }

    /// Up to four numbers of one property, which move together.
    pub(crate) fn numbers(
        &mut self,
        channel: Channel,
        target: [f32; 4],
        timing: &Transition,
    ) -> [f32; 4] {
        self.value(channel, target, timing)
    }

    /// The colour to paint for `target`, mixed as a browser mixes: in Oklab,
    /// with the colours multiplied by their alpha.
    pub(crate) fn color(&mut self, channel: Channel, target: Color, timing: &Transition) -> Color {
        let wanted = to_value(target);
        let found = self.value(channel, wanted, timing);
        // A still colour stays exactly the one asked for.
        if found == wanted {
            target
        } else {
            from_value(found)
        }
    }

    /// Note whether the list of `trigger` is open, and say how it moves.
    pub(crate) fn list(&mut self, tree: &AppTree, trigger: NodeId, open: bool) -> Option<ListMove> {
        let now = self.frame?;
        let key = (tree as *const AppTree as usize, trigger);
        let list = match self.shown.lists.get(&key) {
            Some(list) if list.open == open => *list,
            before => Shown {
                open,
                since: before.map(|_| now),
            },
        };
        let list = Shown {
            since: list.since.filter(|_| !reduced_motion()),
            ..list
        };
        self.next.lists.insert(key, list);
        if !self.next.places.contains_key(&key) {
            if let Some(&placed) = self.shown.places.get(&key) {
                self.next.places.insert(key, placed);
            }
        }
        let align = self.next.places.get(&key)?.align;
        let elapsed = now.saturating_sub(list.since?);
        (elapsed < list_duration(!open, align)?).then_some(ListMove {
            closing: !open,
            elapsed,
        })
    }

    /// Note where the open list of `trigger` was put.
    pub(crate) fn place_list(&mut self, tree: &AppTree, placed: Placed) {
        if self.frame.is_some() {
            let key = (tree as *const AppTree as usize, placed.layer.trigger);
            self.next.places.insert(key, placed);
        }
    }

    /// The lists of `tree` that the last frame showed open, or closing.
    pub(crate) fn placed_lists(&self, tree: &AppTree) -> Vec<Placed> {
        let tree = tree as *const AppTree as usize;
        self.shown
            .places
            .iter()
            .filter(|(key, _)| key.0 == tree)
            .map(|(_, &placed)| placed)
            .collect()
    }
}

/// `[l·a, a·a, b·a, a]` in Oklab.
fn to_value(color: Color) -> Value {
    let Oklch { l, c, h, alpha } = Oklch::from_srgb(Srgb::new(color.r, color.g, color.b, color.a));
    let (sin, cos) = h.to_radians().sin_cos();
    [l * alpha, c * cos * alpha, c * sin * alpha, alpha]
}

fn from_value([l, a, b, alpha]: Value) -> Color {
    if alpha <= 0. {
        return Color::TRANSPARENT;
    }
    let (l, a, b) = (l / alpha, a / alpha, b / alpha);
    let srgb = Oklch::with_alpha(l, a.hypot(b), b.atan2(a).to_degrees(), alpha).to_srgb();
    Color::rgba(srgb.r, srgb.g, srgb.b, srgb.a)
}

#[cfg(test)]
#[path = "transitions_tests.rs"]
pub(crate) mod tests;
