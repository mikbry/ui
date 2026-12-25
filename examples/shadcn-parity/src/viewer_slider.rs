//! The seven Slider examples. Two-thumb examples use `RangeSlider`. Three
//! thumbs and vertical tracks have no shared component, so those rows say so.
use mikui_core::components::{slider::RangeSlider, Slider, Text, View};
use mikui_core::layout::Direction;

use super::{viewer_rows::Rows, viewer_rtl::localized};

const WIDTH: &str = "w-full max-w-xs";

fn slider(max: f32, step: f32, value: f32) -> Slider {
    Slider::new().max(max).step(step).value(value).class(WIDTH)
}

fn note(text: &str) -> Text {
    Text::new(text).class("text-sm text-muted-foreground")
}

fn column() -> View {
    View::new().class("flex flex-col w-full max-w-xs gap-3")
}

/// One independent slider for each authored thumb value.
fn demo() -> Slider {
    slider(100.0, 1.0, 75.0)
}

/// `RangeSlider` always shows its accessible label as a visible title.
fn range() -> View {
    View::new()
        .class(WIDTH)
        .child(RangeSlider::new("Range", [25.0, 50.0]).step(5.0))
}

/// One independent slider for each of the three authored values.
fn multiple() -> View {
    [10.0, 20.0, 70.0].into_iter().fold(
        column().child(note("No three-thumb Slider: one per value.")),
        |column, value| column.child(slider(100.0, 10.0, value)),
    )
}

fn vertical() -> View {
    column()
        .child(note("No vertical Slider: horizontal tracks."))
        .child(slider(100.0, 1.0, 50.0))
        .child(slider(100.0, 1.0, 25.0))
}

/// The authored readout, rounded to the step's one decimal.
fn readout(values: [f32; 2]) -> String {
    let [low, high] = values.map(|value| (value * 10.0).round() / 10.0);
    format!("{low}, {high}")
}

fn controlled() -> View {
    View::new().class(WIDTH).child(
        RangeSlider::new("Temperature", [0.3, 0.7])
            .max(1.0)
            .step(0.1)
            .description(readout),
    )
}

fn disabled() -> Slider {
    slider(100.0, 1.0, 50.0).disabled(true)
}

fn rtl() -> View {
    localized(|language| {
        let direction = if language == "en" {
            Direction::Ltr
        } else {
            Direction::Rtl
        };
        column()
            .direction(direction)
            .child(slider(100.0, 1.0, 75.0))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-slider-rows.json"))
        .sample("demo", demo())
        .sample("range", range())
        .sample("multiple", multiple())
        .sample("vertical", vertical())
        .sample("controlled", controlled())
        .sample("disabled", disabled())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn every_authored_thumb_value_has_a_shared_slider() {
        let app = Mikui::new().child(examples());
        let single: Vec<f32> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "slider" => {
                    props["value"].as_f64().map(|value| value as f32)
                }
                _ => None,
            })
            .collect();
        assert_eq!(single, [75.0, 10.0, 20.0, 70.0, 50.0, 25.0, 50.0, 75.0]);
        let ranges = app
            .tree()
            .nodes()
            .filter(|node| {
                app.tree()
                    .presentation::<mikui_runtime::view_geometry::ElementAttributes>(node.id)
                    .is_some_and(|a| a.0.iter().any(|(k, v)| *k == "role" && v == "slider"))
            })
            .count();
        assert_eq!(ranges, 4);
    }

    #[test]
    fn the_controlled_readout_hides_float_noise() {
        assert_eq!(readout([0.1 + 0.2, 0.7]), "0.3, 0.7");
    }
}
