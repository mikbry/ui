//! Font-backed supplied attachment geometry, not a shaping-engine oracle.
//! Grouping and lookup selection are explicit fixture policy; advances are hmtx.
use std::{num::NonZeroUsize, sync::Arc};

use mikui_text::shaping::{ClusterGlyph, ClusterLine, Direction, SourceCluster};
use mikui_text::{
    normalize_bitmap_char, Affine2Fixed, CompositeTextSystem, FontId, LayoutRun, LayoutSpec,
    OutlineKey, SfntFace, TextEngine, TextRenderClass, TextSystem, VariationSettings,
};
use ttf_parser::{gpos::PositioningSubtable, GlyphId, Tag};

const SIZE: f32 = 23.0;
const SOURCE: &str = "🦀é e\u{301} é\u{301} ";
const FONTS: &[&[u8]] = &[
    include_bytes!("fixtures/lato/Lato-Regular.ttf"),
    include_bytes!("fixtures/lato/Lato-Medium.ttf"),
    include_bytes!("fixtures/lato/Lato-Bold.ttf"),
    include_bytes!("fixtures/lato/Lato-Italic.ttf"),
];
// Pinned GPOS lookup 4, MarkBasePos format 1, for e/é + U+0301.
// (e anchor x, é anchor x/y, mark anchor x/y); font units, y up.
const ANCHORS: &[(i16, i16, i16, i16, i16)] = &[
    (560, 528, 1512, -400, 1120),
    (561, 529, 1514, -400, 1120),
    (565, 534, 1519, -400, 1120),
    (583, 496, 1512, -336, 1120),
];

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
}

fn glyph(face: &SfntFace, ch: char) -> ClusterGlyph {
    let glyph_id = face.glyph_index(ch).unwrap();
    ClusterGlyph {
        glyph_id: u32::from(glyph_id),
        advance_px: f32::from(face.advance_width(glyph_id)) * SIZE / f32::from(face.units_per_em()),
        offset_x_px: 0.0,
        offset_y_px: 0.0,
    }
}

fn outline_key(font_id: FontId, glyph_id: u32) -> OutlineKey {
    OutlineKey {
        font_id,
        font_generation: 0,
        glyph_id,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
        transform: Affine2Fixed::IDENTITY,
    }
}

#[test]
fn font_backed_marks_keep_advance_geometry_and_original_ranges_at_every_run_cap() {
    for (&data, &(ex, ax, ay, mx, my)) in FONTS.iter().zip(ANCHORS) {
        let mut system = CompositeTextSystem::new();
        let font = system.register_sfnt_face(Arc::from(data), 0).unwrap();
        let revision = system.font_registry_revision();
        let spec = LayoutSpec {
            font_id: font,
            font_size_px: SIZE,
            ..LayoutSpec::default()
        };
        let runtime_before = system.layout(SOURCE, &spec, None);
        let face = system.sfnt_face(font).unwrap();
        let oracle = ttf_parser::Face::parse(data, 0).unwrap();
        let gpos = oracle.tables().gpos.unwrap();
        let lang = gpos
            .scripts
            .find(Tag::from_bytes(b"latn"))
            .unwrap()
            .default_language
            .unwrap();
        let feature = lang
            .feature_indices
            .into_iter()
            .filter_map(|i| gpos.features.get(i))
            .find(|f| f.tag == Tag::from_bytes(b"mark"))
            .unwrap();
        assert!(feature.lookup_indices.into_iter().any(|i| i == 4));
        let lookup = gpos.lookups.get(4).unwrap();
        assert_eq!(lookup.flags.0, 0);
        let subtables: Vec<_> = lookup
            .subtables
            .into_iter::<PositioningSubtable<'_>>()
            .collect();
        assert_eq!(subtables.len(), 1);
        let PositioningSubtable::MarkToBase(sub) = subtables[0] else {
            panic!("expected MarkBasePos")
        };
        let scale = SIZE / f32::from(face.units_per_em());
        assert_eq!(face.units_per_em(), oracle.units_per_em());
        let mut clusters = Vec::new();
        for (bytes, base, anchor) in [
            (0..4, '🦀', None),
            (4..6, 'é', None),
            (6..7, ' ', None),
            (7..10, 'e', Some((ex, 1120))),
            (10..11, ' ', None),
            (11..15, 'é', Some((ax, ay))),
            (15..16, ' ', None),
        ] {
            let (font_id, render_class, mut glyphs) = if base == '🦀' {
                assert!(face.glyph_index(base).is_none());
                let bitmap = system.layout(
                    "🦀",
                    &LayoutSpec {
                        font_size_px: SIZE,
                        ..LayoutSpec::default()
                    },
                    None,
                );
                let g = bitmap[0].glyphs[0];
                (
                    FontId::BITMAP,
                    TextRenderClass::Bitmap,
                    vec![ClusterGlyph {
                        glyph_id: g.glyph_id,
                        advance_px: g.x_advance_px,
                        offset_x_px: 0.0,
                        offset_y_px: 0.0,
                    }],
                )
            } else {
                (font, TextRenderClass::Slug, vec![glyph(face, base)])
            };
            if let Some((bx, by)) = anchor {
                let bg = GlyphId(glyphs[0].glyph_id as u16);
                let mut mark = glyph(face, '\u{301}');
                let mg = GlyphId(mark.glyph_id as u16);
                assert_eq!(oracle.glyph_index(base), Some(bg));
                assert_eq!(oracle.glyph_index('\u{301}'), Some(mg));
                let (class, ma) = sub.marks.get(sub.mark_coverage.get(mg).unwrap()).unwrap();
                let ba = sub
                    .anchors
                    .get(sub.base_coverage.get(bg).unwrap(), class)
                    .unwrap();
                assert_eq!((ba.x, ba.y, ma.x, ma.y), (bx, by, mx, my));
                assert!(ba.x_device.is_none() && ba.y_device.is_none());
                assert!(ma.x_device.is_none() && ma.y_device.is_none());
                near(
                    glyphs[0].advance_px,
                    f32::from(oracle.glyph_hor_advance(bg).unwrap()) * scale,
                );
                assert_eq!(oracle.glyph_hor_advance(mg), Some(0));
                assert_eq!(mark.advance_px, 0.0);
                // The mark's pen follows the base advance. Convert y-up font
                // anchors to the experimental contract's y-down offsets once.
                mark.offset_x_px = f32::from(bx - mx) * scale - glyphs[0].advance_px;
                mark.offset_y_px = -f32::from(by - my) * scale;
                glyphs.push(mark);
            }
            clusters.push(SourceCluster {
                bytes,
                direction: Direction::Ltr,
                font_id,
                render_class,
                glyphs,
            });
        }
        let line = ClusterLine::new(SOURCE.into(), clusters, (0..7).collect()).unwrap();
        let placed = line.place();
        let mut pen = 0.0;
        for (index, (cluster, p)) in line.clusters().iter().zip(&placed).enumerate() {
            near(p.left_px, pen);
            for (g, &(id, x, y)) in cluster.glyphs.iter().zip(&p.glyphs) {
                assert_eq!(id, g.glyph_id);
                near(x, pen + g.offset_x_px);
                near(y, g.offset_y_px);
                pen += g.advance_px;
                if cluster.font_id != FontId::BITMAP {
                    let outline = system.glyph_outline(&outline_key(font, id)).unwrap();
                    if &SOURCE[cluster.bytes.clone()] == " " {
                        assert!(outline.commands.is_empty());
                        assert!(g.advance_px > 0.0);
                    } else {
                        assert!(!outline.commands.is_empty());
                    }
                }
            }
            near(p.right_px, pen);
            assert_eq!(p.source_start_x_px, p.left_px);
            assert_eq!(p.source_end_x_px, p.right_px);
            if matches!(index, 3 | 5) {
                let (bx, by) = if index == 3 { (ex, 1120) } else { (ax, ay) };
                near(
                    p.glyphs[1].1 + f32::from(mx) * scale,
                    p.glyphs[0].1 + f32::from(bx) * scale,
                );
                near(
                    p.glyphs[1].2 - f32::from(my) * scale,
                    -f32::from(by) * scale,
                );
                near(p.right_px - p.left_px, cluster.glyphs[0].advance_px);
            }
        }
        assert!(placed[5].glyphs[1].2 < 0.0);
        assert_eq!(line.scalar_range(3), Some(3..5));
        assert_eq!(line.scalar_range(5), Some(6..8));
        for limit in 1..=8 {
            let mut byte_end = 0;
            let mut scalar_end = 0;
            for run in line.uniform_runs(NonZeroUsize::new(limit).unwrap()) {
                assert_eq!(run.bytes().start, byte_end);
                assert_eq!(run.scalar_range().start, scalar_end);
                assert_eq!(
                    run.source(),
                    SOURCE
                        .chars()
                        .skip(scalar_end)
                        .take(run.scalar_range().len())
                        .collect::<String>()
                );
                let range = run.cluster_range();
                assert_eq!(
                    run.scalar_range().start,
                    line.scalar_range(range.start).unwrap().start
                );
                assert_eq!(
                    run.scalar_range().end,
                    line.scalar_range(range.end - 1).unwrap().end
                );
                byte_end = run.bytes().end;
                scalar_end = run.scalar_range().end;
            }
            assert_eq!(byte_end, SOURCE.len());
            assert_eq!(scalar_end, SOURCE.chars().count());
            assert_eq!(line.place(), placed);
        }
        // Experimenting neither activates attachment nor changes scalar fallback.
        assert_eq!(system.layout(SOURCE, &spec, None), runtime_before);
        assert_eq!(system.font_registry_revision(), revision);
    }
}

fn right_edge(runs: &[LayoutRun]) -> f32 {
    runs.iter()
        .flat_map(|run| {
            run.glyphs
                .iter()
                .map(move |g| run.origin_x_px + g.x_px + g.x_advance_px)
        })
        .fold(0.0, f32::max)
}

#[test]
fn normal_scalar_fallback_keeps_face_metrics_spaces_and_measurement_in_agreement() {
    let mut system = CompositeTextSystem::new();
    let primary = system
        .register_sfnt_face(
            Arc::from(include_bytes!("fixtures/abel/Abel-Regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    let secondary = system.register_sfnt_face(Arc::from(FONTS[0]), 0).unwrap();
    assert!(system
        .sfnt_face(primary)
        .unwrap()
        .glyph_index('\u{301}')
        .is_none());
    assert!(system
        .sfnt_face(secondary)
        .unwrap()
        .glyph_index('\u{301}')
        .is_some());
    let spec = LayoutSpec {
        font_id: primary,
        font_size_px: SIZE,
        ..LayoutSpec::default()
    };
    let source = "é e\u{301} 🦀 ";
    let before = system.layout(source, &spec, None);
    let find = |runs: &[LayoutRun], cluster| {
        runs.iter()
            .find(|r| r.glyphs.iter().any(|g| g.cluster == cluster))
            .unwrap()
            .font_id
    };
    assert_eq!(find(&before, 3), FontId::BITMAP);
    let bitmap_mark = before
        .iter()
        .flat_map(|run| &run.glyphs)
        .find(|g| g.cluster == 3)
        .unwrap();
    assert_eq!(
        bitmap_mark.glyph_id,
        normalize_bitmap_char('\u{301}') as u32
    );
    assert!(bitmap_mark.x_advance_px > 0.0);
    let old_revision = system.font_registry_revision();
    system.set_fallback_chain(primary, &[secondary]).unwrap();
    let revision = system.font_registry_revision();
    assert_ne!(revision, old_revision);
    let runs = system.layout(source, &spec, None);
    assert!(right_edge(&before) > right_edge(&runs));
    // Existing fallback is per scalar: the base stays primary and the mark
    // uses the secondary. This is degraded split-face output, not attachment.
    assert_eq!(find(&runs, 2), primary);
    assert_eq!(find(&runs, 3), secondary);
    assert_eq!(find(&runs, 5), FontId::BITMAP);
    let mut seen = Vec::new();
    for run in &runs {
        for g in &run.glyphs {
            let ch = source.chars().nth(g.cluster as usize).unwrap();
            seen.push(g.cluster);
            if run.font_id == FontId::BITMAP {
                assert_eq!(ch, '🦀');
                assert_eq!(g.glyph_id, normalize_bitmap_char(ch) as u32);
                assert!(system.rasterize(run.cache_key(g)).is_ok());
            } else {
                let face = system.sfnt_face(run.font_id).unwrap();
                assert_eq!(g.glyph_id, u32::from(face.glyph_index(ch).unwrap()));
                near(
                    g.x_advance_px,
                    f32::from(face.advance_width(g.glyph_id as u16)) * SIZE
                        / f32::from(face.units_per_em()),
                );
                let outline = system
                    .glyph_outline(&outline_key(run.font_id, g.glyph_id))
                    .unwrap();
                assert_eq!(outline.commands.is_empty(), ch == ' ');
            }
        }
    }
    assert_eq!(seen, (0..source.chars().count() as u32).collect::<Vec<_>>());
    let engine = TextEngine::new(Arc::new(system));
    let prepared = engine.prepare(source, spec.clone());
    for width in [None, Some(40.0), Some(80.0)] {
        let layout = prepared.layout(width);
        assert_eq!(layout.runs, engine.system().layout(source, &spec, width));
        near(layout.logical_width_px, right_edge(&layout.runs));
    }
    assert_eq!(engine.system().font_registry_revision(), revision);
}
