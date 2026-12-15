//! Static CFF outlines compared with ttf-parser's independent Type 2 decoder.

use std::sync::Arc;

use mikui_text::{
    CompositeTextSystem, FontQuery, LayoutSpec, OutlineBounds, OutlineCommand, SfntError, SfntFace,
    TextRenderClass, TextSystem,
};
use ttf_parser::{GlyphId, OutlineBuilder};

const SERIF: &[u8] = include_bytes!("fixtures/cff/MikuiSerifFixture-BoldItalic.otf");
const CID: &[u8] = include_bytes!("fixtures/cff/MikuiCIDFixture-Regular.otf");

type Point = [f32; 2];

#[derive(Debug)]
enum Segment {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Default)]
struct Oracle(Vec<Segment>);

impl OutlineBuilder for Oracle {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Segment::Move([x, y]));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Segment::Line([x, y]));
    }

    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        panic!("CFF oracle should emit cubics");
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.push(Segment::Cubic([x1, y1], [x2, y2], [x, y]));
    }

    fn close(&mut self) {
        self.0.push(Segment::Close);
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(a: Point, b: Point, t: f32) -> Point {
    std::array::from_fn(|i| a[i] + t * (b[i] - a[i]))
}

fn quadratic([p0, p1, p2]: [Point; 3], t: f32) -> Point {
    lerp(lerp(p0, p1, t), lerp(p1, p2, t), t)
}

fn cubic([p0, p1, p2, p3]: [Point; 4], t: f32) -> Point {
    lerp(quadratic([p0, p1, p2], t), quadratic([p1, p2, p3], t), t)
}

// The fixtures use a 1000-unit em. Allow a small margin around the 0.1-unit
// approximation target for intermediate floating-point rounding.
const FIXTURE_TOLERANCE: f32 = 0.11;
const ANCHOR_TOLERANCE: f32 = 0.002;

fn assert_geometry(expected: &[Segment], actual: &[OutlineCommand], tolerance: f32) -> usize {
    let mut actual = actual.iter().copied().peekable();
    let mut current = [0.0, 0.0];
    let mut start = current;
    let mut curves = 0;
    for segment in expected {
        match *segment {
            Segment::Move(point) => {
                let Some(OutlineCommand::MoveTo { x, y }) = actual.next() else {
                    panic!("expected MoveTo for {segment:?}");
                };
                assert!(
                    distance(point, [x, y]) < ANCHOR_TOLERANCE,
                    "expected move to {point:?}, got {:?}",
                    [x, y]
                );
                start = point;
                current = point;
            }
            Segment::Line(point) => {
                // The final straight edge back to the start is the Close.
                if point != start || actual.peek() != Some(&OutlineCommand::Close) {
                    let Some(OutlineCommand::LineTo { x, y }) = actual.next() else {
                        panic!("expected LineTo for {segment:?}");
                    };
                    assert!(distance(point, [x, y]) < ANCHOR_TOLERANCE);
                }
                current = point;
            }
            Segment::Cubic(first, second, end) => {
                let curve = [current, first, second, end];
                let mut pieces = Vec::new();
                loop {
                    let Some(OutlineCommand::QuadTo { cx, cy, x, y }) = actual.next() else {
                        panic!("expected a quadratic segment for {segment:?}");
                    };
                    let point = [x, y];
                    pieces.push([current, [cx, cy], point]);
                    current = point;
                    if distance(point, end) < ANCHOR_TOLERANCE {
                        break;
                    }
                }
                for (i, &piece) in pieces.iter().enumerate() {
                    for sample in 0..=8 {
                        let t = sample as f32 / 8.0;
                        let expected = cubic(curve, (i as f32 + t) / pieces.len() as f32);
                        assert!(distance(quadratic(piece, t), expected) <= tolerance);
                    }
                }
                current = end;
                curves += 1;
            }
            Segment::Close => {
                if let Some(OutlineCommand::LineTo { x, y }) = actual.peek().copied() {
                    assert!(distance(start, [x, y]) < ANCHOR_TOLERANCE);
                    actual.next();
                }
                assert_eq!(actual.next(), Some(OutlineCommand::Close));
            }
        }
    }
    assert_eq!(actual.next(), None);
    curves
}

#[test]
fn cff_outlines_match_oracle_for_name_and_cid_keyed_fonts() {
    for (bytes, chars) in [(SERIF, " AVOgQé"), (CID, " O日本字𠀋🄋")] {
        let face = SfntFace::parse(Arc::from(bytes), 0).unwrap();
        let oracle = ttf_parser::Face::parse(bytes, 0).unwrap();
        assert_eq!(face.metrics().units_per_em, oracle.units_per_em());
        for ch in chars.chars() {
            assert_eq!(face.glyph_index(ch).map(GlyphId), oracle.glyph_index(ch));
            assert!(face.glyph_index(ch).is_some(), "{ch}");
        }
        assert_eq!(face.glyph_index('✨'), None);
        assert_eq!(
            face.glyph_outline(oracle.number_of_glyphs()),
            Err(SfntError::GlyphOutOfRange(oracle.number_of_glyphs()))
        );
        let mut curves = 0;
        // Include unmapped glyphs as well as characters reachable through cmap.
        for id in 0..oracle.number_of_glyphs() {
            let mut pen = Oracle::default();
            oracle.outline_glyph(GlyphId(id), &mut pen);
            let outline = face.glyph_outline(id).unwrap();
            assert_eq!(
                face.advance_width(id),
                oracle.glyph_hor_advance(GlyphId(id)).unwrap()
            );
            curves += assert_geometry(&pen.0, &outline.commands, FIXTURE_TOLERANCE);
        }
        assert!(curves > 0);
        let space = face.glyph_outline(face.glyph_index(' ').unwrap()).unwrap();
        assert!(space.commands.is_empty());
        assert_eq!(space.ink_bounds, OutlineBounds::default());
    }
}

#[test]
fn cid_glyph_without_a_subfont_mapping_is_malformed() {
    let mut bytes = CID.to_vec();
    // Replace the fixture's format 0 FDSelect with a format 3 table with
    // zero ranges and a sentinel at the end of the glyph array.
    let fd_select = &mut bytes[0x0d15..0x0d1a];
    assert_eq!(fd_select, &[0, 1, 3, 3, 0]);
    fd_select.copy_from_slice(&[3, 0, 0, 0, 11]);

    let face = SfntFace::parse(Arc::from(bytes), 0).unwrap();
    let gid = face.glyph_index('𠀋').unwrap();
    assert_eq!(
        face.glyph_outline(gid),
        Err(SfntError::Malformed("CFF FDSelect"))
    );
}

#[test]
fn cid_fd_select_cannot_read_the_adjacent_charstrings_index() {
    let mut bytes = CID.to_vec();
    let face = SfntFace::parse(Arc::from(CID), 0).unwrap();
    assert!(face.glyph_outline(10).is_ok());

    // The fixture's format 0 FDSelect ends exactly where the 11-entry
    // CharStrings INDEX begins. Advance its start by one byte and move the
    // format byte with it, leaving room for only 10 of the 11 selectors.
    let offset = &mut bytes[0x0bd1..0x0bd5];
    assert_eq!(offset, &[0xf8, 0x2d, 12, 37]);
    offset[1] += 1;
    assert_eq!(&bytes[0x0d15..0x0d18], &[0, 1, 3]);
    bytes[0x0d16] = 0;
    // The high byte of the CharStrings count would pass as subfont 0.
    assert_eq!(&bytes[0x0d21..0x0d23], &[0, 11]);

    let face = SfntFace::parse(Arc::from(bytes), 0).unwrap();
    assert_eq!(
        face.glyph_outline(10),
        Err(SfntError::Malformed("CFF FDSelect"))
    );
}

#[test]
fn cff_fractional_coordinates_match_oracle_across_em_sizes() {
    let fixtures: [(u16, &[u8]); 3] = [
        (100, include_bytes!("fixtures/cff/MikuiFractional-100.otf")),
        (
            1000,
            include_bytes!("fixtures/cff/MikuiFractional-1000.otf"),
        ),
        (
            10000,
            include_bytes!("fixtures/cff/MikuiFractional-10000.otf"),
        ),
    ];
    for (units_per_em, bytes) in fixtures {
        let face = SfntFace::parse(Arc::from(bytes), 0).unwrap();
        let oracle = ttf_parser::Face::parse(bytes, 0).unwrap();
        assert_eq!(oracle.units_per_em(), units_per_em);
        let id = oracle.glyph_index('A').unwrap();
        assert_eq!(face.glyph_index('A').map(GlyphId), Some(id));
        let mut pen = Oracle::default();
        oracle.outline_glyph(id, &mut pen).unwrap();
        let outline = face.glyph_outline(id.0).unwrap();
        assert_eq!(outline.units_per_em, units_per_em);
        assert_eq!(
            outline.commands.first(),
            Some(&OutlineCommand::MoveTo { x: 0.5, y: -0.75 })
        );
        assert_eq!(
            assert_geometry(&pen.0, &outline.commands, f32::from(units_per_em) * 0.0001),
            1
        );
    }
}

#[test]
fn cff_registration_resolves_bold_italic_and_applies_gpos() {
    let mut text = CompositeTextSystem::new();
    let id = text.register_sfnt_face(Arc::from(SERIF), 0).unwrap();
    let face = text.sfnt_face(id).unwrap();
    assert_eq!(face.family_name(), Some("Mikui Serif Fixture"));
    assert_eq!(face.weight_class(), 700);
    assert!(face.is_italic());
    assert_eq!(
        text.resolve_font(&FontQuery {
            family: Some("Mikui Serif Fixture".into()),
            weight: 700,
            italic: true,
            ..FontQuery::default()
        }),
        Some(id)
    );
    let a = face.glyph_index('A').unwrap();
    let v = face.glyph_index('V').unwrap();
    let kerning = face.kerning(a, v);
    assert!(kerning < 0);
    let runs = text.layout(
        "AV",
        &LayoutSpec {
            font_id: id,
            font_size_px: f32::from(face.metrics().units_per_em),
            ..LayoutSpec::default()
        },
        None,
    );
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(run.render_class, TextRenderClass::Slug);
    assert_eq!(run.font_id, id);
    assert_eq!(run.glyphs.len(), 2);
    assert_eq!(
        run.glyphs[1].x_px - run.glyphs[0].x_px,
        f32::from(face.advance_width(a)) + f32::from(kerning)
    );
}

/// Decode every glyph of a possibly corrupt font. Any outcome except a panic,
/// a hang or a non-finite coordinate is acceptable.
fn exercise(bytes: &[u8]) {
    let Ok(face) = SfntFace::parse(Arc::from(bytes), 0) else {
        return;
    };
    for ch in " AVOgQé日本字𠀋".chars() {
        let _ = face.glyph_index(ch);
    }
    for id in 0..face.num_glyphs().min(64) {
        let _ = face.advance_width(id);
        let Ok(outline) = face.glyph_outline(id) else {
            continue;
        };
        for command in &outline.commands {
            let coordinates: &[f32] = match command {
                OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => &[*x, *y],
                OutlineCommand::QuadTo { cx, cy, x, y } => &[*cx, *cy, *x, *y],
                _ => &[],
            };
            assert!(coordinates.iter().all(|c| c.is_finite()), "{command:?}");
        }
    }
}

#[test]
fn truncated_cff_fonts_fail_cleanly() {
    for bytes in [SERIF, CID] {
        for len in 0..bytes.len() {
            exercise(&bytes[..len]);
        }
    }
}

#[test]
fn corrupted_cff_fonts_fail_cleanly() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for bytes in [
        SERIF,
        CID,
        include_bytes!("fixtures/cff/MikuiFractional-1000.otf"),
    ] {
        for round in 0..2500 {
            let mut corrupt = bytes.to_vec();
            for _ in 0..1 + round % 3 {
                let at = next() as usize % corrupt.len();
                corrupt[at] = next() as u8;
            }
            exercise(&corrupt);
        }
    }
}

#[test]
fn collection_members_keep_their_own_cff_outlines() {
    // A `ttcf` header pointing at two copies of the same font: each face
    // index resolves its own table directory.
    let one = SERIF;
    let header = 12 + 2 * 4;
    let mut collection = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
    collection.extend((header as u32).to_be_bytes());
    collection.extend(((header + one.len()) as u32).to_be_bytes());
    for _ in 0..2 {
        // Table offsets inside each copy are relative to the file start, so
        // shift them to the copy's position.
        let base = collection.len() as u32;
        let mut copy = one.to_vec();
        let tables = u16::from_be_bytes([copy[4], copy[5]]) as usize;
        for table in 0..tables {
            let offset = 12 + table * 16 + 8;
            let shifted = u32::from_be_bytes(copy[offset..offset + 4].try_into().unwrap()) + base;
            copy[offset..offset + 4].copy_from_slice(&shifted.to_be_bytes());
        }
        collection.extend(copy);
    }
    let reference = SfntFace::parse(Arc::from(one), 0).unwrap();
    let a = reference.glyph_index('A').unwrap();
    for index in 0..2 {
        let face = SfntFace::parse(Arc::from(&collection[..]), index).unwrap();
        assert_eq!(face.glyph_index('A'), Some(a));
        assert_eq!(face.glyph_outline(a), reference.glyph_outline(a));
    }
    assert_eq!(
        SfntFace::parse(Arc::from(&collection[..]), 2).map(|_| ()),
        Err(SfntError::FaceIndexOutOfRange(2))
    );
}
