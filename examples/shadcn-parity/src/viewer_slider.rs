//! The seven Slider examples. The shared `Slider` has one horizontal thumb, so
//! examples with several values or a vertical track show what is missing.
use mikui_core::components::{Label, Slider, Text, View};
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
fn thumbs(max: f32, step: f32, values: &[f32]) -> View {
    values.iter().fold(
        column().child(note("No multi-thumb Slider: one per value.")),
        |column, value| column.child(slider(max, step, *value)),
    )
}

fn demo() -> Slider {
    slider(100.0, 1.0, 75.0)
}

fn range() -> View {
    thumbs(100.0, 5.0, &[25.0, 50.0])
}

fn multiple() -> View {
    thumbs(100.0, 10.0, &[10.0, 20.0, 70.0])
}

fn vertical() -> View {
    column()
        .child(note("No vertical Slider: horizontal tracks."))
        .child(slider(100.0, 1.0, 50.0))
        .child(slider(100.0, 1.0, 25.0))
}

fn controlled() -> View {
    column()
        .child(
            View::new()
                .class("flex items-center justify-between gap-2")
                .child(Label::new("Temperature"))
                .child(note("0.3, 0.7")),
        )
        .child(note("Initial values; Slider reports no changes."))
        .child(slider(1.0, 0.1, 0.3))
        .child(slider(1.0, 0.1, 0.7))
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
        let values: Vec<f32> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "slider" => {
                    props["value"].as_f64().map(|value| value as f32)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            values,
            [75.0, 25.0, 50.0, 10.0, 20.0, 70.0, 50.0, 25.0, 0.3, 0.7, 50.0, 75.0]
        );
    }
}
