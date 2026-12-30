//! The `Slider` walked through the steps of `verify-slider-behaviour.mjs`, and
//! its state after each one compared with the reference's.

use mikui_core::components::{
    slider,
    view_input::{shifted_key, ViewEvent, ViewInput},
    Mikui, Slider, SliderOrientation, View,
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, OnTop},
    AppTree, Direction, NodeId,
};

#[path = "slider_reference/cases.rs"]
#[rustfmt::skip]
mod cases;

const BEFORE: i32 = -1;
const AFTER: i32 = -2;
const NOWHERE: i32 = -3;
/// The reference's large step is an amount of ten, whatever the step.
const LARGE_STEP: f32 = 10.0;
/// The length of the reference's specimen, along each axis.
const LENGTH: [f32; 2] = [320.0, 240.0];

#[derive(Clone, Copy, Debug)]
pub enum At {
    /// The middle of a thumb, moved by pixels to the right and down.
    Thumb(usize, f32, f32),
    /// Where the middle of a thumb with this value is.
    Value(f32),
    /// Pixels past the end, or past the start when negative.
    Beyond(f32),
}

#[derive(Clone, Copy, Debug)]
pub enum Step {
    Press(At),
    Drag(At),
    Release,
    Key(&'static str),
    Tab(bool),
}

type State = (&'static [f32], i32, &'static [usize]);

pub struct Case {
    name: &'static str,
    vertical: bool,
    rtl: bool,
    range: (f32, f32, f32),
    disabled: bool,
    start: &'static [f32],
    steps: &'static [(Step, State)],
}

struct Mounted {
    app: Mikui,
    root: NodeId,
    thumbs: Vec<NodeId>,
    focus: i32,
}

fn mount(case: &Case) -> Mounted {
    let (min, max, step) = case.range;
    let orientation = if case.vertical {
        SliderOrientation::Vertical
    } else {
        SliderOrientation::Horizontal
    };
    let direction = if case.rtl {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    let app = Mikui::new().child(
        View::new().direction(direction).child(
            Slider::new()
                .min(min)
                .max(max)
                .step(step)
                .large_step(LARGE_STEP)
                .orientation(orientation)
                .disabled(case.disabled)
                .values(case.start.iter().copied()),
        ),
    );
    let tree = app.tree();
    let wrapper = tree.get(tree.root()).unwrap().children[0];
    let root = tree.get(wrapper).unwrap().children[0];
    let thumbs = slider::read(tree, root).unwrap().thumbs;
    Mounted {
        app,
        root,
        thumbs,
        focus: BEFORE,
    }
}

fn values(tree: &AppTree, root: NodeId) -> Vec<f32> {
    slider::read(tree, root).unwrap().values
}

/// The position along the main axis, from the start or from the bottom.
fn position(case: &Case, values: &[f32], at: At) -> f32 {
    let length = LENGTH[usize::from(case.vertical)];
    let thumb = mikui_style::measured::shadcn_nova::slider::THUMB_WIDTH;
    let (min, max, _) = case.range;
    let middle = |value: f32| thumb / 2.0 + (value - min) / (max - min) * (length - thumb);
    match at {
        At::Thumb(index, x, y) => {
            let along = match (case.vertical, case.rtl) {
                (true, _) => -y,
                (false, true) => -x,
                (false, false) => x,
            };
            middle(values[index]) + along
        }
        At::Value(value) => middle(value),
        At::Beyond(past) if past > 0.0 => length + past,
        At::Beyond(past) => past,
    }
}

fn apply(case: &Case, mounted: &mut Mounted, step: Step) {
    let count = mounted.thumbs.len() as i32;
    let root = mounted.root;
    let tree = mounted.app.tree_mut();
    let control = tree.get(mounted.thumbs[0]).unwrap().parent.unwrap();
    match step {
        Step::Tab(back) => {
            mounted.focus = match (mounted.focus, back) {
                // A disabled slider is no stop: the page's two buttons are.
                (AFTER, false) if case.disabled => NOWHERE,
                _ if case.disabled && back => BEFORE,
                _ if case.disabled => AFTER,
                (BEFORE | NOWHERE, false) => 0,
                (AFTER, true) => count - 1,
                (0, true) => BEFORE,
                (at, false) if at == count - 1 => AFTER,
                (at, false) => at + 1,
                (at, true) => at - 1,
            };
            if let Ok(index) = usize::try_from(mounted.focus) {
                // As a host does with the thumb that takes the focus.
                slider::focus_thumb(tree, mounted.thumbs[index]);
            }
        }
        Step::Release => {}
        Step::Press(at) | Step::Drag(at) => {
            let now = values(tree, root);
            let length = LENGTH[usize::from(case.vertical)];
            let taken = ViewInput::dispatch(
                tree,
                root,
                ViewEvent::Drag {
                    surface: control,
                    fraction: position(case, &now, at) / length,
                    width: length,
                    start: matches!(step, Step::Press(_)),
                },
                320.0,
            );
            mounted.focus = match ViewInput::focus_target(tree, control) {
                Some(thumb) if taken => mounted
                    .thumbs
                    .iter()
                    .position(|&id| id == thumb)
                    .map_or(NOWHERE, |index| index as i32),
                _ if case.disabled => NOWHERE,
                _ => mounted.focus,
            };
        }
        Step::Key(name) => {
            if let Ok(index) = usize::try_from(mounted.focus) {
                // As a host offers a key held with shift.
                let plain = name.strip_prefix("Shift+");
                let offered = plain.map_or(name, |plain| shifted_key(plain).unwrap());
                let thumb = mounted.thumbs[index];
                ViewInput::dispatch(tree, root, ViewEvent::Key(thumb, offered), 320.0);
            }
        }
    }
}

/// The thumb a pointer meets at the middle of each thumb.
fn top(tree: &AppTree, thumbs: &[NodeId], values: &[f32]) -> Vec<usize> {
    let lifted = |index: usize| tree.presentation::<OnTop>(thumbs[index]) == Some(&OnTop(true));
    values
        .iter()
        .map(|&value| {
            let tied = || (0..values.len()).filter(|&other| values[other] == value);
            tied()
                .find(|&other| lifted(other))
                .or_else(|| tied().next_back())
                .unwrap()
        })
        .collect()
}

fn value_text(tree: &AppTree, thumb: NodeId) -> Option<String> {
    let attributes = tree.presentation::<ElementAttributes>(thumb)?;
    attributes
        .0
        .iter()
        .find_map(|(key, value)| (*key == "aria-valuetext").then(|| value.clone()))
}

#[test]
fn every_state_is_the_reference_one() {
    let mut differ = Vec::new();
    for case in cases::CASES {
        let mut mounted = mount(case);
        for (number, &(step, (expected, focus, order))) in case.steps.iter().enumerate() {
            apply(case, &mut mounted, step);
            let tree = mounted.app.tree();
            let now = values(tree, mounted.root);
            let found = (now.clone(), mounted.focus, top(tree, &mounted.thumbs, &now));
            let wanted = (expected.to_vec(), focus, order.to_vec());
            if found != wanted {
                differ.push(format!(
                    "{} | {} {step:?}: {found:?}, not {wanted:?}",
                    case.name,
                    number + 1
                ));
            }
            let texts: Vec<_> = mounted
                .thumbs
                .iter()
                .map(|&id| value_text(tree, id))
                .collect();
            let named = |index: usize| {
                (now.len() == 2)
                    .then(|| format!("{} {} range", now[index], ["start", "end"][index]))
            };
            for (index, text) in texts.into_iter().enumerate() {
                assert_eq!(text, named(index), "{} | {}", case.name, number + 1);
            }
        }
    }
    // The one difference: the reference keeps a start value that is off the
    // step, and ours is snapped to it, as `Slider` has always done.
    let off_grid: Vec<_> = differ
        .iter()
        .filter(|line| !line.starts_with("keys step 10 off the grid | 1 "))
        .collect();
    assert!(
        off_grid.is_empty(),
        "{}\n{}",
        off_grid.len(),
        differ.join("\n")
    );
}
