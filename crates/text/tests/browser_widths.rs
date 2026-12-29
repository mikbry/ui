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

const SIZE: f32 = 14.0;
/// Words with `ffi`, `fi`, `ff`, `ft` and `tt` ligatures.
const LIGATED: &[&str] = &[
    "office",
    "ffi",
    "fi",
    "ff",
    "ft",
    "tt",
    "offices",
    "affix",
    "fifty",
    "left after",
    "butter otter",
    "office\nfinal office",
];

/// `(clusters, width)` of every line. One face, so each line is one run.
fn lines(text: &str, max_width: Option<f32>, max_lines: Option<usize>) -> Vec<(Vec<u32>, f32)> {
    let (system, id) = lato();
    let spec = LayoutSpec {
        max_lines,
        ..spec(id, SIZE)
    };
    system
        .layout(text, &spec, max_width)
        .iter()
        .map(|run| {
            let clusters = run.glyphs.iter().map(|g| g.cluster).collect();
            let width = run.glyphs.iter().map(|g| g.x_advance_px).sum();
            (clusters, width)
        })
        .collect()
}

/// Widths from narrower than any letter to wider than any word here.
fn widths() -> impl Iterator<Item = f32> {
    (16..=480).map(|step| step as f32 * 0.125)
}

fn too_wide(text: &str, max_lines: Option<usize>) -> Vec<(f32, Vec<u32>, f32)> {
    let mut wrong = Vec::new();
    for max in widths() {
        for (clusters, width) in lines(text, Some(max), max_lines) {
            // One character, or nothing but the ellipsis, may not fit.
            let real = clusters
                .iter()
                .filter(|&&c| (c as usize) < text.chars().count())
                .count();
            let ellipsis = real < clusters.len();
            let allowed = if ellipsis { real == 0 } else { real == 1 };
            if width > max && !allowed {
                wrong.push((max, clusters, width));
            }
        }
    }
    wrong
}

#[test]
fn a_line_that_cuts_the_office_ligature_fits() {
    for (clusters, width) in lines("office", Some(17.0), None) {
        assert!(width <= 17.0, "{clusters:?} is {width} px wide");
    }
}

#[test]
fn no_line_is_too_wide_because_a_ligature_was_cut() {
    for text in LIGATED {
        let wrong = too_wide(text, None);
        assert!(wrong.is_empty(), "{text:?} (max, line, width): {wrong:?}");
        // Every character but the breaking space stays, once and in order.
        let kept: Vec<u32> = (0u32..)
            .zip(text.chars())
            .filter(|(_, c)| !c.is_whitespace())
            .map(|(i, _)| i)
            .collect();
        for max in widths() {
            let got: Vec<u32> = lines(text, Some(max), None)
                .into_iter()
                .flat_map(|line| line.0)
                .filter(|&c| !text.chars().nth(c as usize).unwrap().is_whitespace())
                .collect();
            assert_eq!(got, kept, "{text:?} at {max}");
        }
    }
}

#[test]
fn a_ligature_cut_at_the_start_or_end_of_a_line_is_measured_as_letters() {
    // `ffi` is clusters 1..4 of "office".
    let (mut at_start, mut at_end) = (false, false);
    for max in widths() {
        for (clusters, width) in lines("office", Some(max), None) {
            let start = matches!(clusters.first(), Some(2 | 3));
            let end = matches!(clusters.last(), Some(1 | 2));
            at_start |= start;
            at_end |= end;
            if (start || end) && clusters.len() > 1 {
                assert!(width <= max, "{clusters:?} at {max} is {width} px wide");
            }
        }
    }
    assert!(at_start && at_end);
}

#[test]
fn a_line_that_starts_inside_a_ligature_fits() {
    // The second letter of `ft` and of `tt` opens a line.
    for (text, max, from) in [("left after", 12.25, 7), ("butter otter", 17.375, 9)] {
        let lines = lines(text, Some(max), None);
        assert!(lines.iter().any(|line| line.0[0] == from), "{lines:?}");
        for (clusters, width) in &lines {
            assert!(*width <= max, "{text:?}: {clusters:?} is {width} px wide");
        }
    }
}

#[test]
fn an_ellipsis_line_fits_after_a_cut_ligature() {
    for text in LIGATED {
        for max_lines in 1..=3 {
            let wrong = too_wide(text, Some(max_lines));
            assert!(wrong.is_empty(), "{text:?}, {max_lines}: {wrong:?}");
            for max in widths() {
                assert!(lines(text, Some(max), Some(max_lines)).len() <= max_lines);
            }
        }
    }
}

#[test]
fn lines_that_cut_no_ligature_are_unchanged() {
    for text in ["Show Dialog and Resend Code", "office office offices"] {
        let (glyphs, _) = shape(text, None);
        // Room for the longest word, so no break falls inside one.
        let longest = text
            .split(' ')
            .map(|word| shape(word, None).1[0])
            .fold(0.0f32, f32::max);
        for max in widths().filter(|&max| max >= longest) {
            let chars: Vec<char> = text.chars().collect();
            let (ranges, _) =
                mikui_text::wrap::wrap_width_based(&chars, |i| glyphs[i].2, Some(max), usize::MAX);
            let expected: Vec<_> = ranges
                .into_iter()
                .flat_map(|r| glyphs[r].to_vec())
                .collect();
            assert_eq!(shape(text, Some(max)).0, expected, "{text:?} at {max}");
        }
    }
}
