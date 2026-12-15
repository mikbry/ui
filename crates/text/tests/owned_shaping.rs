//! Exact fixtures for the owned OpenType shaper against checked-in
//! HarfBuzz 11.2.1 oracles, using the real pinned Lato and Amiri fonts.
//! No HarfRust is involved; run without any feature.

use std::sync::Arc;

use mikui_text::shaping::owned::{shape_span, OwnedShapeError, Script};
use mikui_text::shaping::Direction;
use mikui_text::{CompositeTextSystem, FontId};

const SOURCE: &str = "éffi fi fl q\u{301} é\u{301} e\u{301} ";
const LATO: &[(&[u8], &str)] = &[
    (
        include_bytes!("fixtures/lato/Lato-Regular.ttf"),
        include_str!("fixtures/lato/Lato-Regular.shaping.txt"),
    ),
    (
        include_bytes!("fixtures/lato/Lato-Medium.ttf"),
        include_str!("fixtures/lato/Lato-Medium.shaping.txt"),
    ),
    (
        include_bytes!("fixtures/lato/Lato-Bold.ttf"),
        include_str!("fixtures/lato/Lato-Bold.shaping.txt"),
    ),
    (
        include_bytes!("fixtures/lato/Lato-Italic.ttf"),
        include_str!("fixtures/lato/Lato-Italic.shaping.txt"),
    ),
];
const AMIRI: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

fn rows(oracle: &str) -> Vec<Vec<i32>> {
    oracle
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_whitespace().map(|n| n.parse().unwrap()).collect())
        .collect()
}

fn register(data: &[u8]) -> (CompositeTextSystem, FontId) {
    let mut system = CompositeTextSystem::new();
    let id = system.register_sfnt_face(Arc::from(data), 0).unwrap();
    (system, id)
}

#[test]
fn latin_gsub_gpos_and_clusters_match_harfbuzz_for_all_lato_faces() {
    for &(data, oracle) in LATO {
        let (system, id) = register(data);
        let expected = rows(oracle);
        for size in [11.0, 23.0, 47.5] {
            let line =
                shape_span(&system, SOURCE, size, &[id], Direction::Ltr, Script::Latin).unwrap();
            let scale = size / f32::from(ttf_parser::Face::parse(data, 0).unwrap().units_per_em());
            let flat: Vec<_> = line
                .clusters()
                .iter()
                .flat_map(|c| c.glyphs.iter().map(move |g| (c, g)))
                .collect();
            assert_eq!(flat.len(), expected.len());
            for ((c, g), row) in flat.iter().zip(&expected) {
                assert_eq!(g.glyph_id, row[0] as u32);
                assert_eq!(c.bytes.start, row[1] as usize);
                near(g.advance_px, row[2] as f32 * scale);
                near(g.offset_x_px, row[4] as f32 * scale);
                near(g.offset_y_px, -row[5] as f32 * scale);
            }
        }
    }
}

/// Visual (left-to-right) glyph rows of one span, bytes rebased by `base`.
fn visual(
    system: &CompositeTextSystem,
    id: FontId,
    text: &str,
    base: usize,
    direction: Direction,
    script: Script,
) -> Vec<(u32, usize, f32, f32, f32)> {
    let line = shape_span(system, text, 1000.0, &[id], direction, script).unwrap();
    let placed = line.place();
    let mut out = Vec::new();
    for p in &placed {
        let cluster = &line.clusters()[p.logical_index];
        for g in &cluster.glyphs {
            out.push((
                g.glyph_id,
                cluster.bytes.start + base,
                g.advance_px,
                g.offset_x_px,
                g.offset_y_px,
            ));
        }
    }
    out
}

fn check(expected: &str, spans: &[(&str, usize, Direction, Script)]) {
    let (system, id) = register(AMIRI);
    let mut got = Vec::new();
    for &(text, base, dir, script) in spans {
        got.extend(visual(&system, id, text, base, dir, script));
    }
    let want = rows(expected);
    assert_eq!(got.len(), want.len(), "{got:?}");
    // Size 1000 on a 1000-upem face: pixels equal font units.
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(g.0, w[0] as u32, "{got:?}");
        assert_eq!(g.1, w[1] as usize);
        near(g.2, w[2] as f32);
        near(g.3, w[4] as f32);
        near(g.4, -w[5] as f32);
    }
}

#[test]
fn arabic_joining_marks_ligatures_and_cursive_match_harfbuzz() {
    use Direction::{Ltr, Rtl};
    use Script::{Arabic, Latin};
    check(
        include_str!("fixtures/amiri/mixed.shaping.txt"),
        &[
            ("éffi (", 0, Ltr, Latin),
            ("سَلَام", 7, Rtl, Arabic),
            (") 12 z", 19, Ltr, Latin),
        ],
    );
}

#[test]
fn rtl_mirroring_matches_harfbuzz() {
    use Direction::{Ltr, Rtl};
    use Script::{Arabic, Latin};
    // Hand-itemized per UAX #9 levels: RTL letters/brackets, LTR digits.
    check(
        include_str!("fixtures/amiri/mirrored.shaping.txt"),
        &[
            ("z", 10, Ltr, Latin),
            (" ", 9, Rtl, Latin),
            ("12", 7, Ltr, Latin),
            ("س(ب) ", 0, Rtl, Arabic),
        ],
    );
}

#[test]
fn rejects_out_of_repertoire_source_and_orphan_marks() {
    let (system, id) = register(AMIRI);
    for (text, script) in [
        ("a\u{5d0}", Script::Latin),
        ("\u{301}", Script::Latin),
        ("\u{64e}", Script::Arabic),
        ("a", Script::Arabic),
        ("\u{200d}", Script::Arabic),
    ] {
        assert_eq!(
            shape_span(&system, text, 16.0, &[id], Direction::Ltr, script).unwrap_err(),
            OwnedShapeError::UnsupportedSource
        );
    }
    assert_eq!(
        shape_span(&system, "a", 0.0, &[id], Direction::Ltr, Script::Latin).unwrap_err(),
        OwnedShapeError::Size
    );
    assert_eq!(
        shape_span(&system, "a", 16.0, &[], Direction::Ltr, Script::Latin).unwrap_err(),
        OwnedShapeError::NoUsableFace
    );
}

