#![cfg(feature = "opentype-shaping")]

use std::sync::Arc;

use mikui_text::shaping::opentype::bidi::{
    plan_bidi_text, BidiPlan, ParagraphDirection, PlanScript, MAX_OPEN_BRACKETS,
};
use mikui_text::shaping::opentype::{
    shape_latin_span, ShapeError, MAX_CANDIDATES, MAX_FONT_BYTES, MAX_SOURCE_BYTES,
};
use mikui_text::shaping::Direction;
use mikui_text::{CompositeTextSystem, FontId, LayoutSpec, TextEngine, TextSystem};

const FONT: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");
const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");
const MIXED: &str = "éffi (سَلَام) 12 z";

fn system() -> (CompositeTextSystem, FontId) {
    let mut system = CompositeTextSystem::new();
    let font = system.register_sfnt_face(Arc::from(FONT), 0).unwrap();
    (system, font)
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

fn check_partition(plan: &BidiPlan) {
    let mut end = 0;
    for cluster in plan.clusters() {
        assert_eq!(cluster.bytes.start, end);
        assert!(plan.source().get(cluster.bytes.clone()).is_some());
        end = cluster.bytes.end;
    }
    assert_eq!(end, plan.source().len());
    let mut order: Vec<_> = plan
        .paragraphs()
        .iter()
        .flat_map(|p| p.visual_order.iter().copied())
        .collect();
    order.sort_unstable();
    assert_eq!(order, (0..plan.clusters().len()).collect::<Vec<_>>());
}

#[test]
fn real_mixed_arabic_shaping_and_mirroring_match_independent_harfbuzz() {
    let (system, font) = system();
    let parsed = ttf_parser::Face::parse(FONT, 0).unwrap();
    for (source, oracle) in [
        (MIXED, include_str!("fixtures/amiri/mixed.shaping.txt")),
        (
            "س(ب) 12 z",
            include_str!("fixtures/amiri/mirrored.shaping.txt"),
        ),
    ] {
        let rows: Vec<Vec<i32>> = oracle
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split_whitespace().map(|n| n.parse().unwrap()).collect())
            .collect();
        for size in [11.0, 23.0, 47.5] {
            let plan =
                plan_bidi_text(&system, source, size, &[font], ParagraphDirection::Auto).unwrap();
            assert_eq!(plan.source(), source);
            check_partition(&plan);
            let scale = size / f32::from(parsed.units_per_em());
            let placed = plan.place_paragraph(0).unwrap();
            let mut row = rows.iter();
            let mut advance = 0;
            for placed in &placed {
                let cluster = &plan.clusters()[placed.logical_index];
                near(placed.left_px, advance as f32 * scale);
                assert_eq!(cluster.font_id, font);
                assert_eq!(cluster.render_class, system.render_class(font).unwrap());
                for (glyph, &(id, x, y)) in cluster.glyphs.iter().zip(&placed.glyphs) {
                    let expected = row.next().unwrap();
                    assert_eq!(id, expected[0] as u32);
                    assert_eq!(glyph.glyph_id, id);
                    assert_eq!(cluster.bytes.start, expected[1] as usize);
                    near(glyph.advance_px, expected[2] as f32 * scale);
                    assert_eq!(expected[3], 0);
                    near(glyph.offset_x_px, expected[4] as f32 * scale);
                    near(glyph.offset_y_px, -expected[5] as f32 * scale);
                    near(x, (advance + expected[4]) as f32 * scale);
                    near(y, -expected[5] as f32 * scale);
                    advance += expected[2];
                    system
                        .sfnt_face(font)
                        .unwrap()
                        .glyph_outline(id as u16)
                        .unwrap();
                }
                near(placed.right_px, advance as f32 * scale);
                if cluster.direction == Direction::Rtl {
                    near(placed.source_start_x_px, placed.right_px);
                    near(placed.source_end_x_px, placed.left_px);
                } else {
                    near(placed.source_start_x_px, placed.left_px);
                    near(placed.source_end_x_px, placed.right_px);
                }
            }
            assert!(row.next().is_none());
            near(
                placed.last().unwrap().right_px,
                rows.iter().map(|r| r[2]).sum::<i32>() as f32 * scale,
            );
            assert!(plan.place_paragraph(1).is_none());
        }
    }
    let plan = plan_bidi_text(&system, MIXED, 23.0, &[font], ParagraphDirection::Auto).unwrap();
    let seen = |bytes| plan.clusters().iter().find(|c| c.bytes == bytes).unwrap();
    assert_eq!(seen(2..5).glyphs.len(), 1); // real ffi substitution
    assert_eq!(seen(7..11).glyphs.len(), 2); // seen + fatha, original bytes
    assert_eq!(seen(11..15).glyphs.len(), 2); // lam + fatha
    assert_eq!(seen(7..11).glyphs[1].glyph_id, 1919); // contextual seen
    assert_ne!(parsed.glyph_index('س').unwrap().0, 1919);
    assert_eq!(seen(7..11).glyphs[0].advance_px, 0.0); // attached mark
    assert!(seen(7..11).glyphs[0].offset_x_px > 0.0);
    assert_eq!(seen(11..15).glyphs[1].glyph_id, 3075); // lam in lam-alef
}

#[test]
fn uba_levels_and_cluster_order_match_independent_icu_with_nested_controls() {
    let (system, font) = system();
    for fixture in include_str!("fixtures/amiri/bidi.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let columns: Vec<_> = fixture.split('|').collect();
        let direction = match columns[0] {
            "auto" => ParagraphDirection::Auto,
            "ltr" => ParagraphDirection::Ltr,
            "rtl" => ParagraphDirection::Rtl,
            _ => panic!("unknown fixture direction"),
        };
        let source: String = columns[1]
            .split_whitespace()
            .map(|s| char::from_u32(u32::from_str_radix(s, 16).unwrap()).unwrap())
            .collect();
        let levels: Vec<u8> = columns[2]
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let scalar_order: Vec<usize> = columns[3]
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let plan = plan_bidi_text(&system, &source, 23.0, &[font], direction)
            .unwrap_or_else(|e| panic!("{source:?} {direction:?}: {e}"));
        check_partition(&plan);
        let paragraph = &plan.paragraphs()[0];
        let byte_starts: Vec<_> = source.char_indices().map(|(i, _)| i).collect();
        let mut expected = Vec::new();
        for scalar in scalar_order {
            let byte = byte_starts[scalar];
            let index = plan
                .clusters()
                .iter()
                .position(|c| c.bytes.contains(&byte))
                .unwrap();
            if !plan.clusters()[index].glyphs.is_empty() && expected.last() != Some(&index) {
                expected.push(index);
            }
        }
        let actual: Vec<_> = paragraph
            .visual_order
            .iter()
            .copied()
            .filter(|&i| !plan.clusters()[i].glyphs.is_empty())
            .collect();
        assert_eq!(actual, expected, "{source:?} {direction:?}");
        for (byte, level) in byte_starts.iter().zip(levels) {
            let run = paragraph
                .runs
                .iter()
                .find(|r| r.bytes.contains(byte))
                .unwrap();
            // UBA X9 embedding controls may be assigned arbitrary levels by
            // implementations. Invisible slots do not affect paint order.
            if run.script != PlanScript::Invisible {
                assert_eq!(run.level, level, "{source:?} byte {byte} {direction:?}");
            }
        }
        for run in &paragraph.runs {
            assert!(run.level <= 126);
            assert_eq!(
                plan.clusters()[run.clusters.start].bytes.start,
                run.bytes.start
            );
            assert_eq!(
                plan.clusters()[run.clusters.end - 1].bytes.end,
                run.bytes.end
            );
        }
    }
}

#[test]
fn paragraphs_reset_order_and_pen_but_keep_global_original_bytes() {
    let (system, font) = system();
    let source = format!("{MIXED}\nس(ب) 12 z\r\n\nب\u{2029}z");
    let plan = plan_bidi_text(&system, &source, 23.0, &[font], ParagraphDirection::Auto).unwrap();
    check_partition(&plan);
    let mut end = 0;
    for (i, p) in plan.paragraphs().iter().enumerate() {
        assert_eq!(p.bytes.start, end);
        end = p.bytes.end;
        let own_source = &source[p.bytes.clone()];
        let alone =
            plan_bidi_text(&system, own_source, 23.0, &[font], ParagraphDirection::Auto).unwrap();
        assert_eq!(alone.paragraphs().len(), 1);
        assert_eq!(p.direction, alone.paragraphs()[0].direction);
        let placed = plan.place_paragraph(i).unwrap();
        near(placed[0].left_px, 0.0);
        for (actual, expected) in placed.iter().zip(alone.place_paragraph(0).unwrap()) {
            assert_eq!(actual.glyphs, expected.glyphs);
            near(actual.right_px, expected.right_px);
            let cluster = &plan.clusters()[actual.logical_index];
            let local = &alone.clusters()[expected.logical_index];
            assert_eq!(cluster.bytes.start, p.bytes.start + local.bytes.start);
            assert_eq!(cluster.bytes.end, p.bytes.start + local.bytes.end);
            assert!(p.bytes.start <= cluster.bytes.start && cluster.bytes.end <= p.bytes.end);
        }
    }
    assert_eq!(end, source.len());
    assert_eq!(plan.paragraphs()[0].direction, Direction::Ltr);
    assert_eq!(plan.paragraphs()[1].direction, Direction::Rtl);
    for c in plan.clusters().iter().filter(|c| {
        source[c.bytes.clone()]
            .chars()
            .all(|ch| matches!(ch, '\r' | '\n' | '\u{2029}'))
    }) {
        assert!(c.glyphs.is_empty());
    }
}

#[test]
fn whole_input_face_retry_includes_latin_and_failed_contextual_outline() {
    let (mut system, font) = system();
    let latin = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let revision = system.font_registry_revision();
    assert_eq!(
        plan_bidi_text(&system, MIXED, 23.0, &[latin], ParagraphDirection::Auto).unwrap_err(),
        ShapeError::NoUsableFace
    );
    let direct = plan_bidi_text(&system, MIXED, 23.0, &[font], ParagraphDirection::Auto).unwrap();
    let retried = plan_bidi_text(
        &system,
        MIXED,
        23.0,
        &[latin, font],
        ParagraphDirection::Auto,
    )
    .unwrap();
    assert_eq!(direct.clusters(), retried.clusters());
    assert_eq!(direct.place_paragraph(0), retried.place_paragraph(0));
    assert!(retried.clusters().iter().all(|c| c.font_id == font));
    let paragraphs = format!("ffi\n{MIXED}");
    let retried_paragraphs = plan_bidi_text(
        &system,
        &paragraphs,
        23.0,
        &[latin, font],
        ParagraphDirection::Auto,
    )
    .unwrap();
    let direct_paragraphs = plan_bidi_text(
        &system,
        &paragraphs,
        23.0,
        &[font],
        ParagraphDirection::Auto,
    )
    .unwrap();
    assert_eq!(retried_paragraphs.clusters(), direct_paragraphs.clusters());
    assert!(retried_paragraphs
        .clusters()
        .iter()
        .all(|c| c.font_id == font));
    for i in 0..retried_paragraphs.paragraphs().len() {
        assert_eq!(
            retried_paragraphs.place_paragraph(i),
            direct_paragraphs.place_paragraph(i)
        );
    }
    assert_eq!(system.font_registry_revision(), revision);

    // Break only the actual contextual seen outline, leaving cmap and shaping
    // tables intact. No partial Arabic/Latin result or scalar repair may escape.
    let parsed = ttf_parser::Face::parse(FONT, 0).unwrap();
    let table = |tag| {
        parsed
            .raw_face()
            .table(ttf_parser::Tag::from_bytes(tag))
            .unwrap()
    };
    let loca = table(b"loca");
    let glyf = table(b"glyf");
    assert_eq!(
        i16::from_be_bytes(table(b"head")[50..52].try_into().unwrap()),
        1
    );
    let id = 1919;
    let offset = u32::from_be_bytes(loca[id * 4..id * 4 + 4].try_into().unwrap()) as usize;
    let start = glyf.as_ptr() as usize - FONT.as_ptr() as usize + offset;
    let mut damaged = FONT.to_vec();
    damaged[start..start + 2].copy_from_slice(&(-1_i16).to_be_bytes());
    damaged[start + 10..start + 12].copy_from_slice(&0_u16.to_be_bytes());
    let broken = system.register_sfnt_face(damaged.into(), 0).unwrap();
    assert!(system
        .sfnt_face(broken)
        .unwrap()
        .glyph_outline(id as u16)
        .is_err());
    assert_eq!(
        plan_bidi_text(&system, MIXED, 23.0, &[broken], ParagraphDirection::Auto).unwrap_err(),
        ShapeError::NoUsableFace
    );
    let retried = plan_bidi_text(
        &system,
        MIXED,
        23.0,
        &[broken, font],
        ParagraphDirection::Auto,
    )
    .unwrap();
    assert_eq!(direct.clusters(), retried.clusters());
    assert_eq!(direct.place_paragraph(0), retried.place_paragraph(0));
}

#[test]
fn source_refusals_and_operational_caps_never_return_partial_success() {
    let (mut system, font) = system();
    let auto = ParagraphDirection::Auto;
    for source in [
        "aאבz",
        "aकz",
        "a🦀z",
        "a\u{200d}ب",
        "ب\u{200c}ت",
        "ب\u{06cc}",
        "\u{064e}ب",
        " \u{064e}",
        "a\u{064e}",
        "ب\u{301}",
        "a\u{34f}",
        "a\u{ad}",
        "a\tb",
        "a\u{2028}b",
        "a\u{2060}b",
        "\u{301}e",
        "ب\u{2067}\u{064e}ت",
        "ب\u{200f}ت",
        "ب\u{202b}\u{202c}ت",
        "ب\u{064e}\u{2067}\u{2069}ت",
    ] {
        assert_eq!(
            plan_bidi_text(&system, source, 23.0, &[font], auto).unwrap_err(),
            ShapeError::UnsupportedSource,
            "{source:?}"
        );
    }
    for source in [
        "a".repeat(MAX_SOURCE_BYTES + 1),
        "(".repeat(MAX_OPEN_BRACKETS + 1),
    ] {
        assert_eq!(
            plan_bidi_text(&system, &source, 23.0, &[font], auto).unwrap_err(),
            ShapeError::Limit
        );
    }
    assert!(plan_bidi_text(&system, &"(".repeat(MAX_OPEN_BRACKETS), 23.0, &[font], auto).is_ok());
    assert!(plan_bidi_text(&system, &" ".repeat(MAX_SOURCE_BYTES), 23.0, &[font], auto).is_ok());
    assert_eq!(
        plan_bidi_text(&system, "a", 23.0, &[font; MAX_CANDIDATES + 1], auto).unwrap_err(),
        ShapeError::Limit
    );
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, 4097.0] {
        assert_eq!(
            plan_bidi_text(&system, MIXED, size, &[font], auto).unwrap_err(),
            ShapeError::Size
        );
    }
    for candidates in [&[][..], &[FontId::BITMAP][..]] {
        assert_eq!(
            plan_bidi_text(&system, MIXED, 23.0, candidates, auto).unwrap_err(),
            ShapeError::NoUsableFace
        );
    }
    let empty = plan_bidi_text(&system, "", 23.0, &[], auto).unwrap();
    assert!(empty.clusters().is_empty() && empty.paragraphs().is_empty());
    let controls = plan_bidi_text(&system, "\u{2067}\u{2069}", 23.0, &[font], auto).unwrap();
    assert_eq!(controls.clusters().len(), 2);
    assert!(controls.clusters().iter().all(|c| c.glyphs.is_empty()));
    for source in ["ب\u{200f}\nت", "ب \u{200f}ت", "a\u{2067}ب\u{2069} z"] {
        assert!(
            plan_bidi_text(&system, source, 23.0, &[font], auto).is_ok(),
            "{source:?}"
        );
    }
    assert_eq!(
        plan_bidi_text(&system, "\u{2067}\u{2069}", 23.0, &[FontId::BITMAP], auto).unwrap_err(),
        ShapeError::NoUsableFace
    );
    let space = plan_bidi_text(&system, " ", 23.0, &[font], auto).unwrap();
    let glyph = space.clusters()[0].glyphs[0];
    assert!(glyph.advance_px > 0.0);
    assert!(system
        .sfnt_face(font)
        .unwrap()
        .glyph_outline(glyph.glyph_id as u16)
        .unwrap()
        .commands
        .is_empty());
    let mut oversized = FONT.to_vec();
    oversized.resize(MAX_FONT_BYTES + 1, 0);
    let oversized = system.register_sfnt_face(oversized.into(), 0).unwrap();
    assert_eq!(
        plan_bidi_text(&system, MIXED, 23.0, &[oversized], auto).unwrap_err(),
        ShapeError::NoUsableFace
    );
    assert!(plan_bidi_text(&system, MIXED, 23.0, &[oversized, font], auto).is_ok());
}

#[test]
fn same_source_latin_shaping_and_legacy_layout_remain_unchanged() {
    let (mut system, font) = system();
    let latin = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let source = "éffi fi fl q\u{301} é\u{301} e\u{301} ";
    let spec = LayoutSpec {
        font_id: latin,
        font_size_px: 23.0,
        ..Default::default()
    };
    let before: Vec<_> = [None, Some(20.0), Some(90.0)]
        .into_iter()
        .map(|w| system.layout(source, &spec, w))
        .collect();
    let mixed_spec = LayoutSpec {
        font_id: font,
        ..spec.clone()
    };
    let mixed_before = system.layout(MIXED, &mixed_spec, Some(30.0));
    let revision = system.font_registry_revision();
    let old = shape_latin_span(&system, source, 23.0, &[latin]).unwrap();
    let new = plan_bidi_text(&system, source, 23.0, &[latin], ParagraphDirection::Auto).unwrap();
    assert_eq!(new.clusters(), old.clusters());
    assert_eq!(new.place_paragraph(0).unwrap(), old.place());
    assert_eq!(
        shape_latin_span(&system, MIXED, 23.0, &[font]).unwrap_err(),
        ShapeError::UnsupportedSource
    );
    assert!(plan_bidi_text(&system, MIXED, 23.0, &[font], ParagraphDirection::Auto).is_ok());
    assert_eq!(system.layout(MIXED, &mixed_spec, Some(30.0)), mixed_before);
    assert_eq!(system.font_registry_revision(), revision);
    let engine = TextEngine::new(Arc::new(system));
    let prepared = engine.prepare(source, spec);
    for (w, expected) in [None, Some(20.0), Some(90.0)].into_iter().zip(before) {
        assert_eq!(prepared.layout(w).runs, expected);
    }
    // Unsupported is a refusal, never proof that the legacy bitmap renders
    // Hebrew. The explicit whole-source degradation remains caller-owned.
    let degraded = engine.system().layout("aאבz", &LayoutSpec::default(), None);
    assert!(degraded.iter().all(|r| r.font_id == FontId::BITMAP));
    assert_eq!(degraded.iter().map(|r| r.glyphs.len()).sum::<usize>(), 4);
}
