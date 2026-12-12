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

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "{a} != {b}");
}

/// A fixture-only TextSystem adapter: one exact source/spec, one unwrapped LTR
/// face. Never feed merged clusters to scalar wrapping. Rejection delegates the
/// entire original string to the normal system, before painting any glyphs.
struct FixtureSystem {
    inner: CompositeTextSystem,
    font: FontId,
    line: ClusterLine,
    cap: NonZeroUsize,
}

impl FixtureSystem {
    fn new(data: &[u8], [ex, ax, ay, mx, my]: [i16; 5], cap: usize) -> Self {
        let mut inner = CompositeTextSystem::new();
        let font = inner.register_sfnt_face(Arc::from(data), 0).unwrap();
        let face = inner.sfnt_face(font).unwrap();
        let scale = SIZE / f32::from(face.units_per_em());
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
        }
    }

    fn spec(&self) -> LayoutSpec {
        LayoutSpec {
            font_id: self.font,
            font_size_px: SIZE,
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
            || spec.font_size_px != SIZE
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
fn scene(runs: &[LayoutRun], origin: Point) -> Scene {
    let mut scene = Scene::new(Size::new(256.0, 128.0));
    for run in runs {
        scene.push(Primitive::PositionedText {
            run: Arc::new(run.clone()),
            origin,
            color: Color::rgb(0.0, 0.0, 0.0),
        });
    }
    scene
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
fn assert_same_frame(actual: &[u8], expected: &[u8]) {
    assert_eq!(actual.len(), expected.len());
    let differences = actual.iter().zip(expected).filter(|(a, b)| a != b).count();
    assert_eq!(
        differences, 0,
        "RGBA byte differences in placement readback"
    );
}

#[test]
fn font_backed_marks_measure_and_paint_the_same_bounded_runs() {
    for &(data, anchors) in FONTS {
        for cap in 1..=7 {
            let system = Arc::new(FixtureSystem::new(data, anchors, cap));
            let spec = system.spec();
            let revision = system.inner.font_registry_revision();
            let before = system.inner.layout(SOURCE, &spec, None);
            let placed = system.line.place();
            let expected_width = placed.last().unwrap().right_px;
            let prepared = TextEngine::new(system.clone()).prepare(SOURCE, spec.clone());
            let layout = prepared.intrinsic_layout();
            near(layout.logical_width_px, expected_width);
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
            let expected: Vec<_> = placed
                .iter()
                .filter(|p| &SOURCE[system.line.clusters()[p.logical_index].bytes.clone()] != " ")
                .flat_map(|p| {
                    p.glyphs
                        .iter()
                        .map(|&(_, x, y)| [origin[0] + x, origin[1] + baseline + y])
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
fn ink_offsets_do_not_change_logical_measurement() {
    let (data, anchors) = FONTS[0];
    for offset in [-128.0, 256.0] {
        let mut system = FixtureSystem::new(data, anchors, 2);
        let spec = system.spec();
        let width = system.line.place().last().unwrap().right_px;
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
    for &(data, anchors) in FONTS {
        let system = Arc::new(FixtureSystem::new(data, anchors, 2));
        let spec = system.spec();
        let layout = TextEngine::new(system.clone())
            .prepare(SOURCE, spec.clone())
            .intrinsic_layout();
        let runs = &layout.runs;
        let origin = Point::new(16.0, 24.0);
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
        let actual = draw(&mut renderer, &scene(runs, origin), &*system);
        // Independent legacy reference: one zero-offset glyph per run, its
        // pen placed directly from font advances and pinned anchor equations.
        let [ex, ax, ay, mx, my] = anchors;
        let face = system.sfnt_face(system.font).unwrap();
        let scale = SIZE / f32::from(face.units_per_em());
        let template = system.inner.layout("e", &spec, None).pop().unwrap();
        let mut reference = Vec::new();
        let mut pen = 0.0;
        for (base, attachment) in [
            ('é', None),
            (' ', None),
            ('e', Some((ex, 1120))),
            (' ', None),
            ('é', Some((ax, ay))),
            (' ', None),
        ] {
            let id = face.glyph_index(base).unwrap();
            if base != ' ' {
                let mut run = template.clone();
                run.origin_x_px = pen;
                run.glyphs[0].glyph_id = u32::from(id);
                run.glyphs[0].x_px = 0.0;
                reference.push(run);
                if let Some((bx, by)) = attachment {
                    let mut mark = template.clone();
                    mark.origin_x_px = pen + f32::from(bx - mx) * scale;
                    mark.line_y_baseline_px -= f32::from(by - my) * scale;
                    mark.glyphs[0].glyph_id = u32::from(face.glyph_index('\u{301}').unwrap());
                    mark.glyphs[0].x_px = 0.0;
                    reference.push(mark);
                }
            }
            pen += f32::from(face.advance_width(id)) * scale;
        }
        assert_same_frame(
            &actual,
            &draw(&mut renderer, &scene(&reference, origin), &*system),
        );
        assert!(actual.chunks_exact(4).filter(|p| p[0] < 240).count() > 200);
        // Negative controls catch lost offsets, y-sign reversal, and a second
        // application of offsets even if both measurement paths still agree.
        for factor in [0.0, -1.0, 2.0] {
            let mut wrong = runs.clone();
            for run in &mut wrong {
                for g in &mut run.glyphs {
                    g.x_offset_px *= factor;
                    g.y_offset_px *= factor;
                }
            }
            assert!(
                actual != draw(&mut renderer, &scene(&wrong, origin), &*system),
                "offset factor {factor} must change pixels"
            );
        }
        assert!(
            actual
                != draw(
                    &mut renderer,
                    &scene(&system.inner.layout(SOURCE, &spec, None), origin),
                    &*system,
                )
        );
        for cap in 1..=7 {
            let capped = Arc::new(FixtureSystem::new(data, anchors, cap));
            let capped_layout = TextEngine::new(capped.clone())
                .prepare(SOURCE, capped.spec())
                .intrinsic_layout();
            near(capped_layout.logical_width_px, layout.logical_width_px);
            assert_same_frame(
                &actual,
                &draw(&mut renderer, &scene(&capped_layout.runs, origin), &*capped),
            );
        }
    }
}
