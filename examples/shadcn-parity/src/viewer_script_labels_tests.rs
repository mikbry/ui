//! No label of the examples that has Arabic or Hebrew falls out of the shaped
//! path, where it would be drawn unjoined or in the wrong order. And each
//! weight takes the script faces of that weight.

use std::collections::BTreeSet;
use std::sync::Arc;

use mikui_core::components::Mikui;
use mikui_runtime::NodeKind;
use mikui_text::{CompositeTextSystem, FontId, LayoutSpec, TextSystem};

use super::viewer_rtl::{configure_bidi_labels, set_test_language};

/// Labels that the shaped path may refuse.
const EXCEPTIONS: &[&str] = &[];

fn system() -> (CompositeTextSystem, [FontId; 3]) {
    let mut system = CompositeTextSystem::new();
    let faces = [
        &include_bytes!("../fonts/lato/Lato-Regular.ttf")[..],
        &include_bytes!("../fonts/lato/Lato-Medium.ttf")[..],
        &include_bytes!("../fonts/lato/Lato-Bold.ttf")[..],
    ]
    .map(|bytes| system.register_sfnt_face(Arc::from(bytes), 0).unwrap());
    // As Bubble and Message configure it, so that emoji are covered too.
    super::viewer_bubble::configure_emoji_labels(&mut system, &faces).unwrap();
    (system, faces)
}

fn spec(font_id: FontId) -> LayoutSpec {
    LayoutSpec {
        font_id,
        font_size_px: 14.0,
        line_height_px: 20.0,
        ..LayoutSpec::default()
    }
}

/// Letters and digits of the Arabic and Hebrew blocks, presentation forms too.
fn is_script_text(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(ch, '\u{0590}'..='\u{06ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
            && ch.is_alphanumeric()
    })
}

fn strings(value: &serde_json::Value, found: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => found.push(text.clone()),
        serde_json::Value::Array(values) => values.iter().for_each(|v| strings(v, found)),
        serde_json::Value::Object(values) => values.values().for_each(|v| strings(v, found)),
        _ => {}
    }
}

/// Every component the viewer has examples for on this target.
fn components() -> Vec<&'static str> {
    let mut wasm_only = false;
    include_str!("viewer.rs")
        .lines()
        .map(str::trim)
        .filter(|line| {
            let skipped = wasm_only;
            wasm_only = *line == "#[cfg(target_arch = \"wasm32\")]";
            !skipped
        })
        .filter_map(|line| line.split_once("\" => return "))
        .map(|(id, _)| id.trim_start_matches('"'))
        .collect()
}

/// The script texts of every component's tree in `language`.
fn labels(language: &str) -> BTreeSet<(&'static str, String)> {
    set_test_language(language);
    let mut found = BTreeSet::new();
    for component in components() {
        // The specimens of `button-specimens` lower a type of their own.
        let app = Mikui::new()
            .register::<super::viewer_button_specimens::Marked>()
            .child(super::viewer::content(component));
        for node in app.tree().nodes() {
            let mut texts = Vec::new();
            match &node.kind {
                NodeKind::Text(text) => texts.push(text.content.clone()),
                NodeKind::Button(button) => texts.push(button.label.clone()),
                NodeKind::TextField(field) => {
                    texts.push(field.value.clone());
                    texts.push(field.placeholder.clone());
                }
                NodeKind::Custom { props, .. } => strings(props, &mut texts),
                _ => {}
            }
            // A line break starts a new label.
            found.extend(
                texts
                    .iter()
                    .flat_map(|text| text.split('\n'))
                    .filter(|text| is_script_text(text))
                    .map(|text| (component, text.to_owned())),
            );
        }
    }
    found
}

#[test]
fn every_arabic_and_hebrew_label_of_the_examples_is_shaped() {
    let (system, faces) = system();
    // The path does refuse: no face here has this character.
    assert!(!system.shapes_label("漢 עברית", &spec(faces[0])));
    for language in ["ar", "he"] {
        let labels = labels(language);
        assert!(
            labels.len() > 300,
            "{language}: only {} labels",
            labels.len()
        );
        let refused: Vec<_> = labels
            .iter()
            .filter(|(_, text)| !EXCEPTIONS.contains(&text.as_str()))
            .filter(|(_, text)| {
                faces
                    .iter()
                    .any(|&face| !system.shapes_label(text, &spec(face)))
            })
            .collect();
        assert!(refused.is_empty(), "{language}: refused {refused:#?}");
    }
    set_test_language("ar");
}

#[test]
fn each_weight_takes_the_script_faces_of_its_weight() {
    let mut system = CompositeTextSystem::new();
    let faces = [
        &include_bytes!("../fonts/lato/Lato-Regular.ttf")[..],
        &include_bytes!("../fonts/lato/Lato-Medium.ttf")[..],
        &include_bytes!("../fonts/lato/Lato-Bold.ttf")[..],
    ]
    .map(|bytes| system.register_sfnt_face(Arc::from(bytes), 0).unwrap());
    configure_bidi_labels(&mut system, &faces, &[]).unwrap();
    // The same words get wider with each weight, as the three files do.
    for word in ["العربية", "עברית"] {
        let widths = faces.map(|face| {
            system
                .layout(word, &spec(face), None)
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(|glyph| glyph.x_advance_px)
                .sum::<f32>()
        });
        assert!(
            widths[0] < widths[1] && widths[1] < widths[2],
            "{word}: {widths:?}"
        );
    }
}
