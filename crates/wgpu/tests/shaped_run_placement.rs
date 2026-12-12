//! Opt-in #302 integration fixture. Supplied Lato mark geometry, not a GPOS
//! decoder or production shaper. Exercises real measurement and paint consumers.
#![cfg(feature = "slug")]

use std::{num::NonZeroUsize, sync::Arc};

use mikui_text::shaping::{ClusterGlyph, ClusterLine, Direction, SourceCluster};
use mikui_text::{
    Affine2Fixed, CompositeTextSystem, FontId, FontQuery, GlyphCacheKey, GlyphFormat, GlyphImage,
    HintingMode, LayoutGlyph, LayoutRun, LayoutSpec, OutlineKey, SfntFace, TextAlign, TextEngine,
    TextError, TextRenderClass, TextSystem,
};
use mikui_vector2d::{extract_slug_glyph, SlugBlobCache, SlugConfig, SlugGlyphKey};
use mikui_wgpu::{slug_text::place_slug_run, Color};
#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
use mikui_wgpu::{Point, Primitive, Scene, Size};

const SOURCE: &str = "é e\u{301} é\u{301} ";
const SIZE: f32 = 40.0;
// Same pinned Latin `mark` lookup-4 anchors independently checked against GPOS
// by mikui-text/tests/shaping_marks.rs. (e x, é x/y, mark x/y), font units y-up.
const FONTS: &[(&[u8], [i16; 5])] = &[
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf"),
        [560, 528, 1512, -400, 1120],
    ),
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Medium.ttf"),
        [561, 529, 1514, -400, 1120],
    ),
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Bold.ttf"),
        [565, 534, 1519, -400, 1120],
    ),
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Italic.ttf"),
        [583, 496, 1512, -336, 1120],
    ),
];

// Independent oracle: see shaped_run_placement_oracle.md for the raw SFNT
// audit, hashes and equations. Never use these constants to build FixtureSystem.
// Each glyph is (ID, hmtx advance, x offset, y-down offset), in font units.
struct ExpectedFace {
    name: &'static str,
    glyphs: [(u32, i16, i16, i16); 8],
    width_px: f32,
}

const EXPECTED: &[ExpectedFace] = &[
    ExpectedFace {
        name: "Regular",
        glyphs: [
            (2256, 1056, 0, 0),
            (2, 512, 0, 0),
            (59, 1056, 0, 0),
            (1577, 0, -96, 0),
            (2, 512, 0, 0),
            (2256, 1056, 0, 0),
            (1577, 0, -128, -392),
            (2, 512, 0, 0),
        ],
        width_px: 94.08,
    },
    ExpectedFace {
        name: "Medium",
        glyphs: [
            (2256, 1059, 0, 0),
            (2, 505, 0, 0),
            (59, 1059, 0, 0),
            (1577, 0, -98, 0),
            (2, 505, 0, 0),
            (2256, 1059, 0, 0),
            (1577, 0, -130, -394),
            (2, 505, 0, 0),
        ],
        width_px: 93.84,
    },
    ExpectedFace {
        name: "Bold",
        glyphs: [
            (2256, 1068, 0, 0),
            (2, 486, 0, 0),
            (59, 1068, 0, 0),
            (1577, 0, -103, 0),
            (2, 486, 0, 0),
            (2256, 1068, 0, 0),
            (1577, 0, -134, -399),
            (2, 486, 0, 0),
        ],
        width_px: 93.24,
    },
    ExpectedFace {
        name: "Italic",
        glyphs: [
            (2026, 957, 0, 0),
            (2, 468, 0, 0),
            (59, 957, 0, 0),
            (1582, 0, -38, 0),
            (2, 468, 0, 0),
            (2026, 957, 0, 0),
            (1582, 0, -125, -392),
            (2, 468, 0, 0),
        ],
        width_px: 85.50,
    },
];
const BYTE_RANGES: [(usize, usize); 6] = [(0, 2), (2, 3), (3, 6), (6, 7), (7, 11), (11, 12)];
const SCALAR_RANGES: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 4), (4, 5), (5, 7), (7, 8)];
const GLYPH_CLUSTERS: [usize; 8] = [0, 1, 2, 2, 3, 4, 4, 5];
const FONT_UNIT_PX: f32 = 0.02; // 40 px / independently verified head.unitsPerEm = 2000

// GPU parity needs identical geometry bits, not just mathematically equal
// coordinates: Vulkan coverage can change discretely across a single f32 ULP.
// 62.5 / 2000 = 1/32 exactly. All pinned integer advances/anchors, accumulated
// pens and baseline translations are then dyadic and exact in this fixture.
// Keep the independent 40px CPU oracle above/below unchanged in purpose.
#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
const GPU_SIZE: f32 = 62.5;

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "{a} != {b}");
}

fn assert_fixture(system: &FixtureSystem, runs: &[LayoutRun], width: f32, expected: &ExpectedFace) {
    let scale = system.size / 2000.0; // independently audited head.unitsPerEm
    let expected_width = expected.width_px * (system.size / SIZE);
    assert!(
        (width - expected_width).abs() < 0.0001,
        "{} independent measured width: {width} != {}",
        expected.name,
        expected_width
    );
    near(system.line.place().last().unwrap().right_px, expected_width);
    assert_eq!(system.line.clusters().len(), BYTE_RANGES.len());
    for (i, cluster) in system.line.clusters().iter().enumerate() {
        let (start, end) = BYTE_RANGES[i];
        assert_eq!(cluster.bytes, start..end);
        let (start, end) = SCALAR_RANGES[i];
        assert_eq!(system.line.scalar_range(i), Some(start..end));
        let want: Vec<_> = expected
            .glyphs
            .iter()
            .zip(GLYPH_CLUSTERS)
            .filter_map(|(&g, c)| (c == i).then_some(g))
            .collect();
        assert_eq!(cluster.glyphs.len(), want.len());
        for (g, (id, advance, x, y)) in cluster.glyphs.iter().zip(want) {
            assert_eq!(g.glyph_id, id);
            near(g.advance_px, f32::from(advance) * scale);
            near(g.offset_x_px, f32::from(x) * scale);
            near(g.offset_y_px, f32::from(y) * scale);
        }
    }
    let cap = system.cap.get();
    assert_eq!(runs.len(), BYTE_RANGES.len().div_ceil(cap));
    for (i, planned) in system.line.uniform_runs(system.cap).enumerate() {
        let start = i * cap;
        let end = (start + cap).min(BYTE_RANGES.len());
        assert_eq!(planned.cluster_range(), start..end);
        assert_eq!(
            planned.bytes(),
            BYTE_RANGES[start].0..BYTE_RANGES[end - 1].1
        );
        assert_eq!(
            planned.scalar_range(),
            SCALAR_RANGES[start].0..SCALAR_RANGES[end - 1].1
        );
        assert_eq!(
            runs[i].glyphs.len(),
            GLYPH_CLUSTERS
                .iter()
                .filter(|&&c| (start..end).contains(&c))
                .count()
        );
    }
    let glyphs: Vec<_> = runs
        .iter()
        .flat_map(|r| r.glyphs.iter().map(move |g| (r, g)))
        .collect();
    assert_eq!(glyphs.len(), expected.glyphs.len());
    let mut pen = 0_i16;
    for (((run, g), &(id, advance, x, y)), cluster) in
        glyphs.iter().zip(&expected.glyphs).zip(GLYPH_CLUSTERS)
    {
        assert_eq!(g.glyph_id, id);
        assert_eq!(g.cluster, SCALAR_RANGES[cluster].0 as u32);
        near(run.origin_x_px + g.x_px, f32::from(pen) * scale);
        near(g.y_px, 0.0);
        near(g.x_advance_px, f32::from(advance) * scale);
        near(g.x_offset_px, f32::from(x) * scale);
        near(g.y_offset_px, -f32::from(y) * scale);
        pen += advance;
    }
}

fn corrupt_trailing_space(system: &mut FixtureSystem) {
    let mut clusters = system.line.clusters().to_vec();
    clusters[5].glyphs[0].advance_px += 1.0;
    system.line = ClusterLine::new(SOURCE.into(), clusters, (0..6).collect()).unwrap();
}

/// A fixture-only TextSystem adapter: one exact source/spec, one unwrapped LTR
/// face. Never feed merged clusters to scalar wrapping. Rejection delegates the
/// entire original string to the normal system, before painting any glyphs.
struct FixtureSystem {
    inner: CompositeTextSystem,
    font: FontId,
    line: ClusterLine,
    cap: NonZeroUsize,
    size: f32,
}

impl FixtureSystem {
    fn new(data: &[u8], anchors: [i16; 5], cap: usize) -> Self {
        Self::at_size(data, anchors, cap, SIZE)
    }

    fn at_size(data: &[u8], [ex, ax, ay, mx, my]: [i16; 5], cap: usize, size: f32) -> Self {
        let mut inner = CompositeTextSystem::new();
        let font = inner.register_sfnt_face(Arc::from(data), 0).unwrap();
        let face = inner.sfnt_face(font).unwrap();
        let scale = size / f32::from(face.units_per_em());
        let glyph = |ch| {
            let id = face.glyph_index(ch).unwrap();
            ClusterGlyph {
                glyph_id: u32::from(id),
                advance_px: f32::from(face.advance_width(id)) * scale,
                offset_x_px: 0.0,
                offset_y_px: 0.0,
            }
        };
        let clusters = [
            (0..2, 'é', None),
            (2..3, ' ', None),
            (3..6, 'e', Some((ex, 1120))),
            (6..7, ' ', None),
            (7..11, 'é', Some((ax, ay))),
            (11..12, ' ', None),
        ]
        .into_iter()
        .map(|(bytes, ch, anchor)| {
            let mut glyphs = vec![glyph(ch)];
            if let Some((bx, by)) = anchor {
                let mut mark = glyph('\u{301}');
                assert_eq!(mark.advance_px, 0.0);
                mark.offset_x_px = f32::from(bx - mx) * scale - glyphs[0].advance_px;
                mark.offset_y_px = -f32::from(by - my) * scale;
                glyphs.push(mark);
            }
            SourceCluster {
                bytes,
                direction: Direction::Ltr,
                font_id: font,
                render_class: TextRenderClass::Slug,
                glyphs,
            }
        })
        .collect();
        Self {
            inner,
            font,
            line: ClusterLine::new(SOURCE.into(), clusters, (0..6).collect()).unwrap(),
            cap: NonZeroUsize::new(cap).unwrap(),
            size,
        }
    }

    fn spec(&self) -> LayoutSpec {
        LayoutSpec {
            font_id: self.font,
            font_size_px: self.size,
            line_height_px: 56.0,
            ..LayoutSpec::default()
        }
    }

    fn adapted(&self, text: &str, spec: &LayoutSpec, width: Option<f32>) -> Option<Vec<LayoutRun>> {
        if text != self.line.source()
            || text.is_empty()
            || text.contains(['\n', '\r'])
            || spec.font_id != self.font
            || spec.font_generation != 0
            || spec.font_size_px != self.size
            || spec.line_height_px != 56.0
            || spec.align != TextAlign::Start
            || spec.max_lines.is_some()
            || spec.hinting != HintingMode::None
            || !spec.variations.is_empty()
            || spec.synthesis_flags != 0
        {
            return None;
        }
        let placed = self.line.place();
        let total = placed.last()?.right_px;
        if width.is_some_and(|w| !w.is_finite() || w < total) {
            return None;
        }
        let face = self.inner.sfnt_face(self.font)?;
        // Extraction preflight avoids per-scalar paint repair of merged
        // clusters. Only cmap-verified U+0020 may be inkless, with its advance
        // retained. All other empty outlines/missing glyphs reject the line.
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let template = self.inner.layout(" ", spec, None).pop()?;
        for (index, cluster) in self.line.clusters().iter().enumerate() {
            if cluster.direction != Direction::Ltr
                || cluster.font_id != self.font
                || cluster.render_class != TextRenderClass::Slug
                || cluster.glyphs.is_empty()
                || placed[index].logical_index != index
            {
                return None;
            }
            for glyph in &cluster.glyphs {
                let key =
                    SlugGlyphKey::from_run(&template, glyph.glyph_id, Affine2Fixed::IDENTITY, 1.0);
                let outline = face
                    .glyph_outline(u16::try_from(glyph.glyph_id).ok()?)
                    .ok()?;
                if outline.commands.is_empty() {
                    if &text[cluster.bytes.clone()] != " "
                        || cluster.glyphs.len() != 1
                        || Some(glyph.glyph_id) != face.glyph_index(' ').map(u32::from)
                        || glyph.advance_px <= 0.0
                    {
                        return None;
                    }
                } else {
                    extract_slug_glyph(&mut cache, key, face).ok()?;
                }
            }
        }
        self.line
            .uniform_runs(self.cap)
            .map(|planned| {
                let start = planned.cluster_range().start;
                let mut run = template.clone();
                run.origin_x_px = placed[start].left_px;
                run.glyphs.clear();
                for index in planned.cluster_range() {
                    let cluster = &self.line.clusters()[index];
                    let scalar = u32::try_from(self.line.scalar_range(index)?.start).ok()?;
                    let mut pen = placed[index].left_px;
                    for glyph in &cluster.glyphs {
                        // Legacy renderer applies x-offset and negates y-offset.
                        // Keep x_px unoffset so TextEngine measures advances only.
                        run.glyphs.push(LayoutGlyph {
                            glyph_id: glyph.glyph_id,
                            x_px: pen - run.origin_x_px,
                            y_px: 0.0,
                            x_advance_px: glyph.advance_px,
                            x_offset_px: glyph.offset_x_px,
                            y_offset_px: -glyph.offset_y_px,
                            cluster: scalar,
                            subpixel_variant: 0,
                            format: GlyphFormat::Alpha,
                            // Only verified inkless spaces need the existing
                            // painter's single-character fallback.
                            fallback_char: (&text[cluster.bytes.clone()] == " ").then_some(' '),
                        });
                        pen += glyph.advance_px;
                    }
                }
                Some(run)
            })
            .collect()
    }
}

impl TextSystem for FixtureSystem {
    fn resolve_font(&self, q: &FontQuery) -> Option<FontId> {
        self.inner.resolve_font(q)
    }
    fn register_font_bytes(&self, b: Arc<[u8]>, i: u32) -> Result<FontId, TextError> {
        self.inner.register_font_bytes(b, i)
    }
    fn layout(&self, text: &str, spec: &LayoutSpec, width: Option<f32>) -> Vec<LayoutRun> {
        self.adapted(text, spec, width)
            .unwrap_or_else(|| self.inner.layout(text, spec, width))
    }
    fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
        self.inner.rasterize(key)
    }
    fn glyph_outline(&self, key: &OutlineKey) -> Result<mikui_text::GlyphOutline, TextError> {
        self.inner.glyph_outline(key)
    }
    fn sfnt_face(&self, id: FontId) -> Option<&SfntFace> {
        self.inner.sfnt_face(id)
    }
    fn families(&self) -> Vec<String> {
        self.inner.families()
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
fn scene(runs: &[LayoutRun], origin: Point, system: &dyn TextSystem, slug: bool) -> Scene {
    let mut scene = Scene::new(Size::new(256.0, 128.0));
    let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
    for run in runs {
        if slug {
            let placed = place_slug_run(
                system,
                &mut cache,
                run,
                1.0,
                1.0,
                [origin.x, origin.y],
                Color::rgb(0.0, 0.0, 0.0),
            );
            // U+0020 is independently pinned as the only inkless glyph.
            assert!(placed
                .bitmap_fallback
                .iter()
                .all(|g| g.fallback_char == Some(' ')));
            for glyph in placed.glyphs {
                scene.push(Primitive::SlugGlyph(glyph));
            }
        } else {
            scene.push(Primitive::PositionedText {
                run: Arc::new(run.clone()),
                origin,
                color: Color::rgb(0.0, 0.0, 0.0),
            });
        }
    }
    scene
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
fn assert_same_frame(actual: &[u8], expected: &[u8]) {
    assert_eq!(actual.len(), expected.len());
    let differences = actual.iter().zip(expected).filter(|(a, b)| a != b).count();
    let max_delta = actual
        .iter()
        .zip(expected)
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert_eq!(
        differences, 0,
        "RGBA byte differences in placement readback (max channel delta {max_delta:?})"
    );
}

#[test]
fn font_backed_marks_measure_and_paint_the_same_bounded_runs() {
    assert_eq!(FONTS.len(), EXPECTED.len());
    for (&(data, anchors), expected_face) in FONTS.iter().zip(EXPECTED) {
        for cap in 1..=7 {
            let system = Arc::new(FixtureSystem::new(data, anchors, cap));
            let spec = system.spec();
            let revision = system.inner.font_registry_revision();
            let before = system.inner.layout(SOURCE, &spec, None);
            let expected_width = expected_face.width_px;
            let prepared = TextEngine::new(system.clone()).prepare(SOURCE, spec.clone());
            let layout = prepared.intrinsic_layout();
            near(layout.logical_width_px, expected_width);
            assert_fixture(
                &system,
                &layout.runs,
                layout.logical_width_px,
                expected_face,
            );
            assert_eq!(layout.runs.len(), 6_usize.div_ceil(cap));
            assert_eq!(layout.lines.len(), 1);
            assert_eq!(layout.runs, system.adapted(SOURCE, &spec, None).unwrap());
            let fit = prepared.layout(Some(expected_width));
            assert_eq!(fit.runs, layout.runs);
            assert!(Arc::ptr_eq(&fit, &prepared.layout(Some(expected_width))));
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let origin = [16.0, 24.0];
            let mut actual = Vec::new();
            let mut empty_spaces = 0;
            for run in &layout.runs {
                let result = place_slug_run(
                    &*system,
                    &mut cache,
                    run,
                    1.0,
                    1.0,
                    origin,
                    Color::rgb(0.0, 0.0, 0.0),
                );
                assert!(result
                    .bitmap_fallback
                    .iter()
                    .all(|g| g.fallback_char == Some(' ')));
                empty_spaces += result.bitmap_fallback.len();
                actual.extend(result.glyphs.into_iter().map(|g| g.origin_px));
            }
            assert_eq!(empty_spaces, 3);
            let baseline = layout.runs[0].line_y_baseline_px;
            let mut pen = 0_i16;
            let expected: Vec<_> = expected_face
                .glyphs
                .iter()
                .filter_map(|&(id, advance, x, y)| {
                    let position = [
                        origin[0] + f32::from(pen + x) * FONT_UNIT_PX,
                        origin[1] + baseline + f32::from(y) * FONT_UNIT_PX,
                    ];
                    pen += advance;
                    (id != 2).then_some(position)
                })
                .collect();
            assert_eq!(actual.len(), 5);
            for (a, e) in actual.iter().zip(&expected) {
                near(a[0], e[0]);
                near(a[1], e[1]);
            }
            assert!(actual[4][1] < actual[3][1]); // nonzero vertical attachment
            let glyphs: Vec<_> = layout.runs.iter().flat_map(|r| &r.glyphs).collect();
            assert_eq!(
                glyphs.iter().map(|g| g.cluster).collect::<Vec<_>>(),
                [0, 1, 2, 2, 4, 5, 5, 7]
            );
            assert_eq!(system.line.clusters()[2].bytes, 3..6);
            assert_eq!(system.line.scalar_range(4), Some(5..7));
            assert_eq!(system.inner.layout(SOURCE, &spec, None), before);
            assert_eq!(system.inner.font_registry_revision(), revision);
            assert_ne!(before, layout.runs);
        }
    }
}

#[test]
fn independent_measurement_rejects_invisible_trailing_space_corruption() {
    for (&(data, anchors), expected) in FONTS.iter().zip(EXPECTED) {
        for cap in 1..=7 {
            let mut system = FixtureSystem::new(data, anchors, cap);
            corrupt_trailing_space(&mut system);
            let spec = system.spec();
            let system = Arc::new(system);
            let layout = TextEngine::new(system.clone())
                .prepare(SOURCE, spec)
                .intrinsic_layout();
            near(layout.logical_width_px, expected.width_px + 1.0);
            // Exercise the same assertion as the positive test. Shared line/
            // adapter expectations would accept this mutation; this must fail.
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_fixture(&system, &layout.runs, layout.logical_width_px, expected);
            }))
            .is_err());
        }
    }
}

#[test]
fn ink_offsets_do_not_change_logical_measurement() {
    let (data, anchors) = FONTS[0];
    for offset in [-128.0, 256.0] {
        let mut system = FixtureSystem::new(data, anchors, 2);
        let spec = system.spec();
        let width = EXPECTED[0].width_px;
        let mut clusters = system.line.clusters().to_vec();
        for index in [2, 4] {
            clusters[index].glyphs[1].offset_x_px = offset;
            clusters[index].glyphs[1].offset_y_px = -64.0;
        }
        system.line = ClusterLine::new(SOURCE.into(), clusters, (0..6).collect()).unwrap();
        let placed = system.line.place();
        let system = Arc::new(system);
        let layout = TextEngine::new(system.clone())
            .prepare(SOURCE, spec)
            .intrinsic_layout();
        near(layout.logical_width_px, width);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let glyphs: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|run| {
                place_slug_run(
                    &*system,
                    &mut cache,
                    run,
                    1.0,
                    1.0,
                    [0.0, 0.0],
                    Color::rgb(0.0, 0.0, 0.0),
                )
                .glyphs
            })
            .collect();
        near(glyphs[2].origin_px[0], placed[2].glyphs[1].1);
        near(glyphs[2].origin_px[1], layout.lines[0].baseline_px - 64.0);
    }
}

#[test]
fn unsupported_input_falls_back_as_a_whole_before_measurement_or_paint() {
    let (data, anchors) = FONTS[0];
    let mut system = FixtureSystem::new(data, anchors, 2);
    let spec = system.spec();
    let original = system.line.clone();
    let fallback = |system: &FixtureSystem, source: &str, spec: &LayoutSpec, width| {
        assert!(system.adapted(source, spec, width).is_none());
        assert_eq!(
            system.layout(source, spec, width),
            system.inner.layout(source, spec, width)
        );
    };
    for width in [Some(1.0), Some(f32::NAN), Some(f32::INFINITY)] {
        fallback(&system, SOURCE, &spec, width);
    }
    for source in ["", "fi", "אב", "aאב", "🦀", "e\u{301}\n"] {
        fallback(&system, source, &spec, None);
    }
    for changed in [
        LayoutSpec::default(),
        LayoutSpec {
            align: TextAlign::Center,
            ..spec.clone()
        },
        LayoutSpec {
            hinting: HintingMode::Normal,
            ..spec.clone()
        },
        LayoutSpec {
            max_lines: Some(1),
            ..spec.clone()
        },
    ] {
        fallback(&system, SOURCE, &changed, None);
    }
    let other = system
        .inner
        .register_sfnt_face(Arc::from(FONTS[2].0), 0)
        .unwrap();
    for mode in 0..7 {
        let mut clusters = original.clusters().to_vec();
        let mut order: Vec<_> = (0..clusters.len()).collect();
        match mode {
            0 => clusters[2].direction = Direction::Rtl,
            1 => clusters[2].font_id = other,
            2 => clusters[2].render_class = TextRenderClass::Bitmap,
            3 => clusters[2].glyphs.clear(),
            4 => clusters[2].glyphs[1].glyph_id = u32::MAX,
            5 => {
                clusters[2].glyphs[1].glyph_id = u32::from(
                    system
                        .sfnt_face(system.font)
                        .unwrap()
                        .glyph_index(' ')
                        .unwrap(),
                )
            }
            _ => order.swap(0, 1),
        }
        system.line = ClusterLine::new(SOURCE.into(), clusters, order).unwrap();
        fallback(&system, SOURCE, &spec, None);
    }
    system.line = original;
    let prepared = TextEngine::new(Arc::new(system)).prepare(SOURCE, spec);
    let narrow = prepared.layout(Some(1.0));
    assert_ne!(narrow.runs, prepared.intrinsic_layout().runs);
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[test]
fn shaped_marks_renderer_readback_matches_explicit_glyph_placement() {
    use mikui_wgpu::render::{
        embedded::{EmbeddedColorSpace, EmbeddedRenderer},
        offscreen::OffscreenRenderer,
    };
    #[cfg(target_os = "macos")]
    let backend = wgpu::Backends::METAL;
    #[cfg(not(target_os = "macos"))]
    let backend = wgpu::Backends::VULKAN;
    let host = OffscreenRenderer::with_backends(backend, 256, 128).expect("real adapter required");
    #[cfg(target_os = "macos")]
    assert_eq!(host.adapter_info().backend, wgpu::Backend::Metal);
    #[cfg(not(target_os = "macos"))]
    {
        assert_eq!(host.adapter_info().backend, wgpu::Backend::Vulkan);
        assert_eq!(host.adapter_info().device_type, wgpu::DeviceType::Cpu);
    }
    eprintln!("shaped placement adapter: {:?}", host.adapter_info());
    let mut renderer = EmbeddedRenderer::new(
        host.device(),
        host.format(),
        EmbeddedColorSpace::EncodedUnorm,
    );
    for (&(data, anchors), expected) in FONTS.iter().zip(EXPECTED) {
        let system = FixtureSystem::at_size(data, anchors, 2, GPU_SIZE);
        let spec = system.spec();
        let origin = Point::new(16.0, 24.0);
        let scale = 1.0 / 32.0; // independent of FixtureSystem and SfntFace
        assert_eq!(GPU_SIZE / 2000.0, scale);
        let expected_width = expected.width_px * (GPU_SIZE / SIZE);
        let draw = |renderer: &mut EmbeddedRenderer, scene: &Scene, system: &dyn TextSystem| {
            host.clear(wgpu::Color::WHITE);
            let mut encoder = host.device().create_command_encoder(&Default::default());
            renderer.render_into(
                host.device(),
                host.queue(),
                &mut encoder,
                host.view(),
                (256, 128),
                scene,
                system,
            );
            host.queue().submit([encoder.finish()]);
            host.read_rgba().unwrap()
        };
        // Independent, zero-offset, one-glyph reference. Positions and IDs
        // come only from the audited constants, never ClusterLine or SfntFace.
        let template = system.inner.layout("e", &spec, None).pop().unwrap();
        let mut reference = Vec::new();
        let mut reference_origins = Vec::new();
        let mut pen = 0_i16;
        for &(id, advance, x, y) in &expected.glyphs {
            if id != 2 {
                let mut run = template.clone();
                run.origin_x_px = f32::from(pen + x) * scale;
                run.line_y_baseline_px += f32::from(y) * scale;
                run.glyphs[0].glyph_id = id;
                run.glyphs[0].x_px = 0.0;
                run.glyphs[0].x_offset_px = 0.0;
                run.glyphs[0].y_offset_px = 0.0;
                reference_origins.push([
                    origin.x + f32::from(pen + x) * scale,
                    origin.y + template.line_y_baseline_px + f32::from(y) * scale,
                ]);
                reference.push(run);
            }
            pen += advance;
        }
        // Preserve the legacy PositionedText expansion consumer and also
        // submit place_slug_run results directly as real SlugGlyph primitives.
        // Both reach the GPU: an SFNT provider has no CPU bitmap rasterizer.
        let reference_pixels = draw(
            &mut renderer,
            &scene(&reference, origin, &system, false),
            &system,
        );
        for slug in [false, true] {
            assert_same_frame(
                &reference_pixels,
                &draw(
                    &mut renderer,
                    &scene(&reference, origin, &system, slug),
                    &system,
                ),
            );
            for cap in 1..=7 {
                eprintln!(
                    "checking face={} size={GPU_SIZE} cap={cap} lane={}",
                    expected.name,
                    if slug { "slug" } else { "legacy" }
                );
                let capped = Arc::new(FixtureSystem::at_size(data, anchors, cap, GPU_SIZE));
                let layout = TextEngine::new(capped.clone())
                    .prepare(SOURCE, capped.spec())
                    .intrinsic_layout();
                assert_fixture(&capped, &layout.runs, layout.logical_width_px, expected);
                // Assert exact independent geometry *before* asking the GPU
                // for exact pixels. Never snap inputs or borrow actual
                // placement values to construct the reference.
                assert_eq!(layout.logical_width_px, f32::from(pen) * scale);
                let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
                let actual_origins: Vec<_> = layout
                    .runs
                    .iter()
                    .flat_map(|run| {
                        place_slug_run(
                            &*capped,
                            &mut cache,
                            run,
                            1.0,
                            1.0,
                            [origin.x, origin.y],
                            Color::rgb(0.0, 0.0, 0.0),
                        )
                        .glyphs
                    })
                    .map(|g| g.origin_px)
                    .collect();
                assert_eq!(actual_origins, reference_origins);
                let actual = draw(
                    &mut renderer,
                    &scene(&layout.runs, origin, &*capped, slug),
                    &*capped,
                );
                assert_same_frame(&actual, &reference_pixels);
                assert!(actual.chunks_exact(4).filter(|p| p[0] < 240).count() > 200);
                assert!(renderer.last_frame_slug_bytes() > 0);
                let mut wrong = FixtureSystem::at_size(data, anchors, cap, GPU_SIZE);
                corrupt_trailing_space(&mut wrong);
                let wrong = Arc::new(wrong);
                let wrong_layout = TextEngine::new(wrong.clone())
                    .prepare(SOURCE, wrong.spec())
                    .intrinsic_layout();
                // Pixels cannot detect the final inkless glyph's advance.
                assert_same_frame(
                    &actual,
                    &draw(
                        &mut renderer,
                        &scene(&wrong_layout.runs, origin, &*wrong, slug),
                        &*wrong,
                    ),
                );
                near(wrong_layout.logical_width_px, expected_width + 1.0);
                assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    assert_fixture(
                        &wrong,
                        &wrong_layout.runs,
                        wrong_layout.logical_width_px,
                        expected,
                    );
                }))
                .is_err());
                // Lost, reversed and doubled offsets must change visible
                // pixels at every cap, including in the direct Slug lane.
                for factor in [0.0, -1.0, 2.0] {
                    let mut wrong = layout.runs.clone();
                    for run in &mut wrong {
                        for g in &mut run.glyphs {
                            g.x_offset_px *= factor;
                            g.y_offset_px *= factor;
                        }
                    }
                    assert!(
                        actual
                            != draw(
                                &mut renderer,
                                &scene(&wrong, origin, &*capped, slug),
                                &*capped
                            ),
                        "offset factor {factor} must change pixels"
                    );
                }
                assert!(
                    actual
                        != draw(
                            &mut renderer,
                            &scene(
                                &system.inner.layout(SOURCE, &spec, None),
                                origin,
                                &system,
                                false
                            ),
                            &system
                        )
                );
                eprintln!("verified face={} width={} cap={cap} lane={} trailing-space delta=1px, identical RGBA",
                    expected.name, expected_width, if slug { "slug" } else { "legacy" });
            }
        }
    }
}
