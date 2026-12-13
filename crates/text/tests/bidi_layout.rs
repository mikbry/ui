//! Independent C++ HarfBuzz/ICU expectations through the retained bridge.
#![cfg(feature = "opentype-shaping")]

use std::sync::Arc;

use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::shaping::opentype::{
    layout_bidi_line, BidiLayoutError, LatinLayoutError, ShapeError,
};
use mikui_text::{CompositeTextSystem, FontId, HintingMode, LayoutSpec, TextAlign, TextSystem};

const FONT: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");
const MIXED: &str = "éffi (سَلَام) 12 z";
fn setup() -> (CompositeTextSystem, FontId) {
    let mut system = CompositeTextSystem::new();
    let id = system.register_sfnt_face(Arc::from(FONT), 0).unwrap();
    (system, id)
}
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

#[test]
fn retained_glyphs_extents_and_logical_utf8_match_harfbuzz() {
    let (system, font) = setup();
    // Independent parser reads metrics from the pinned font, not template runs.
    let face = ttf_parser::Face::parse(FONT, 0).unwrap();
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
            let spec = LayoutSpec {
                font_size_px: size,
                line_height_px: 80.0,
                ..Default::default()
            };
            let result = layout_bidi_line(
                &system,
                source,
                &spec,
                None,
                &[font],
                ParagraphDirection::Auto,
            )
            .unwrap();
            let layout = result.measured();
            let scale = size / f32::from(face.units_per_em());
            let a = f32::from(face.ascender()) * scale;
            let d = -f32::from(face.descender()) * scale;
            let baseline = a + (80.0 - a - d) / 2.0;
            assert_eq!(layout.runs.len(), 1);
            assert_eq!(layout.lines.len(), 1);
            near(layout.lines[0].baseline_px, baseline);
            near(layout.lines[0].ascent_px, a);
            near(layout.lines[0].descent_px, d);
            near(layout.block_height_px, 80.0);
            let run = &layout.runs[0];
            assert_eq!(run.font_id, font); // explicit candidates override bitmap spec
            assert_eq!(run.glyphs.len(), rows.len());
            let mut pen = 0;
            for (g, row) in run.glyphs.iter().zip(&rows) {
                assert_eq!(g.glyph_id, row[0] as u32);
                assert_eq!(
                    g.cluster as usize,
                    source[..row[1] as usize].chars().count()
                );
                near(run.origin_x_px + g.x_px, pen as f32 * scale);
                near(g.x_advance_px, row[2] as f32 * scale);
                near(g.x_offset_px, row[4] as f32 * scale);
                near(g.y_offset_px, row[5] as f32 * scale);
                near(
                    run.origin_x_px + g.x_px + g.x_offset_px,
                    (pen + row[4]) as f32 * scale,
                );
                near(
                    run.line_y_baseline_px - g.y_offset_px,
                    baseline - row[5] as f32 * scale,
                );
                assert_eq!(g.fallback_char, None);
                let (bytes, scalars) = result
                    .source_ranges()
                    .iter()
                    .find(|(_, s)| s.start == g.cluster as usize)
                    .unwrap();
                assert_eq!(bytes.start, row[1] as usize);
                assert_eq!(scalars.len(), source[bytes.clone()].chars().count());
                pen += row[2];
            }
            near(layout.logical_width_px, pen as f32 * scale);
            assert_eq!(result.source(), source);
        }
    }
}

#[test]
fn retained_order_and_empty_control_mapping_match_icu() {
    let (system, font) = setup();
    for fixture in include_str!("fixtures/amiri/bidi.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let fields: Vec<_> = fixture.split('|').collect();
        let direction = match fields[0] {
            "ltr" => ParagraphDirection::Ltr,
            "rtl" => ParagraphDirection::Rtl,
            _ => ParagraphDirection::Auto,
        };
        let source: String = fields[1]
            .split_whitespace()
            .map(|s| char::from_u32(u32::from_str_radix(s, 16).unwrap()).unwrap())
            .collect();
        let result = layout_bidi_line(
            &system,
            &source,
            &LayoutSpec::default(),
            None,
            &[font],
            direction,
        )
        .unwrap();
        let mut expected = Vec::new();
        for scalar in fields[3]
            .split_whitespace()
            .map(|n| n.parse::<usize>().unwrap())
        {
            let index = result
                .source_ranges()
                .iter()
                .position(|(_, s)| s.contains(&scalar))
                .unwrap();
            if !result.plan().clusters()[index].glyphs.is_empty() && expected.last() != Some(&index)
            {
                expected.push(index);
            }
        }
        let mut actual = Vec::new();
        for g in &result.measured().runs[0].glyphs {
            let index = result
                .source_ranges()
                .iter()
                .position(|(_, s)| s.start == g.cluster as usize)
                .unwrap();
            if actual.last() != Some(&index) {
                actual.push(index);
            }
        }
        assert_eq!(actual, expected, "{fixture}");
        for (c, (bytes, scalars)) in result.plan().clusters().iter().zip(result.source_ranges()) {
            assert_eq!(&c.bytes, bytes);
            assert_eq!(source[..bytes.start].chars().count(), scalars.start);
            assert_eq!(source[..bytes.end].chars().count(), scalars.end);
            if c.glyphs.is_empty() {
                assert!(!result.measured().runs[0]
                    .glyphs
                    .iter()
                    .any(|g| g.cluster as usize == scalars.start));
            }
        }
    }
}

#[test]
fn whole_face_fallback_and_refusals_leave_legacy_unchanged() {
    let (mut system, font) = setup();
    let lato = system
        .register_sfnt_face(
            Arc::from(include_bytes!("fixtures/lato/Lato-Regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    let spec = LayoutSpec {
        font_id: lato,
        font_size_px: 23.0,
        ..Default::default()
    };
    // Corrupt the actual contextual seen outline, leaving cmap/shaping intact.
    // The failed face's complete geometry and metrics must be discarded.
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
    let offset = u32::from_be_bytes(loca[1919 * 4..1919 * 4 + 4].try_into().unwrap()) as usize;
    let start = glyf.as_ptr() as usize - FONT.as_ptr() as usize + offset;
    let mut damaged = FONT.to_vec();
    damaged[start..start + 2].copy_from_slice(&(-1_i16).to_be_bytes());
    damaged[start + 10..start + 12].copy_from_slice(&0_u16.to_be_bytes());
    let broken = system.register_sfnt_face(damaged.into(), 0).unwrap();
    let revision = system.font_registry_revision();
    let before = system.layout(MIXED, &spec, Some(40.0));
    let auto = ParagraphDirection::Auto;
    let direct = layout_bidi_line(&system, MIXED, &spec, None, &[font], auto).unwrap();
    let retry = layout_bidi_line(&system, MIXED, &spec, None, &[lato, font], auto).unwrap();
    assert_eq!(direct.measured().runs, retry.measured().runs);
    assert_eq!(
        direct.measured().logical_width_px,
        retry.measured().logical_width_px
    );
    assert_eq!(direct.source_ranges(), retry.source_ranges());
    assert!(matches!(
        layout_bidi_line(&system, MIXED, &spec, None, &[broken], auto),
        Err(BidiLayoutError::Shape(ShapeError::NoUsableFace))
    ));
    let repaired = layout_bidi_line(&system, MIXED, &spec, None, &[broken, font], auto).unwrap();
    assert_eq!(repaired.measured().runs, direct.measured().runs);
    assert_eq!(repaired.source_ranges(), direct.source_ranges());

    for source in [
        "aאבz",
        "a🦀z",
        "ب\u{200d}ت",
        "ب\u{200f}ت",
        "a\tb",
        "ب\u{301}",
        "a\u{064e}",
    ] {
        assert!(matches!(
            layout_bidi_line(&system, source, &spec, None, &[font], auto),
            Err(BidiLayoutError::Shape(ShapeError::UnsupportedSource))
        ));
    }
    for source in ["", "a\nz", "a\r\nz", "a\u{2029}", "a\n"] {
        assert!(matches!(
            layout_bidi_line(&system, source, &spec, None, &[font], auto),
            Err(BidiLayoutError::Paragraph)
        ));
    }
    assert!(matches!(
        layout_bidi_line(&system, "\u{2067}\u{2069}", &spec, None, &[font], auto),
        Err(BidiLayoutError::Layout(LatinLayoutError::Geometry))
    ));
    assert!(matches!(
        layout_bidi_line(&system, MIXED, &spec, Some(10000.0), &[font], auto),
        Err(BidiLayoutError::Layout(LatinLayoutError::Wrapping))
    ));
    for changed in [
        LayoutSpec {
            max_lines: Some(1),
            ..spec.clone()
        },
        LayoutSpec {
            align: TextAlign::Center,
            ..spec.clone()
        },
        LayoutSpec {
            hinting: HintingMode::Normal,
            ..spec.clone()
        },
        LayoutSpec {
            font_generation: 1,
            ..spec.clone()
        },
        LayoutSpec {
            synthesis_flags: 1,
            ..spec.clone()
        },
        LayoutSpec {
            line_height_px: f32::NAN,
            ..spec.clone()
        },
    ] {
        assert!(layout_bidi_line(&system, MIXED, &changed, None, &[font], auto).is_err());
    }
    assert_eq!(system.layout(MIXED, &spec, Some(40.0)), before);
    assert_eq!(system.font_registry_revision(), revision);
    let bitmap = system.layout(MIXED, &LayoutSpec::default(), None);
    assert!(bitmap.iter().all(|r| r.font_id == FontId::BITMAP));
    assert_eq!(
        bitmap.iter().map(|r| r.glyphs.len()).sum::<usize>(),
        MIXED.chars().count()
    );
}
