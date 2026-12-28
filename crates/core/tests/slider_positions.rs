//! The layout engine's places for a `Slider`'s parts, compared with every case
//! the reference was measured at.

mod common;

use common::Nothing;
use mikui_core::components::{slider, Mikui, Slider, SliderOrientation, View};
use mikui_layout::{compute_layout, Rect, Size};
use mikui_runtime::Direction;
use serde_json::Value;

/// A box as x, y, width and height.
type Box4 = [f32; 4];

struct Parts {
    control: Box4,
    track: Box4,
    range: Box4,
    thumbs: Vec<Box4>,
}

fn measured(value: &Value) -> Box4 {
    ["x", "y", "width", "height"].map(|key| value[key].as_f64().unwrap() as f32)
}

fn numbers(value: &Value) -> Vec<f32> {
    let text = value.as_str().unwrap();
    text.split(',').map(|n| n.parse().unwrap()).collect()
}

/// Our parts of `case`.
fn laid_out(case: &Value, length: f32) -> Parts {
    let vertical = case["orientation"] == "vertical";
    let number = |key: &str| numbers(&case[key])[0];
    let mut slider_view = Slider::new()
        .min(number("min"))
        .max(number("max"))
        // A step of the values' own: the reference keeps a start value that is
        // off its step, which ours snaps.
        .step(if number("step") == 10.0 {
            1.0
        } else {
            number("step")
        })
        .values(numbers(&case["values"]));
    // A spacing step of the class scale is 4px.
    let size = format!("{}", length / 4.0);
    let outer = if vertical {
        slider_view = slider_view
            .orientation(SliderOrientation::Vertical)
            .class(format!("h-{size}"));
        "flex w-80".to_owned()
    } else {
        format!("flex flex-col w-{size}")
    };
    let direction = if case["dir"] == "rtl" {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    let app = Mikui::new().child(
        View::new()
            .class(outer)
            .direction(direction)
            .child(slider_view),
    );
    let tree = app.tree();
    let wrapper = tree.get(tree.root()).unwrap().children[0];
    let root = tree.get(wrapper).unwrap().children[0];
    let thumbs = slider::read(tree, root).unwrap().thumbs;
    let control = tree.get(thumbs[0]).unwrap().parent.unwrap();
    let track = tree.get(control).unwrap().children[0];
    let range = tree.get(track).unwrap().children[0];
    let layout = compute_layout(tree, Size::new(1280.0, 800.0), &Nothing);
    let rect = |id| {
        let Rect { origin, size } = layout.get(id).expect("laid out");
        [origin.x, origin.y, size.width, size.height]
    };
    Parts {
        control: rect(control),
        track: rect(track),
        range: rect(range),
        thumbs: thumbs.iter().map(|&id| rect(id)).collect(),
    }
}

/// Every part relative to its control.
fn relative(parts: &Parts) -> Vec<Box4> {
    let [x, y, ..] = parts.control;
    let shifted = |&[left, top, width, height]: &Box4| [left - x, top - y, width, height];
    [&parts.control, &parts.track, &parts.range]
        .into_iter()
        .chain(&parts.thumbs)
        .map(shifted)
        .collect()
}

fn differs(found: &[Box4], wanted: &[Box4]) -> bool {
    found.len() != wanted.len()
        || found
            .iter()
            .flatten()
            .zip(wanted.iter().flatten())
            .any(|(a, b)| (a - b).abs() > 0.5)
}

#[test]
fn every_measured_case_is_placed_where_the_reference_has_it() {
    let text =
        include_str!("../../../examples/shadcn-parity/measured/shadcn-nova/slider-positions.json");
    let data: Value = serde_json::from_str(text).unwrap();
    let cases = data["cases"].as_array().unwrap();
    let mut failed = Vec::new();
    for case in cases {
        let vertical = case["orientation"] == "vertical";
        let control = measured(&case["control"]);
        let length = control[if vertical { 3 } else { 2 }];
        let reference = Parts {
            control,
            track: measured(&case["track"]),
            range: measured(&case["range"]),
            thumbs: case["thumbs"]
                .as_array()
                .unwrap()
                .iter()
                .map(measured)
                .collect(),
        };
        let wanted = relative(&reference);
        let ours = relative(&laid_out(case, length));
        if differs(&ours, &wanted) {
            failed.push(format!(
                "{} {} {length} {}: {ours:?}, not {wanted:?}",
                case["values"], case["orientation"], case["dir"]
            ));
        }
    }
    assert!(!cases.is_empty());
    assert!(failed.is_empty(), "{}\n{}", failed.len(), failed.join("\n"));
}
