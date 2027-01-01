//! The layout engine's places for `Tabs`, compared with every case the
//! reference was measured at.
//!
//! Fonts differ, so a label is given the width that the reference's trigger
//! left for it, and the content of a text panel is a box of the line's height.

mod common;

use common::Nothing;
use mikui_core::components::{tabs, Mikui, TabItem, Tabs, TabsOrientation, TabsVariant, View};
use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
use mikui_runtime::{ButtonVariant, Direction, ResolvedStyle, TextVariant};
use mikui_style::measured::shadcn_nova::tabs_trigger as trigger_measured;
use serde_json::Value;

/// A box as x, y, width and height.
type Box4 = [f32; 4];

/// A label is its tab's number, and has that tab's width.
struct Labels(Vec<f32>);

impl LeafMeasure for Labels {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(self.0[content.parse::<usize>().unwrap()], 20.0)
    }

    fn measure_button(
        &self,
        content: &str,
        variant: ButtonVariant,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Nothing.measure_button(content, variant, style, width)
    }

    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Nothing.measure_text_field(value, placeholder, style, width)
    }
}

fn measured(value: &Value) -> Box4 {
    ["x", "y", "width", "height"].map(|key| value[key].as_f64().unwrap() as f32)
}

fn number(case: &Value, key: &str) -> Option<f32> {
    case[key].as_str().map(|text| text.parse().unwrap())
}

/// What the padding and the border take of a trigger on each side.
fn inset() -> f32 {
    trigger_measured::root_padding(false, trigger_measured::Icon::None).left
        + trigger_measured::ROOT_BORDER_WIDTH
}

/// The width of each label. The triggers of a vertical list are all as wide as
/// the widest, so these come from a horizontal case of the same tabs.
fn label_widths(cases: &[Value], case: &Value) -> Vec<f32> {
    let same = ["variant", "content", "tabs", "dir"];
    let row = cases
        .iter()
        .find(|row| {
            row["orientation"] == "horizontal" && same.iter().all(|&key| row[key] == case[key])
        })
        .expect("a horizontal case of the same tabs");
    let triggers = row["triggers"].as_array().unwrap();
    triggers
        .iter()
        .map(|trigger| measured(trigger)[2] - 2.0 * inset())
        .collect()
}

fn view(case: &Value) -> Mikui {
    let mut ours = Tabs::new();
    if case["orientation"] == "vertical" {
        ours = ours.orientation(TabsOrientation::Vertical);
    }
    if case["variant"] == "line" {
        ours = ours.variant(TabsVariant::Line);
    }
    for index in 0..number(case, "tabs").unwrap() as usize {
        let mut item = TabItem::new(index.to_string());
        if case["panels"] != "false" {
            // The reference's boxes; a line of text for the others.
            let class = if case["content"] == "box" {
                "w-20 h-10"
            } else {
                "w-10 h-5"
            };
            item = item.content(View::new().class(class));
        }
        ours = ours.item(item);
    }
    ours = ours.default_selected(number(case, "selected").unwrap() as usize);
    // A spacing step of the class scale is 4px.
    if let Some(height) = number(case, "height") {
        ours = ours.class(format!("h-{}", height / 4.0));
    }
    let width = number(case, "width").unwrap_or_else(|| measured(&case["root"])[2]);
    let direction = if case["dir"] == "rtl" {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    Mikui::new().child(
        View::new()
            .class(format!("flex flex-col w-{}", width / 4.0))
            .direction(direction)
            .child(ours),
    )
}

fn differs(found: &[Box4], wanted: &[Box4]) -> bool {
    found.len() != wanted.len()
        || found
            .iter()
            .flatten()
            .zip(wanted.iter().flatten())
            .any(|(a, b)| (a - b).abs() > 0.02)
}

#[test]
fn every_measured_case_is_placed_where_the_reference_has_it() {
    let text =
        include_str!("../../../examples/shadcn-parity/measured/shadcn-nova/tabs-positions.json");
    let data: Value = serde_json::from_str(text).unwrap();
    let cases = data["cases"].as_array().unwrap();
    let mut failed = Vec::new();
    for case in cases {
        let labels = Labels(label_widths(cases, case));
        let app = view(case);
        let tree = app.tree();
        let outer = tree.get(tree.root()).unwrap().children[0];
        let root = tree.get(outer).unwrap().children[0];
        let reading = tabs::read(tree, root).unwrap();
        let layout = compute_layout(tree, Size::new(1280.0, 800.0), &labels);
        let rect = |id| {
            let found = layout.get(id).expect("laid out");
            let (at, size) = (found.origin, found.size);
            [at.x, at.y, size.width, size.height]
        };
        let selected = reading.selected.unwrap();
        let panel = reading.panels[selected];

        // The root's size, and every part from its corner.
        let [left, top, width, height] = rect(root);
        let part = |[x, y, w, h]: Box4| [x - left, y - top, w, h];
        let mut ours = vec![[0.0, 0.0, width, height], part(rect(reading.list))];
        ours.extend(reading.triggers.iter().map(|&id| part(rect(id))));
        ours.extend(panel.map(|id| part(rect(id))));

        let [x, y, w, h] = measured(&case["root"]);
        let from_root = |value: &Value| {
            let [left, top, width, height] = measured(value);
            [left - x, top - y, width, height]
        };
        let mut wanted = vec![[0.0, 0.0, w, h], from_root(&case["list"])];
        wanted.extend(case["triggers"].as_array().unwrap().iter().map(from_root));
        wanted.extend((!case["panel"].is_null()).then(|| from_root(&case["panel"])));

        let name = format!(
            "{} {} {} {} of {} at {selected} w {} h {} panels {}",
            case["variant"],
            case["orientation"],
            case["dir"],
            case["content"],
            case["tabs"],
            case["width"],
            case["height"],
            case["panels"],
        );
        if differs(&ours, &wanted) {
            failed.push(format!("{name}: {ours:?}, not {wanted:?}"));
        }

        // Not in the file: a vertical list's labels start at the start side.
        if case["orientation"] == "vertical" {
            for (index, &trigger) in reading.triggers.iter().enumerate() {
                let label = tree.get(trigger).unwrap().children[0];
                let [at, _, wide, _] = rect(label);
                let [from, _, whole, _] = rect(trigger);
                let start = if case["dir"] == "rtl" {
                    from + whole - (at + wide)
                } else {
                    at - from
                };
                if (start - inset()).abs() > 0.02 {
                    failed.push(format!("{name}: label {index} starts {start} in"));
                }
            }
        }
    }
    assert!(!cases.is_empty());
    assert!(failed.is_empty(), "{}\n{}", failed.len(), failed.join("\n"));
}
