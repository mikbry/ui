//! Actual HarfRust -> measured retained runs -> root scene. Expectations come
//! from the checked-in C++ HarfBuzz oracle, never from actual shaped output.
#![cfg(feature = "opentype-shaping")]

use mikui_graphics::latin_text::{prepare_latin_text, LatinTextError};
#[cfg(any(
    feature = "slug",
    all(feature = "gpu-tests", not(target_arch = "wasm32"))
))]
use mikui_graphics::Color;
use mikui_graphics::{Point, Rect, Size};
use mikui_text::{CompositeTextSystem, LayoutSpec, TextSystem};
use std::{num::NonZeroUsize, sync::Arc};

#[cfg(all(feature = "slug", feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "common/shaped_frame.rs"]
mod shaped_frame;

const SOURCE: &str = "éffi fi fl q\u{301} é\u{301} e\u{301} ";
const FONTS: &[(&[u8], &str)] = &[
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf"),
        include_str!("../../text/tests/fixtures/lato/Lato-Regular.shaping.txt"),
    ),
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Medium.ttf"),
        include_str!("../../text/tests/fixtures/lato/Lato-Medium.shaping.txt"),
    ),
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Bold.ttf"),
        include_str!("../../text/tests/fixtures/lato/Lato-Bold.shaping.txt"),
    ),
    (
        include_bytes!("../../text/tests/fixtures/lato/Lato-Italic.ttf"),
        include_str!("../../text/tests/fixtures/lato/Lato-Italic.shaping.txt"),
    ),
];
fn setup(data: &[u8]) -> (Arc<CompositeTextSystem>, LayoutSpec) {
    let mut system = CompositeTextSystem::new();
    let font_id = system.register_sfnt_face(Arc::from(data), 0).unwrap();
    (
        Arc::new(system),
        LayoutSpec {
            font_id,
            font_size_px: 62.5,
            line_height_px: 80.0,
            ..Default::default()
        },
    )
}
fn cap(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).unwrap()
}

#[test]
fn guarded_paint_rejects_clip_and_preserves_legacy_bitmap() {
    let (system, spec) = setup(FONTS[0].0);
    let before = system.layout(SOURCE, &spec, None);
    let revision = system.font_registry_revision();
    let clip = Rect::new(Point::new(0.0, 0.0), Size::new(10000.0, 10000.0));
    assert!(matches!(
        prepare_latin_text(system.clone(), SOURCE, &spec, None, Some(clip), cap(2)),
        Err(LatinTextError::Clipping)
    ));
    #[cfg(not(feature = "slug"))]
    assert!(matches!(
        prepare_latin_text(system.clone(), SOURCE, &spec, None, None, cap(2)),
        Err(LatinTextError::Renderer)
    ));
    #[cfg(feature = "slug")]
    {
        let bridge = prepare_latin_text(system.clone(), SOURCE, &spec, None, None, cap(2)).unwrap();
        for (origin, size) in [
            (Point::new(-100.0, 0.0), Size::new(512.0, 192.0)),
            (Point::new(16.0, -100.0), Size::new(512.0, 192.0)),
            (Point::new(16.0, 40.0), Size::new(40.0, 192.0)),
            (Point::new(16.0, 40.0), Size::new(512.0, 40.0)),
            (Point::new(f32::NAN, 40.0), Size::new(512.0, 192.0)),
        ] {
            assert!(matches!(
                bridge.scene(origin, size, Color::rgb(0.0, 0.0, 0.0)),
                Err(LatinTextError::Clipping)
            ));
        }
        // Empty NBSP outlines cannot request scalar fallback. Ordinary space
        // is independently verified and elided from paint only.
        assert!(matches!(
            prepare_latin_text(system.clone(), "a\u{a0}", &spec, None, None, cap(2)),
            Err(LatinTextError::Extraction)
        ));
        assert!(
            prepare_latin_text(system.clone(), SOURCE, &spec, Some(10000.0), None, cap(2)).is_err()
        );
        assert!(prepare_latin_text(system.clone(), "aאבz", &spec, None, None, cap(2)).is_err());
    }
    assert_eq!(system.layout(SOURCE, &spec, None), before);
    assert_eq!(system.font_registry_revision(), revision);
    let bitmap = system.layout(SOURCE, &LayoutSpec::default(), None);
    assert!(bitmap
        .iter()
        .all(|r| r.font_id == mikui_text::FontId::BITMAP));
    assert_eq!(
        bitmap.iter().map(|r| r.glyphs.len()).sum::<usize>(),
        SOURCE.chars().count()
    );
}

#[cfg(feature = "slug")]
mod shaped {
    use super::*;
    use mikui_graphics::{slug_text::place_slug_run, Primitive, Scene};
    use mikui_text::{GlyphFormat, LayoutGlyph, LayoutRun, TextLayout, TextRenderClass};
    use mikui_vector2d::{SlugBlobCache, SlugConfig};

    fn rows(oracle: &str) -> Vec<[i32; 6]> {
        oracle
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| {
                l.split_whitespace()
                    .map(|v| v.parse().unwrap())
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap()
            })
            .collect()
    }
    // Independent raw table-directory / hhea read; no SfntFace metrics,
    // template layout, ClusterLine or actual glyph positions in expectations.
    fn metrics(data: &[u8]) -> (f32, f32, f32) {
        let u16be = |p| u16::from_be_bytes(data[p..p + 2].try_into().unwrap());
        let i16be = |p| i16::from_be_bytes(data[p..p + 2].try_into().unwrap());
        let mut hhea = 0;
        let mut head = 0;
        for i in 0..usize::from(u16be(4)) {
            let p = 12 + i * 16;
            let offset = u32::from_be_bytes(data[p + 8..p + 12].try_into().unwrap()) as usize;
            match &data[p..p + 4] {
                b"hhea" => hhea = offset,
                b"head" => head = offset,
                _ => {}
            }
        }
        assert_ne!(hhea, 0);
        assert_eq!(u16be(head + 18), 2000);
        let scale = 1.0 / 32.0;
        let a = f32::from(i16be(hhea + 4)) * scale;
        let d = -f32::from(i16be(hhea + 6)) * scale;
        (a, d, a + (80.0 - a - d) / 2.0)
    }
    fn reference(data: &[u8], spec: &LayoutSpec, oracle: &str) -> Vec<LayoutRun> {
        let (a, d, baseline) = metrics(data);
        let mut pen = 0;
        rows(oracle)
            .iter()
            .filter_map(|r| {
                let x = (pen + r[4]) as f32 / 32.0;
                pen += r[2];
                // Checked-in oracle's glyph 2 is inkless U+0020. Omit only ink,
                // not its independent contribution to every subsequent position.
                (r[0] != 2).then(|| LayoutRun {
                    font_id: spec.font_id,
                    render_class: TextRenderClass::Slug,
                    font_generation: 0,
                    font_size_px: 62.5,
                    variations: Default::default(),
                    synthesis_flags: 0,
                    hinting: Default::default(),
                    origin_x_px: x,
                    origin_y_px: 0.0,
                    line_y_baseline_px: baseline - r[5] as f32 / 32.0,
                    line_ascent_px: a,
                    line_descent_px: d,
                    glyphs: vec![LayoutGlyph {
                        glyph_id: r[0] as u32,
                        x_px: 0.0,
                        y_px: 0.0,
                        x_advance_px: r[2] as f32 / 32.0,
                        x_offset_px: 0.0,
                        y_offset_px: 0.0,
                        cluster: SOURCE[..r[1] as usize].chars().count() as u32,
                        subpixel_variant: 0,
                        format: GlyphFormat::Alpha,
                        fallback_char: None,
                    }],
                })
            })
            .collect()
    }
    fn assert_geometry(layout: &TextLayout, data: &[u8], oracle: &str) {
        let expected = rows(oracle);
        assert_eq!(
            layout.logical_width_px,
            expected.iter().map(|r| r[2]).sum::<i32>() as f32 / 32.0
        );
        assert_eq!(layout.lines.len(), 1);
        assert_eq!(layout.lines[0].baseline_px, metrics(data).2);
        let glyphs: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().map(move |g| (r, g)))
            .collect();
        assert_eq!(glyphs.len(), expected.len());
        let mut pen = 0;
        for ((run, glyph), row) in glyphs.iter().zip(expected) {
            assert_eq!(glyph.glyph_id, row[0] as u32);
            assert_eq!(
                glyph.cluster,
                SOURCE[..row[1] as usize].chars().count() as u32
            );
            assert_eq!(run.origin_x_px + glyph.x_px, pen as f32 / 32.0);
            assert_eq!(glyph.x_advance_px, row[2] as f32 / 32.0);
            assert_eq!(glyph.x_offset_px, row[4] as f32 / 32.0);
            assert_eq!(glyph.y_offset_px, row[5] as f32 / 32.0);
            pen += row[2];
        }
    }
    #[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
    fn retained(runs: &[LayoutRun], origin: Point) -> Scene {
        let mut scene = Scene::new(Size::new(512.0, 192.0));
        for run in runs {
            scene.push(Primitive::PositionedText {
                run: Arc::new(run.clone()),
                origin,
                color: Color::rgb(0.0, 0.0, 0.0),
            });
        }
        scene
    }
    fn direct(runs: &[LayoutRun], origin: Point, system: &dyn TextSystem) -> Scene {
        let mut scene = Scene::new(Size::new(512.0, 192.0));
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        for run in runs {
            let result = place_slug_run(
                system,
                &mut cache,
                run,
                1.0,
                1.0,
                [origin.x, origin.y],
                Color::rgb(0.0, 0.0, 0.0),
            );
            // Measurement runs still contain verified spaces. Never repair
            // anything else; compare all visible origins independently below.
            assert!(result
                .bitmap_fallback
                .iter()
                .all(|g| g.cluster < SOURCE.chars().count() as u32
                    && SOURCE.chars().nth(g.cluster as usize) == Some(' ')));
            for glyph in result.glyphs {
                scene.push(Primitive::SlugGlyph(glyph));
            }
        }
        scene
    }
    #[test]
    fn measured_actual_ligature_and_mark_runs_match_independent_oracle() {
        for &(data, oracle) in FONTS {
            let (system, spec) = setup(data);
            for n in 1..=15 {
                let bridge =
                    prepare_latin_text(system.clone(), SOURCE, &spec, None, None, cap(n)).unwrap();
                let layout = bridge.layout().measured();
                assert_geometry(layout, data, oracle);
                assert_eq!(bridge.layout().source_ranges()[1], (2..5, 1..4));
                assert_eq!(bridge.layout().source_ranges()[9], (16..20, 14..16));
                let origin = Point::new(16.0, 40.0);
                let actual = direct(&layout.runs, origin, &*system);
                let expected: Vec<_> = reference(data, &spec, oracle)
                    .iter()
                    .map(|r| [origin.x + r.origin_x_px, origin.y + r.line_y_baseline_px])
                    .collect();
                let origins = |s: Scene| {
                    s.primitives
                        .iter()
                        .filter_map(|p| {
                            if let Primitive::SlugGlyph(g) = p {
                                Some(g.origin_px)
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                };
                assert_eq!(origins(actual), expected);
                // Independent checks also catch invisible and index-only bugs.
                for mutation in 0..2 {
                    let mut wrong = layout.runs.clone();
                    if mutation == 0 {
                        wrong
                            .last_mut()
                            .unwrap()
                            .glyphs
                            .last_mut()
                            .unwrap()
                            .x_advance_px += 1.0;
                    } else {
                        wrong[0].glyphs[0].cluster += 1;
                    }
                    let wrong = TextLayout::from_runs(wrong, &spec);
                    assert!(
                        std::panic::catch_unwind(|| assert_geometry(&wrong, data, oracle)).is_err()
                    );
                }
            }
        }
    }

    #[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
    #[test]
    fn actual_shaped_measurement_retained_and_direct_readbacks() {
        use crate::shaped_frame::assert_same_frame;
        let (host, mut renderer) = super::gpu::host();
        let origin = Point::new(16.0, 40.0);
        for &(data, oracle) in FONTS {
            let (system, spec) = setup(data);
            let reference = reference(data, &spec, oracle);
            let pixels = super::gpu::draw(
                &host,
                &mut renderer,
                &retained(&reference, origin),
                &*system,
            );
            assert!(pixels.iter().step_by(4).filter(|&&c| c < 240).count() > 200);
            for n in 1..=15 {
                let bridge =
                    prepare_latin_text(system.clone(), SOURCE, &spec, None, None, cap(n)).unwrap();
                let layout = bridge.layout().measured();
                assert_geometry(layout, data, oracle);
                let scene = bridge
                    .scene(origin, Size::new(512.0, 192.0), Color::rgb(0.0, 0.0, 0.0))
                    .unwrap();
                assert_same_frame(
                    &pixels,
                    &super::gpu::draw(&host, &mut renderer, &scene, bridge.system()),
                );
                assert_same_frame(
                    &pixels,
                    &super::gpu::draw(
                        &host,
                        &mut renderer,
                        &direct(&layout.runs, origin, &*system),
                        &*system,
                    ),
                );
                for factor in [0.0, -1.0, 2.0] {
                    let mut wrong = layout.runs.clone();
                    for g in wrong.iter_mut().flat_map(|r| &mut r.glyphs) {
                        g.x_offset_px *= factor;
                        g.y_offset_px *= factor;
                    }
                    for scene in [retained(&wrong, origin), direct(&wrong, origin, &*system)] {
                        assert_ne!(
                            pixels,
                            super::gpu::draw(&host, &mut renderer, &scene, &*system),
                            "offset factor {factor} cap {n}"
                        );
                    }
                }
                let mut wrong = layout.runs.clone();
                wrong
                    .last_mut()
                    .unwrap()
                    .glyphs
                    .last_mut()
                    .unwrap()
                    .x_advance_px += 1.0;
                assert_same_frame(
                    &pixels,
                    &super::gpu::draw(&host, &mut renderer, &retained(&wrong, origin), &*system),
                );
                assert_eq!(
                    TextLayout::from_runs(wrong, &spec).logical_width_px,
                    layout.logical_width_px + 1.0
                );
                assert_ne!(
                    pixels,
                    super::gpu::draw(
                        &host,
                        &mut renderer,
                        &retained(&system.layout(SOURCE, &spec, None), origin),
                        &*system
                    )
                );
            }
        }
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
mod gpu {
    use super::*;
    use mikui_graphics::render::{
        embedded::{EmbeddedColorSpace, EmbeddedRenderer},
        offscreen::OffscreenRenderer,
    };
    use mikui_graphics::{Primitive, Scene};
    pub fn host() -> (OffscreenRenderer, EmbeddedRenderer) {
        #[cfg(target_os = "macos")]
        let backend = wgpu::Backends::METAL;
        #[cfg(not(target_os = "macos"))]
        let backend = wgpu::Backends::VULKAN;
        let host =
            OffscreenRenderer::with_backends(backend, 512, 192).expect("real adapter required");
        #[cfg(target_os = "macos")]
        assert_eq!(host.adapter_info().backend, wgpu::Backend::Metal);
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(host.adapter_info().backend, wgpu::Backend::Vulkan);
            assert_eq!(host.adapter_info().device_type, wgpu::DeviceType::Cpu);
        }
        eprintln!("Latin bridge adapter: {:?}", host.adapter_info());
        let renderer = EmbeddedRenderer::new(
            host.device(),
            host.format(),
            EmbeddedColorSpace::EncodedUnorm,
        );
        (host, renderer)
    }
    pub fn draw(
        host: &OffscreenRenderer,
        renderer: &mut EmbeddedRenderer,
        scene: &Scene,
        system: &dyn TextSystem,
    ) -> Vec<u8> {
        host.clear(wgpu::Color::WHITE);
        let mut encoder = host.device().create_command_encoder(&Default::default());
        renderer.render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            host.view(),
            (512, 192),
            scene,
            system,
        );
        host.queue().submit([encoder.finish()]);
        host.read_rgba().unwrap()
    }
    #[test]
    fn bitmap_remains_visible_with_shaping_gate_in_both_renderer_feature_lanes() {
        let (host, mut renderer) = host();
        let (system, spec) = setup(FONTS[0].0);
        #[cfg(not(feature = "slug"))]
        assert!(matches!(
            prepare_latin_text(system.clone(), SOURCE, &spec, None, None, cap(2)),
            Err(LatinTextError::Renderer)
        ));
        let _ = spec;
        let runs = system.layout("bitmap fi", &LayoutSpec::default(), None);
        let mut scene = Scene::new(Size::new(512.0, 192.0));
        for run in runs {
            scene.push(Primitive::PositionedText {
                run: Arc::new(run),
                origin: Point::new(16.0, 40.0),
                color: Color::rgb(0.0, 0.0, 0.0),
            });
        }
        let pixels = draw(&host, &mut renderer, &scene, &*system);
        assert!(pixels.iter().step_by(4).filter(|&&c| c < 240).count() > 40);
    }
}
