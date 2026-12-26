//! Both browser panes lower the same four progress examples.
use super::{viewer_rows::Rows, viewer_rtl::localized};
use mikui_core::components::{ControlledProgress, Progress, Slider, View};
use mikui_core::layout::Direction;
use std::time::Duration;

fn demo() -> Progress {
    Progress::new("Progress")
        .compact()
        .value(13.)
        .value_after(Duration::from_millis(500), 66.)
}

fn label() -> Progress {
    Progress::new("Upload progress")
        .value(56.)
        .label("Upload progress")
        .show_value(true)
        .max_width_sm()
}

fn controlled() -> ControlledProgress {
    ControlledProgress::new(
        Progress::new("Progress"),
        Slider::new().value(50.).min(0.).max(100.).step(1.),
    )
}

fn rtl() -> View {
    localized(|language| {
        let (direction, label) = match language {
            "he" => (Direction::Rtl, "התקדמות העלאה"),
            "en" => (Direction::Ltr, "Upload progress"),
            _ => (Direction::Rtl, "تقدم الرفع"),
        };
        Progress::new(label)
            .value(56.)
            .label(label)
            .show_value(true)
            .max_width_sm()
            .direction(direction)
            .arabic_digits(language == "ar")
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-progress-rows.json"))
        .sample("demo", demo())
        .sample("label", label())
        .sample("controlled", controlled())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_examples_mount_with_independent_live_values() {
    use mikui_core::components::Mikui;
    use mikui_runtime::view_geometry::ElementAttributes;
    let app = Mikui::new().child(examples());
    let tree = app.tree();
    let ranges = tree
        .nodes()
        .filter_map(|node| {
            let attrs = &tree.presentation::<ElementAttributes>(node.id)?.0;
            let attr = |name| {
                attrs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value.as_str())
            };
            Some((attr("role")?, attr("aria-valuenow")?))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        ranges,
        [
            ("progressbar", "13"),
            ("progressbar", "56"),
            ("progressbar", "50"),
            ("slider", "50"),
            ("progressbar", "56")
        ]
    );
}

#[cfg(all(test, feature = "webgpu-canvas"))]
#[test]
fn arabic_numeric_label_paints_the_percent_sign_on_the_left() {
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;
    use mikui_text::{CompositeTextSystem, LayoutSpec, TextSystem};
    use std::sync::Arc;
    let app = Mikui::new().child(rtl());
    let label = app
        .tree()
        .nodes()
        .find_map(|node| match &node.kind {
            NodeKind::Text(text) if text.content.ends_with("٥٦%") => Some(text.content.as_str()),
            _ => None,
        })
        .unwrap();
    let mut system = CompositeTextSystem::new();
    let font_id = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../fonts/lato/Lato-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    super::viewer_rtl::configure_bidi_labels(&mut system, &[font_id], &[]).unwrap();
    let runs = system.layout(
        label,
        &LayoutSpec {
            font_id,
            font_size_px: 14.,
            line_height_px: 20.,
            ..Default::default()
        },
        None,
    );
    let visual: String = runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .map(|glyph| label.chars().nth(glyph.cluster as usize).unwrap())
        .collect();
    assert_eq!(visual, "%٥٦");
}
