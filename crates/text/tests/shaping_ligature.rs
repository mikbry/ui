//! Font-derived lookup parity, not a full shaping-engine or visual oracle.
use std::sync::Arc;

use mikui_text::shaping::ligature::{LigatureError, LigatureLookup};
use mikui_text::shaping::{ClusterGlyph, ClusterLine, Direction, SourceCluster};
use mikui_text::{FontId, SfntFace, TextRenderClass};
use ttf_parser::gsub::SubstitutionSubtable;
use ttf_parser::{GlyphId, Tag};

const FONTS: &[&[u8]] = &[
    include_bytes!("fixtures/lato/Lato-Regular.ttf"),
    include_bytes!("fixtures/lato/Lato-Medium.ttf"),
    include_bytes!("fixtures/lato/Lato-Bold.ttf"),
    include_bytes!("fixtures/lato/Lato-Italic.ttf"),
];
const SIZE: f32 = 23.0;
const FONT: FontId = FontId::BITMAP; // Opaque test identity, not a registered provider.
const LANE: TextRenderClass = TextRenderClass::Outline;

fn word(data: &[u8], offset: usize) -> usize {
    usize::from(u16::from_be_bytes(
        data[offset..offset + 2].try_into().unwrap(),
    ))
}

fn lookup_bytes(gsub: &[u8], index: u16) -> &[u8] {
    let list = &gsub[word(gsub, 8)..];
    &list[word(list, 2 + usize::from(index) * 2)..]
}

fn input(face: &SfntFace, source: &str) -> ClusterLine {
    let clusters: Vec<_> = source
        .char_indices()
        .map(|(start, ch)| {
            let glyph = face.glyph_index(ch).unwrap();
            SourceCluster {
                bytes: start..start + ch.len_utf8(),
                direction: Direction::Ltr,
                font_id: FONT,
                render_class: LANE,
                glyphs: vec![ClusterGlyph {
                    glyph_id: u32::from(glyph),
                    advance_px: f32::from(face.advance_width(glyph))
                        * (SIZE / f32::from(face.units_per_em())),
                    offset_x_px: 0.0,
                    offset_y_px: 0.0,
                }],
            }
        })
        .collect();
    let order = (0..clusters.len()).collect();
    ClusterLine::new(source.into(), clusters, order).unwrap()
}

#[test]
fn lato_latin_liga_matches_independent_reader_and_face_metrics() {
    for &bytes in FONTS {
        let face = SfntFace::parse(Arc::from(bytes), 0).unwrap();
        let oracle = ttf_parser::Face::parse(bytes, 0).unwrap();
        let gsub = oracle.tables().gsub.unwrap();
        let lang = gsub
            .scripts
            .find(Tag::from_bytes(b"latn"))
            .unwrap()
            .default_language
            .unwrap();
        let feature = lang
            .feature_indices
            .into_iter()
            .filter_map(|i| gsub.features.get(i))
            .find(|f| f.tag == Tag::from_bytes(b"liga"))
            .unwrap();
        let raw = oracle.raw_face().table(Tag::from_bytes(b"GSUB")).unwrap();
        let mut substitutions = 0;
        for index in feature.lookup_indices {
            let lookup = gsub.lookups.get(index).unwrap();
            assert!(matches!(word(lookup_bytes(raw, index), 0), 4 | 7));
            assert_eq!(lookup.flags.0, 0);
            let operation =
                LigatureLookup::parse(lookup_bytes(raw, index), &face, FONT, LANE).unwrap();
            for source in [
                "fi",
                "fl",
                "ff",
                "ffi",
                "ffl",
                "éffi fi fl",
                " f i ",
                "office",
                "",
            ] {
                let original = input(&face, source);
                let result = operation.apply(&original, SIZE).unwrap();
                let mut expected = Vec::new();
                let mut pos = 0;
                while pos < original.clusters().len() {
                    let glyphs: Vec<_> = original.clusters()[pos..]
                        .iter()
                        .map(|c| GlyphId(c.glyphs[0].glyph_id as u16))
                        .collect();
                    let mut matched = None;
                    for sub in lookup.subtables.into_iter::<SubstitutionSubtable<'_>>() {
                        let SubstitutionSubtable::Ligature(sub) = sub else {
                            panic!("expected type 4");
                        };
                        if let Some(set) = sub
                            .coverage
                            .get(glyphs[0])
                            .and_then(|i| sub.ligature_sets.get(i))
                        {
                            for lig in set {
                                let components: Vec<_> = lig.components.into_iter().collect();
                                if glyphs[1..].starts_with(&components) {
                                    matched = Some((lig.glyph.0, components.len() + 1));
                                    break;
                                }
                            }
                        }
                        if matched.is_some() {
                            break;
                        }
                    }
                    let (glyph, count) = matched.unwrap_or((glyphs[0].0, 1));
                    substitutions += usize::from(count > 1);
                    expected.push((
                        glyph,
                        original.clusters()[pos].bytes.start
                            ..original.clusters()[pos + count - 1].bytes.end,
                    ));
                    pos += count;
                }
                assert_eq!(result.source(), source);
                assert_eq!(result.clusters().len(), expected.len());
                let placed = result.place();
                let mut width = 0.0;
                for (i, (cluster, (glyph, range))) in
                    result.clusters().iter().zip(expected).enumerate()
                {
                    assert_eq!(cluster.bytes, range);
                    assert_eq!(cluster.font_id, FONT);
                    assert_eq!(cluster.render_class, LANE);
                    assert_eq!(cluster.glyphs[0].glyph_id, u32::from(glyph));
                    let advance = f32::from(oracle.glyph_hor_advance(GlyphId(glyph)).unwrap())
                        * (SIZE / f32::from(oracle.units_per_em()));
                    assert_eq!(cluster.glyphs[0].advance_px, advance);
                    assert_eq!(placed[i].glyphs, vec![(u32::from(glyph), width, 0.0)]);
                    assert_eq!(placed[i].source_start_x_px, width);
                    width += advance;
                    assert_eq!(placed[i].source_end_x_px, width);
                }
                assert_eq!(placed.last().map_or(0.0, |p| p.right_px), width);
            }
        }
        assert!(
            substitutions >= 6,
            "real font must exercise ligatures: {substitutions}"
        );
    }
}

// Small full Lookup table: one first glyph (f), two ordered alternatives:
// fi -> f, fii -> b. Font order wins; replacements must not be revisited.
fn fixture(face: &SfntFace, reverse: bool, coverage2: bool) -> Vec<u8> {
    let f = face.glyph_index('f').unwrap();
    let i = face.glyph_index('i').unwrap();
    let b = face.glyph_index('b').unwrap();
    let mut words = vec![4, 0, 1, 8, 1, 8, 1, if coverage2 { 18 } else { 14 }];
    if coverage2 {
        words.extend([2, 1, f, f, 0]);
    } else {
        words.extend([1, 1, f]);
    }
    words.extend([
        2,
        if reverse { 12 } else { 6 },
        if reverse { 6 } else { 12 },
        f,
        2,
        i,
        b,
        3,
        i,
        i,
    ]);
    words.into_iter().flat_map(u16::to_be_bytes).collect()
}

#[test]
fn ordered_matching_source_merges_barriers_and_rejections() {
    let face = SfntFace::parse(Arc::from(FONTS[0]), 0).unwrap();
    for coverage2 in [false, true] {
        let bytes = fixture(&face, false, coverage2);
        let lookup = LigatureLookup::parse(&bytes, &face, FONT, LANE).unwrap();
        let line = input(&face, "fifi");

        let result = lookup.apply(&line, SIZE).unwrap();
        assert_eq!(
            result
                .clusters()
                .iter()
                .map(|c| c.bytes.clone())
                .collect::<Vec<_>>(),
            vec![0..2, 2..4]
        );
        assert_eq!(
            lookup
                .apply(&input(&face, "fii"), SIZE)
                .unwrap()
                .clusters()
                .len(),
            2
        );
        let preferred_long =
            LigatureLookup::parse(&fixture(&face, true, coverage2), &face, FONT, LANE).unwrap();
        assert_eq!(
            preferred_long
                .apply(&input(&face, "fii"), SIZE)
                .unwrap()
                .clusters()
                .len(),
            1
        );
        for end in 0..bytes.len() {
            assert!(LigatureLookup::parse(&bytes[..end], &face, FONT, LANE).is_err());
        }
        for size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                lookup.apply(&line, size).unwrap_err(),
                LigatureError::Metrics
            );
        }
        let mut clusters = line.clusters().to_vec();
        clusters[1].glyphs.clear();
        let barrier = ClusterLine::new("fifi".into(), clusters, vec![0, 1, 2, 3]).unwrap();
        assert_eq!(
            lookup.apply(&barrier, SIZE).unwrap().clusters()[1]
                .glyphs
                .len(),
            0
        );
        for mutation in 0..5 {
            let mut clusters = line.clusters().to_vec();
            match mutation {
                0 => clusters[1].font_id = mikui_text::FontIdAllocator::new().allocate().unwrap(),
                1 => clusters[1].direction = Direction::Rtl,
                2 => clusters[1].glyphs[0].offset_x_px = 1.0,
                3 => {
                    let glyph = clusters[0].glyphs[0];
                    clusters[1].glyphs.push(glyph);
                }
                _ => clusters[1].render_class = TextRenderClass::Bitmap,
            }
            let invalid = ClusterLine::new("fifi".into(), clusters, vec![0, 1, 2, 3]).unwrap();
            assert_eq!(
                lookup.apply(&invalid, SIZE).unwrap_err(),
                LigatureError::UnsupportedInput
            );
        }
        let reordered =
            ClusterLine::new("fifi".into(), line.clusters().to_vec(), vec![3, 2, 1, 0]).unwrap();
        assert_eq!(
            lookup.apply(&reordered, SIZE).unwrap_err(),
            LigatureError::UnsupportedInput
        );
        assert_eq!(line.clusters().len(), 4);
        let mut flagged = bytes.clone();
        flagged[3] = 8;
        assert_eq!(
            LigatureLookup::parse(&flagged, &face, FONT, LANE).unwrap_err(),
            LigatureError::UnsupportedLookup
        );
    }
}

#[test]
fn malformed_offsets_counts_glyphs_and_extensions_fail_explicitly() {
    let face = SfntFace::parse(Arc::from(FONTS[0]), 0).unwrap();
    let bytes = fixture(&face, false, false);
    for (offset, value) in [
        (6, 0),
        (10, 0),
        (14, 0),
        (24, 0),
        (28, u16::MAX),
        (30, 0),
        (30, 1),
        (32, u16::MAX),
        (20, u16::MAX),
        (12, 2),
    ] {
        let mut bad = bytes.clone();
        bad[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
        assert!(
            LigatureLookup::parse(&bad, &face, FONT, LANE).is_err(),
            "offset {offset}"
        );
    }
    let mut extension: Vec<_> = [7u16, 0, 1, 8, 1, 4, 0, 8]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    extension.extend_from_slice(&bytes[8..]);
    let lookup = LigatureLookup::parse(&extension, &face, FONT, LANE).unwrap();
    assert_eq!(
        lookup
            .apply(&input(&face, "fi"), SIZE)
            .unwrap()
            .clusters()
            .len(),
        1
    );
    for (offset, value) in [(10, 7u16), (12, u16::MAX), (14, 0)] {
        let mut bad = extension.clone();
        bad[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
        assert!(LigatureLookup::parse(&bad, &face, FONT, LANE).is_err());
    }
    // Two subtables in one lookup: both match fii, so the first wins.
    let long = fixture(&face, true, false);
    let mut two: Vec<_> = [4u16, 0, 2, 10, (10 + bytes.len() - 8) as u16]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    two.extend_from_slice(&bytes[8..]);
    two.extend_from_slice(&long[8..]);
    let lookup = LigatureLookup::parse(&two, &face, FONT, LANE).unwrap();
    assert_eq!(
        lookup
            .apply(&input(&face, "fii"), SIZE)
            .unwrap()
            .clusters()
            .len(),
        2
    );
    // Repeated aliases must exhaust the decoding budget, rather than expand
    // one small subtable into an arbitrarily large rules allocation.
    let count = 100u16;
    let offset = 6 + count * 2;
    let mut aliases: Vec<_> = [4, 0, count]
        .into_iter()
        .chain(std::iter::repeat_n(offset, usize::from(count)))
        .flat_map(u16::to_be_bytes)
        .collect();
    aliases.extend_from_slice(&bytes[8..]);
    assert_eq!(
        LigatureLookup::parse(&aliases, &face, FONT, LANE).unwrap_err(),
        LigatureError::Malformed
    );
}
