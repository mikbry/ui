//! The seven Slider examples, with the reference's classes.
use mikui_core::components::{slider::RangeSlider, Slider, SliderOrientation, View};

use super::{viewer_rows::Rows, viewer_rtl::localized};

fn slider(step: f32, values: &[f32]) -> Slider {
    Slider::new()
        .max(100.0)
        .step(step)
        // The reference's, whatever the step.
        .large_step(10.0)
        .values(values.iter().copied())
}

fn horizontal(step: f32, values: &[f32]) -> Slider {
    slider(step, values).class("mx-auto w-full max-w-xs")
}

fn demo() -> Slider {
    horizontal(1.0, &[75.0])
}

fn range() -> Slider {
    horizontal(5.0, &[25.0, 50.0])
}

fn multiple() -> Slider {
    horizontal(10.0, &[10.0, 20.0, 70.0])
}

fn vertical() -> View {
    [50.0, 25.0].into_iter().fold(
        View::new().class("mx-auto flex w-full max-w-xs items-center justify-center gap-6"),
        |row, value| {
            row.child(
                slider(1.0, &[value])
                    .orientation(SliderOrientation::Vertical)
                    .class("h-40"),
            )
        },
    )
}

/// The authored readout, rounded to the step's one decimal.
fn readout(values: [f32; 2]) -> String {
    let [low, high] = values.map(|value| (value * 10.0).round() / 10.0);
    format!("{low}, {high}")
}

/// `RangeSlider` is the reference's grid: its label and readout in one row,
/// which follows the thumbs, above the Slider.
fn controlled() -> RangeSlider {
    RangeSlider::new("Temperature", [0.3, 0.7])
        .max(1.0)
        .step(0.1)
        .large_step(10.0)
        .description(readout)
        .output_beside_title()
}

fn disabled() -> Slider {
    horizontal(1.0, &[50.0]).disabled(true)
}

fn rtl() -> View {
    localized(|_| horizontal(1.0, &[75.0]))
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
    use mikui_core::components::{slider, Mikui};
    use mikui_runtime::NodeKind;

    /// One per Slider of the reference's seven examples, in their order.
    #[test]
    fn every_slider_is_the_references() {
        use SliderOrientation::{Horizontal, Vertical};
        let app = Mikui::new().child(examples());
        let tree = app.tree();
        let mut sliders: Vec<slider::SliderReading> = Vec::new();
        for node in tree.nodes() {
            // A thumb and a RangeSlider's group answer `read` too.
            if let Some(read) = slider::read(tree, node.id) {
                if sliders.iter().all(|s| s.thumbs != read.thumbs) {
                    sliders.push(read);
                }
            }
        }
        let found: Vec<_> = sliders
            .into_iter()
            .map(|s| (s.values, s.min, s.max, s.step, s.orientation, s.disabled))
            .collect();
        let wanted = |values: &[f32], max, step, orientation, disabled| {
            (values.to_vec(), 0.0, max, step, orientation, disabled)
        };
        assert_eq!(
            found,
            [
                wanted(&[75.0], 100.0, 1.0, Horizontal, false),
                wanted(&[25.0, 50.0], 100.0, 5.0, Horizontal, false),
                wanted(&[10.0, 20.0, 70.0], 100.0, 10.0, Horizontal, false),
                wanted(&[50.0], 100.0, 1.0, Vertical, false),
                wanted(&[25.0], 100.0, 1.0, Vertical, false),
                wanted(&[0.3, 0.7], 1.0, 0.1, Horizontal, false),
                wanted(&[50.0], 100.0, 1.0, Horizontal, true),
                wanted(&[75.0], 100.0, 1.0, Horizontal, false),
            ]
        );
        let shown = |node: &mikui_runtime::Node| matches!(&node.kind, NodeKind::Text(text) if text.content == "0.3, 0.7");
        assert!(tree.nodes().any(shown));
    }

    #[test]
    fn the_controlled_readout_hides_float_noise() {
        assert_eq!(readout([0.1 + 0.2, 0.7]), "0.3, 0.7");
    }
}
