#![cfg(feature = "opentype-shaping")]

use std::{num::NonZeroUsize, sync::Arc};

use mikui_text::shaping::opentype::{
    shape_latin_span, ShapeError, MAX_CANDIDATES, MAX_FONT_BYTES, MAX_SOURCE_BYTES,
};
use mikui_text::shaping::Direction;
use mikui_text::{CompositeTextSystem, FontId, LayoutSpec, TextEngine, TextSystem};

const SOURCE: &str = "éffi fi fl q\u{301} é\u{301} e\u{301} ";
const FONTS: &[(&[u8], &str)] = &[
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

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

#[test]
fn font_driven_ligatures_marks_and_original_bytes_match_independent_harfbuzz() {
    for &(data, expected) in FONTS {
        let mut system = CompositeTextSystem::new();
        let id = system.register_sfnt_face(Arc::from(data), 0).unwrap();
        let oracle = ttf_parser::Face::parse(data, 0).unwrap();
        let expected: Vec<Vec<i32>> = expected
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split_whitespace().map(|n| n.parse().unwrap()).collect())
            .collect();
        for size in [11.0, 23.0, 47.5] {
            let line = shape_latin_span(&system, SOURCE, size, &[id]).unwrap();
            assert_eq!(line.source(), SOURCE);
            let scale = size / f32::from(oracle.units_per_em());
            let flat: Vec<_> = line
                .clusters()
                .iter()
                .flat_map(|c| c.glyphs.iter().map(move |g| (c, g)))
                .collect();
            assert_eq!(flat.len(), expected.len());
            for ((cluster, glyph), row) in flat.iter().zip(&expected) {
                assert_eq!(glyph.glyph_id, row[0] as u32);
                assert_eq!(cluster.bytes.start, row[1] as usize);
                assert_eq!(cluster.direction, Direction::Ltr);
                assert_eq!(cluster.font_id, id);
                assert_eq!(cluster.render_class, system.render_class(id).unwrap());
                near(glyph.advance_px, row[2] as f32 * scale);
                assert_eq!(row[3], 0);
                near(glyph.offset_x_px, row[4] as f32 * scale);
                near(glyph.offset_y_px, -row[5] as f32 * scale);
            }
            assert_eq!(
                line.clusters()
                    .iter()
                    .map(|c| c.bytes.clone())
                    .collect::<Vec<_>>(),
                vec![
                    0..2,
                    2..5,
                    5..6,
                    6..8,
                    8..9,
                    9..11,
                    11..12,
                    12..15,
                    15..16,
                    16..20,
                    20..21,
                    21..24,
                    24..25
                ]
            );
            assert_eq!(line.scalar_range(9), Some(14..16));
            assert_eq!(line.clusters()[1].glyphs.len(), 1); // ffi GSUB
            assert_eq!(line.clusters()[7].glyphs.len(), 2); // q + acute GPOS
            assert_eq!(line.clusters()[9].glyphs.len(), 2); // é + acute GPOS
            assert_eq!(line.clusters()[11].glyphs.len(), 1); // internal normalization e + acute
            assert!(line.clusters()[9].glyphs[1].offset_y_px < 0.0);
            let placed = line.place();
            let mut pen = 0.0;
            for (p, c) in placed.iter().zip(line.clusters()) {
                near(p.left_px, pen);
                for (g, &(id, x, y)) in c.glyphs.iter().zip(&p.glyphs) {
                    assert_eq!(id, g.glyph_id);
                    near(x, pen + g.offset_x_px);
                    near(y, g.offset_y_px);
                    pen += g.advance_px;
                }
                near(p.right_px, pen);
            }
            near(pen, expected.iter().map(|row| row[2] as f32 * scale).sum());
            for cap in 1..=15 {
                assert_eq!(
                    line.uniform_runs(NonZeroUsize::new(cap).unwrap())
                        .map(|r| r.source().to_owned())
                        .collect::<String>(),
                    SOURCE
                );
                assert_eq!(line.place(), placed);
            }
            let space = line.clusters().last().unwrap().glyphs[0];
            assert!(space.advance_px > 0.0);
            assert!(system
                .sfnt_face(id)
                .unwrap()
                .glyph_outline(space.glyph_id as u16)
                .unwrap()
                .commands
                .is_empty());
        }
    }
}

#[test]
fn fallback_retries_the_entire_span_and_rejects_failed_shaped_outlines() {
    let mut system = CompositeTextSystem::new();
    let abel = system
        .register_sfnt_face(
            Arc::from(include_bytes!("fixtures/abel/Abel-Regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    let lato = system.register_sfnt_face(Arc::from(FONTS[0].0), 0).unwrap();
    assert!(system
        .sfnt_face(abel)
        .unwrap()
        .glyph_index('\u{301}')
        .is_none());
    let revision = system.font_registry_revision();
    let line = shape_latin_span(&system, SOURCE, 23.0, &[abel, lato]).unwrap();
    assert!(line.clusters().iter().all(|c| c.font_id == lato));
    assert_eq!(
        shape_latin_span(&system, SOURCE, 23.0, &[abel]).unwrap_err(),
        ShapeError::NoUsableFace
    );
    assert_eq!(system.font_registry_revision(), revision);

    // Corrupt only ffi's outline into an unsupported point-matched composite.
    // The font still registers and GSUB still emits glyph 76. cmap coverage
    // cannot detect this failure, and substituting its first 'f' is unsafe.
    let data = FONTS[0].0;
    let parsed = ttf_parser::Face::parse(data, 0).unwrap();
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
    let offset = u32::from_be_bytes(loca[76 * 4..77 * 4].try_into().unwrap()) as usize;
    let start = glyf.as_ptr() as usize - data.as_ptr() as usize + offset;
    let mut damaged = data.to_vec();
    damaged[start..start + 2].copy_from_slice(&(-1_i16).to_be_bytes());
    damaged[start + 10..start + 12].copy_from_slice(&0_u16.to_be_bytes());
    let broken = system.register_sfnt_face(damaged.into(), 0).unwrap();
    assert!(system.sfnt_face(broken).unwrap().glyph_outline(76).is_err());
    assert_eq!(
        shape_latin_span(&system, "ffi", 23.0, &[broken]).unwrap_err(),
        ShapeError::NoUsableFace
    );
    let retried = shape_latin_span(&system, "ffi", 23.0, &[broken, lato]).unwrap();
    assert_eq!(retried.clusters().len(), 1);
    assert_eq!(retried.clusters()[0].font_id, lato);
    assert_eq!(retried.clusters()[0].bytes, 0..3);
}

#[test]
fn caps_unsupported_direction_and_explicit_degradation_preserve_legacy_contracts() {
    let mut system = CompositeTextSystem::new();
    let id = system.register_sfnt_face(Arc::from(FONTS[0].0), 0).unwrap();
    let spec = LayoutSpec {
        font_id: id,
        font_size_px: 23.0,
        ..LayoutSpec::default()
    };
    let before: Vec<_> = [None, Some(20.0), Some(90.0)]
        .into_iter()
        .map(|w| system.layout(SOURCE, &spec, w))
        .collect();
    let revision = system.font_registry_revision();
    for source in [
        "aאבz",
        "a\nb",
        "a\tb",
        "a\u{200d}b",
        "a\u{202e}b",
        "\u{301}e",
        " \u{301}",
        "a\u{34f}",
        "a\u{ad}b",
        "🦀",
    ] {
        assert_eq!(
            shape_latin_span(&system, source, 23.0, &[id]).unwrap_err(),
            ShapeError::UnsupportedSource
        );
    }
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, 4097.0] {
        assert_eq!(
            shape_latin_span(&system, "fi", size, &[id]).unwrap_err(),
            ShapeError::Size
        );
    }
    assert_eq!(
        shape_latin_span(&system, &"a".repeat(MAX_SOURCE_BYTES + 1), 23.0, &[id]).unwrap_err(),
        ShapeError::Limit
    );
    assert_eq!(
        shape_latin_span(&system, "fi", 23.0, &[id; MAX_CANDIDATES + 1]).unwrap_err(),
        ShapeError::Limit
    );
    for candidates in [&[][..], &[FontId::BITMAP][..]] {
        assert_eq!(
            shape_latin_span(&system, "fi", 23.0, candidates).unwrap_err(),
            ShapeError::NoUsableFace
        );
    }
    assert!(shape_latin_span(&system, "", 23.0, &[])
        .unwrap()
        .clusters()
        .is_empty());
    let spaces = shape_latin_span(&system, &" ".repeat(MAX_SOURCE_BYTES), 23.0, &[id]).unwrap();
    assert_eq!(spaces.clusters().len(), MAX_SOURCE_BYTES);
    assert!(shape_latin_span(&system, SOURCE, 23.0, &[id]).is_ok());
    assert_eq!(system.font_registry_revision(), revision);
    let engine = TextEngine::new(Arc::new(system));
    let prepared = engine.prepare(SOURCE, spec);
    for (width, expected) in [None, Some(20.0), Some(90.0)].into_iter().zip(before) {
        assert_eq!(prepared.layout(width).runs, expected);
    }
    // Explicit, whole-input degradation remains available after rejection.
    let bitmap = engine.system().layout("aאבz", &LayoutSpec::default(), None);
    assert!(bitmap.iter().all(|r| r.font_id == FontId::BITMAP));
    assert_eq!(bitmap.iter().map(|r| r.glyphs.len()).sum::<usize>(), 4);
}

#[test]
fn font_byte_cap_and_collection_index_bind_to_the_registered_face() {
    let mut system = CompositeTextSystem::new();
    let mut padded = FONTS[0].0.to_vec();
    padded.resize(MAX_FONT_BYTES + 1, 0);
    let oversized = system.register_sfnt_face(padded.into(), 0).unwrap();
    assert_eq!(
        shape_latin_span(&system, "fi", 23.0, &[oversized]).unwrap_err(),
        ShapeError::NoUsableFace
    );

    // Two SFNT directories in a TTC. Their table offsets become absolute in
    // the collection. A face-index bug would shape with Abel instead of Lato.
    let fonts: &[&[u8]] = &[include_bytes!("fixtures/abel/Abel-Regular.ttf"), FONTS[0].0];
    let mut collection = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\0\0\0\0\0".to_vec();
    for (index, font) in fonts.iter().enumerate() {
        while !collection.len().is_multiple_of(4) {
            collection.push(0);
        }
        let start = collection.len();
        collection[12 + index * 4..16 + index * 4].copy_from_slice(&(start as u32).to_be_bytes());
        collection.extend_from_slice(font);
        let count = u16::from_be_bytes(font[4..6].try_into().unwrap()) as usize;
        for i in 0..count {
            let record = 12 + i * 16 + 8;
            let offset = u32::from_be_bytes(font[record..record + 4].try_into().unwrap());
            collection[start + record..start + record + 4]
                .copy_from_slice(&(offset + start as u32).to_be_bytes());
        }
    }
    let id = system.register_sfnt_face(collection.into(), 1).unwrap();
    let line = shape_latin_span(&system, SOURCE, 23.0, &[id]).unwrap();
    assert!(line.clusters().iter().all(|c| c.font_id == id));
    assert_eq!(line.clusters()[1].glyphs[0].glyph_id, 76);
    assert_eq!(line.clusters()[9].glyphs.len(), 2);
}
