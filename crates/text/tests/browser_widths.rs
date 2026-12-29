//! Labels are as wide as a browser draws them, with the same font files.

use std::sync::Arc;

use mikui_text::{layout_width_px, CompositeTextSystem, FontId, LayoutSpec, TextSystem};

const MEDIUM: &[u8] = include_bytes!("fixtures/lato/Lato-Medium.ttf");

fn lato() -> (CompositeTextSystem, FontId) {
    let mut system = CompositeTextSystem::new();
    let id = system.register_sfnt_face(Arc::from(MEDIUM), 0).unwrap();
    (system, id)
}

fn spec(font_id: FontId, font_size_px: f32) -> LayoutSpec {
    LayoutSpec {
        font_id,
        font_size_px,
        ..LayoutSpec::default()
    }
}

/// `(glyph, cluster, advance)` of every glyph, and the width of every line.
fn shape(text: &str, max_width: Option<f32>) -> (Vec<(u32, u32, f32)>, Vec<f32>) {
    let (system, id) = lato();
    let spec = spec(id, 14.0);
    let runs = system.layout(text, &spec, max_width);
    let glyphs = runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .map(|g| (g.glyph_id, g.cluster, g.x_advance_px))
        .collect();
    let widths = mikui_text::TextLayout::from_runs(runs, &spec)
        .lines
        .iter()
        .map(|line| line.width_px)
        .collect();
    (glyphs, widths)
}

fn glyph(c: char) -> u32 {
    shape(&c.to_string(), None).0[0].0
}

#[test]
fn labels_are_as_wide_as_in_a_browser() {
    // Width of a `Range` over each label in Chrome, Lato Medium from the same
    // file, normal letter spacing, 1x.
    let page = [
        ("Left", 14.0, 23.75),
        ("Top", 14.0, 22.453125),
        ("Bottom", 14.0, 45.953125),
        ("Right", 14.0, 32.25),
        ("Sticky Footer", 14.0, 81.046875),
        ("Show Dialog", 14.0, 77.0),
        ("Next", 14.0, 29.953125),
        ("Resend Code", 12.0, 69.390625),
    ];
    let (system, id) = lato();
    let wrong: Vec<_> = page
        .iter()
        .filter_map(|&(text, size, width)| {
            let spec = spec(id, size);
            let runs = system.layout(text, &spec, None);
            let ours = mikui_text::TextLayout::from_runs(runs, &spec).logical_width_px;
            (layout_width_px(ours) != width).then_some((text, ours, width))
        })
        .collect();
    assert!(wrong.is_empty(), "(label, canvas, page): {wrong:?}");
}

#[test]
fn a_ligature_keeps_one_advance_for_each_character() {
    let (glyphs, _) = shape("Left", None);
    assert_eq!(glyphs.iter().map(|g| g.1).collect::<Vec<_>>(), [0, 1, 2, 3]);
    // `ft` is drawn by its first character; the second has no ink.
    assert_ne!(glyphs[2].0, glyph('f'));
    assert_eq!(glyphs[3].0, glyph(' '));
    assert_eq!(glyphs[2].2, glyphs[3].2);
}

#[test]
fn a_break_inside_a_ligature_goes_back_to_its_letters() {
    // Too narrow for two characters, so every letter has a line.
    let (glyphs, widths) = shape("ft", Some(5.0));
    assert_eq!(
        glyphs.iter().map(|g| g.0).collect::<Vec<_>>(),
        [glyph('f'), glyph('t')]
    );
    assert_eq!(widths, [shape("f", None).1[0], shape("t", None).1[0]]);
}

#[test]
fn an_ellipsis_inside_a_ligature_keeps_the_letter() {
    let (system, id) = lato();
    let mut spec = spec(id, 14.0);
    spec.max_lines = Some(1);
    let fits = shape("Lef", None).1[0] + shape("…", None).1[0];
    let runs = system.layout("Left side", &spec, Some(fits + 0.01));
    let glyphs: Vec<_> = runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .map(|g| g.glyph_id)
        .collect();
    assert_eq!(glyphs, [glyph('L'), glyph('e'), glyph('f'), glyph('…')]);
}

#[test]
fn a_width_is_rounded_up_to_the_browsers_unit() {
    assert_eq!(layout_width_px(76.986), 77.0);
    assert_eq!(layout_width_px(77.0), 77.0);
    assert_eq!(layout_width_px(0.0), 0.0);
}

#[test]
fn a_ligature_forms_at_the_end_of_a_very_long_text() {
    for filler in ["a", "word "] {
        let long = filler.repeat(70_000 / filler.len());
        let (glyphs, _) = shape(&format!("{long}Left"), None);
        let end: Vec<_> = glyphs[glyphs.len() - 4..].iter().map(|g| g.0).collect();
        let (label, _) = shape("Left", None);
        assert_eq!(
            end,
            label.iter().map(|g| g.0).collect::<Vec<_>>(),
            "{filler:?}"
        );
    }
}
