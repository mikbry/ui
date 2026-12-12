//! GPOS parity using the checked-in Lato Regular font and ttf-parser's reader.

use std::sync::Arc;

use mikui_text::{CompositeTextSystem, LayoutSpec, SfntFace, TextRenderClass, TextSystem};
use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
use ttf_parser::{GlyphId, Tag};

const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");

fn kern_lookups<'a>(font: &ttf_parser::Face<'a>) -> Vec<Vec<PairAdjustment<'a>>> {
    let gpos = font.tables().gpos.unwrap();
    let latin = gpos.scripts.find(Tag::from_bytes(b"latn")).unwrap();
    let language = latin.default_language.unwrap();
    let feature = language
        .feature_indices
        .into_iter()
        .filter_map(|index| gpos.features.get(index))
        .find(|feature| feature.tag == Tag::from_bytes(b"kern"))
        .unwrap();
    let mut indices: Vec<_> = feature.lookup_indices.into_iter().collect();
    indices.sort_unstable();
    indices.dedup();
    indices
        .into_iter()
        .map(|index| {
            gpos.lookups
                .get(index)
                .unwrap()
                .subtables
                .into_iter::<PositioningSubtable<'_>>()
                .map(|subtable| match subtable {
                    PositioningSubtable::Pair(pair) => pair,
                    _ => panic!("expected PairPos in Lato's kern feature"),
                })
                .collect()
        })
        .collect()
}

fn oracle_pair(pair: &PairAdjustment<'_>, left: GlyphId, right: GlyphId) -> Option<i16> {
    let (first, _) = match pair {
        PairAdjustment::Format1 { coverage, sets } => sets.get(coverage.get(left)?)?.get(right)?,
        PairAdjustment::Format2 {
            coverage,
            classes,
            matrix,
        } => {
            coverage.get(left)?;
            matrix.get((classes.0.get(left), classes.1.get(right)))?
        }
    };
    Some(first.x_advance)
}

fn oracle_kerning(lookups: &[Vec<PairAdjustment<'_>>], left: GlyphId, right: GlyphId) -> i16 {
    lookups
        .iter()
        .filter_map(|lookup| lookup.iter().find_map(|sub| oracle_pair(sub, left, right)))
        .sum()
}

fn read_u16(bytes: &[u8]) -> u16 {
    u16::from_be_bytes(bytes[..2].try_into().unwrap())
}

fn read_u32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// Add a valid version-0 format-0 kern table to the real GPOS fixture.
fn lato_with_kern(pairs: [(u16, u16, i16); 2]) -> Vec<u8> {
    // Two pairs: subtable length 26, horizontal coverage, searchRange 12.
    let mut kern: Vec<u8> = [0u16, 1, 0, 26, 1, 2, 12, 1, 0]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    assert!(pairs[0] < pairs[1]);
    for (left, right, value) in pairs {
        kern.extend_from_slice(&left.to_be_bytes());
        kern.extend_from_slice(&right.to_be_bytes());
        kern.extend_from_slice(&value.to_be_bytes());
    }

    let count = read_u16(&LATO[4..]);
    let directory_end = 12 + count as usize * 16;
    let mut entries: Vec<[u8; 16]> = LATO[12..directory_end]
        .chunks_exact(16)
        .map(|record| {
            let mut record: [u8; 16] = record.try_into().unwrap();
            let offset = read_u32(&record[8..]) + 16;
            record[8..12].copy_from_slice(&offset.to_be_bytes());
            record
        })
        .collect();
    let kern_offset = (LATO.len() + 16).next_multiple_of(4);
    let mut record = [0; 16];
    record[..4].copy_from_slice(b"kern");
    record[4..8].copy_from_slice(&checksum(&kern).to_be_bytes());
    record[8..12].copy_from_slice(&(kern_offset as u32).to_be_bytes());
    record[12..16].copy_from_slice(&(kern.len() as u32).to_be_bytes());
    entries.push(record);
    entries.sort_unstable_by_key(|r| <[u8; 4]>::try_from(&r[..4]).unwrap());

    let count = count + 1;
    let selector = count.ilog2() as u16;
    let search_range = (1 << selector) * 16;
    let mut bytes = LATO[..4].to_vec();
    for field in [count, search_range, selector, count * 16 - search_range] {
        bytes.extend_from_slice(&field.to_be_bytes());
    }
    let head = entries.iter().find(|r| &r[..4] == b"head").unwrap();
    let adjustment = read_u32(&head[8..]) as usize + 8;
    bytes.extend(entries.into_iter().flatten());
    bytes.extend_from_slice(&LATO[directory_end..]);
    bytes.resize(kern_offset, 0);
    bytes.extend_from_slice(&kern);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes[adjustment..adjustment + 4].fill(0);
    let correction = 0xb1b0_afbau32.wrapping_sub(checksum(&bytes));
    bytes[adjustment..adjustment + 4].copy_from_slice(&correction.to_be_bytes());
    bytes
}

#[test]
fn gpos_matches_oracle_for_lato_with_and_without_legacy_kern() {
    let original = ttf_parser::Face::parse(LATO, 0).unwrap();
    assert!(original
        .raw_face()
        .table(Tag::from_bytes(b"kern"))
        .is_none());
    let a = original.glyph_index('A').unwrap();
    let v = original.glyph_index('V').unwrap();
    let missing = GlyphId(0);
    let both = lato_with_kern([(0, 0, -777), (a.0, v.0, -888)]);

    for (bytes, has_legacy) in [(LATO, false), (both.as_slice(), true)] {
        let font = ttf_parser::Face::parse(bytes, 0).unwrap();
        let ours = SfntFace::parse(Arc::from(bytes), 0).unwrap();
        let lookups = kern_lookups(&font);
        let av = oracle_kerning(&lookups, a, v);
        assert!(av < 0);
        assert_eq!(oracle_kerning(&lookups, missing, missing), 0);
        if has_legacy {
            let legacy = font
                .tables()
                .kern
                .unwrap()
                .subtables
                .into_iter()
                .next()
                .unwrap();
            assert_eq!(legacy.glyphs_kerning(a, v), Some(-888));
            assert_eq!(legacy.glyphs_kerning(missing, missing), Some(-777));
        }
        assert_eq!(ours.kerning(a.0, v.0), av);
        assert_eq!(ours.kerning(missing.0, missing.0), 0);

        let ascii: Vec<_> = (' '..='~')
            .map(|ch| font.glyph_index(ch).unwrap())
            .collect();
        let mut exercised_formats = [false; 2];
        for &left in &ascii {
            for &right in &ascii {
                for sub in lookups.iter().flatten() {
                    if oracle_pair(sub, left, right).is_some_and(|value| value != 0) {
                        let index = usize::from(matches!(sub, PairAdjustment::Format2 { .. }));
                        exercised_formats[index] = true;
                    }
                }
                assert_eq!(
                    ours.kerning(left.0, right.0),
                    oracle_kerning(&lookups, left, right),
                    "Lato pair ({left:?}, {right:?})",
                );
            }
        }
        assert_eq!(exercised_formats, [true, true]);
    }
}

#[test]
fn input_width_includes_gpos_kerning() {
    const INPUT: &str = "disabled@example.com";
    const SIZE: f32 = 14.0;
    let mut sys = CompositeTextSystem::new();
    let font_id = sys.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let spec = LayoutSpec {
        font_id,
        font_size_px: SIZE,
        ..Default::default()
    };
    let runs = sys.layout(INPUT, &spec, None);
    assert_eq!(runs.len(), 1);
    let glyphs = &runs[0].glyphs;
    assert_eq!(glyphs.len(), INPUT.chars().count());

    let font = ttf_parser::Face::parse(LATO, 0).unwrap();
    let lookups = kern_lookups(&font);
    let gids: Vec<_> = INPUT
        .chars()
        .map(|ch| font.glyph_index(ch).unwrap())
        .collect();
    let advances: i32 = gids
        .iter()
        .map(|&gid| i32::from(font.glyph_hor_advance(gid).unwrap()))
        .sum();
    let kern: i32 = gids
        .windows(2)
        .map(|p| i32::from(oracle_kerning(&lookups, p[0], p[1])))
        .sum();
    assert!(kern < 0);
    let expected_width = (advances + kern) as f32 * SIZE / f32::from(font.units_per_em());
    let last = glyphs.last().unwrap();
    assert!((last.x_px + last.x_advance_px - expected_width).abs() < 0.01);
}

#[test]
fn gpos_kerning_stops_at_bitmap_fallback() {
    let mut sys = CompositeTextSystem::new();
    let font_id = sys.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let font = ttf_parser::Face::parse(LATO, 0).unwrap();
    let spec = LayoutSpec {
        font_id,
        font_size_px: f32::from(font.units_per_em()),
        ..Default::default()
    };
    let a = font.glyph_index('A').unwrap();
    let v = font.glyph_index('V').unwrap();
    let a_advance = f32::from(font.glyph_hor_advance(a).unwrap());
    let kern = f32::from(oracle_kerning(&kern_lookups(&font), a, v));
    assert_ne!(kern, 0.0);

    let adjacent = sys.layout("AV", &spec, None);
    assert_eq!(adjacent.len(), 1);
    assert_eq!(adjacent[0].glyphs[0].x_advance_px, a_advance + kern);
    assert_eq!(adjacent[0].glyphs[1].x_px, a_advance + kern);

    let split = sys.layout("A\u{10ffff}V", &spec, None);
    assert_eq!(split.len(), 3);
    assert_eq!(split[1].render_class, TextRenderClass::Bitmap);
    assert_eq!(split[0].glyphs[0].x_advance_px, a_advance);
    assert_eq!(split[1].origin_x_px, a_advance);
    assert_eq!(
        split[2].origin_x_px,
        a_advance + split[1].glyphs[0].x_advance_px
    );
}
