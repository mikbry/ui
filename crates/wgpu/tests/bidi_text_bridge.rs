//! Guarded #812 planner -> retained measure/paint, independent pinned oracles.
#![cfg(feature = "opentype-shaping")]

use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::{CompositeTextSystem, LayoutSpec, TextSystem};
use mikui_wgpu::bidi_text::{prepare_bidi_text, BidiTextError};
use mikui_wgpu::latin_text::LatinTextError;
#[cfg(any(
    feature = "slug",
    all(feature = "gpu-tests", not(target_arch = "wasm32"))
))]
use mikui_wgpu::{Color, Primitive, Scene};
use mikui_wgpu::{Point, Rect, Size};
use std::sync::Arc;

const FONT: &[u8] = include_bytes!("../../text/tests/fixtures/amiri/Amiri-Regular.ttf");
const MIXED: &str = "éffi (سَلَام) 12 z";
#[cfg(feature = "slug")]
const CASES: &[(&str, &str)] = &[
    (
        MIXED,
        include_str!("../../text/tests/fixtures/amiri/mixed.shaping.txt"),
    ),
    (
        "س(ب) 12 z",
        include_str!("../../text/tests/fixtures/amiri/mirrored.shaping.txt"),
    ),
];
fn setup(size: f32) -> (Arc<CompositeTextSystem>, LayoutSpec, mikui_text::FontId) {
    let mut system = CompositeTextSystem::new();
    // Deliberately different first face and metrics; no Latin fragment escapes
    // when Arabic makes Lato fail the whole-input contract.
    let lato = system
        .register_sfnt_face(
            Arc::from(include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    let font_id = system.register_sfnt_face(Arc::from(FONT), 0).unwrap();
    (
        Arc::new(system),
        LayoutSpec {
            font_id,
            font_size_px: size,
            line_height_px: 80.0,
            ..Default::default()
        },
        lato,
    )
}

#[test]
fn guarded_refusal_preserves_original_source_registry_and_bitmap_degradation() {
    let (system, spec, lato) = setup(23.0);
    let revision = system.font_registry_revision();
    let before = system.layout(MIXED, &spec, Some(40.0));
    let auto = ParagraphDirection::Auto;
    assert!(matches!(
        prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            None,
            Some(Rect::new(Point::new(0.0, 0.0), Size::new(10000.0, 10000.0))),
            &[spec.font_id],
            auto
        ),
        Err(BidiTextError::Paint(LatinTextError::Clipping))
    ));
    #[cfg(not(feature = "slug"))]
    assert!(matches!(
        prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            None,
            None,
            &[spec.font_id],
            auto
        ),
        Err(BidiTextError::Paint(LatinTextError::Renderer))
    ));
    #[cfg(feature = "slug")]
    {
        assert!(
            prepare_bidi_text(system.clone(), MIXED, &spec, None, None, &[lato], auto).is_err()
        );
        for source in [
            "aאבz",
            "a🦀z",
            "ب\u{200d}ت",
            "ب\u{200f}ت",
            "a\tb",
            "a\u{064e}",
            "ب\u{301}",
            "a\nz",
            "a\n",
            "",
            "\u{2067}\u{2069}",
            " ",
            "a\u{a0}",
        ] {
            assert!(
                prepare_bidi_text(
                    system.clone(),
                    source,
                    &spec,
                    None,
                    None,
                    &[spec.font_id],
                    auto
                )
                .is_err(),
                "{source:?}"
            );
        }
        assert!(prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            Some(10000.0),
            None,
            &[spec.font_id],
            auto
        )
        .is_err());
        let bridge = prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            None,
            None,
            &[lato, spec.font_id],
            auto,
        )
        .unwrap();
        assert!(bridge
            .layout()
            .measured()
            .runs
            .iter()
            .all(|r| r.font_id == spec.font_id));
        assert_eq!(bridge.layout().source(), MIXED);
        for (origin, size) in [
            (Point::new(-100.0, 40.0), Size::new(512.0, 192.0)),
            (Point::new(16.0, -100.0), Size::new(512.0, 192.0)),
            (Point::new(16.0, 40.0), Size::new(40.0, 192.0)),
            (Point::new(16.0, 40.0), Size::new(512.0, 40.0)),
            (Point::new(f32::NAN, 40.0), Size::new(512.0, 192.0)),
        ] {
            assert!(matches!(
                bridge.scene(origin, size, Color::rgb(0.0, 0.0, 0.0)),
                Err(BidiTextError::Paint(LatinTextError::Clipping))
            ));
        }
    }
    let _ = lato;
    assert_eq!(system.layout(MIXED, &spec, Some(40.0)), before);
    assert_eq!(system.font_registry_revision(), revision);
    let bitmap = system.layout(MIXED, &LayoutSpec::default(), None);
    assert!(bitmap
        .iter()
        .all(|r| r.font_id == mikui_text::FontId::BITMAP));
    assert_eq!(
        bitmap.iter().map(|r| r.glyphs.len()).sum::<usize>(),
        MIXED.chars().count()
    );
}

#[cfg(feature = "slug")]
mod shaped {
    use super::*;
    use mikui_text::{GlyphFormat, LayoutGlyph, LayoutRun, TextLayout, TextRenderClass};
    use mikui_vector2d::{SlugBlobCache, SlugConfig};
    use mikui_wgpu::slug_text::place_slug_run;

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
    // Raw pinned SFNT table metrics, independent of the provider/template.
    fn metrics(size: f32) -> (f32, f32, f32) {
        let u16be = |p| u16::from_be_bytes(FONT[p..p + 2].try_into().unwrap());
        let mut hhea = 0;
        let mut head = 0;
        for i in 0..usize::from(u16be(4)) {
            let p = 12 + i * 16;
            let offset = u32::from_be_bytes(FONT[p + 8..p + 12].try_into().unwrap()) as usize;
            match &FONT[p..p + 4] {
                b"hhea" => hhea = offset,
                b"head" => head = offset,
                _ => {}
            }
        }
        assert_ne!(hhea, 0);
        assert_eq!(u16be(head + 18), 1000);
        let scale = size / 1000.0;
        let a = i16::from_be_bytes(FONT[hhea + 4..hhea + 6].try_into().unwrap()) as f32 * scale;
        let d = -(i16::from_be_bytes(FONT[hhea + 6..hhea + 8].try_into().unwrap()) as f32) * scale;
        (a, d, a + (80.0 - a - d) / 2.0)
    }
    fn reference(source: &str, spec: &LayoutSpec, oracle: &str) -> Vec<LayoutRun> {
        let (a, d, baseline) = metrics(spec.font_size_px);
        let scale = spec.font_size_px / 1000.0;
        let mut pen = 0;
        rows(oracle)
            .iter()
            .filter_map(|r| {
                let x = (pen + r[4]) as f32 * scale;
                pen += r[2];
                // HarfBuzz fixture glyph 1 is the verified, inkless U+0020.
                (r[0] != 1).then(|| LayoutRun {
                    font_id: spec.font_id,
                    render_class: TextRenderClass::Slug,
                    font_generation: 0,
                    font_size_px: spec.font_size_px,
                    variations: Default::default(),
                    synthesis_flags: 0,
                    hinting: Default::default(),
                    origin_x_px: x,
                    origin_y_px: 0.0,
                    line_y_baseline_px: baseline - r[5] as f32 * scale,
                    line_ascent_px: a,
                    line_descent_px: d,
                    glyphs: vec![LayoutGlyph {
                        glyph_id: r[0] as u32,
                        x_px: 0.0,
                        y_px: 0.0,
                        x_advance_px: r[2] as f32 * scale,
                        x_offset_px: 0.0,
                        y_offset_px: 0.0,
                        cluster: source[..r[1] as usize].chars().count() as u32,
                        subpixel_variant: 0,
                        format: GlyphFormat::Alpha,
                        fallback_char: None,
                    }],
                })
            })
            .collect()
    }
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.001, "{a} != {b}");
    }
    fn geometry(layout: &TextLayout, source: &str, spec: &LayoutSpec, oracle: &str) {
        let expected = rows(oracle);
        let scale = spec.font_size_px / 1000.0;
        near(
            layout.logical_width_px,
            expected.iter().map(|r| r[2]).sum::<i32>() as f32 * scale,
        );
        assert_eq!(layout.lines.len(), 1);
        near(layout.lines[0].baseline_px, metrics(spec.font_size_px).2);
        let glyphs: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().map(move |g| (r, g)))
            .collect();
        assert_eq!(glyphs.len(), expected.len());
        let mut pen = 0;
        for ((run, g), r) in glyphs.iter().zip(expected) {
            assert_eq!(run.font_id, spec.font_id);
            assert_eq!(g.glyph_id, r[0] as u32);
            assert_eq!(g.cluster, source[..r[1] as usize].chars().count() as u32);
            near(run.origin_x_px + g.x_px, pen as f32 * scale);
            near(g.x_advance_px, r[2] as f32 * scale);
            near(g.x_offset_px, r[4] as f32 * scale);
            near(g.y_offset_px, r[5] as f32 * scale);
            pen += r[2];
        }
    }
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
    fn direct(scene: &Scene, system: &dyn TextSystem) -> Scene {
        let mut out = Scene::new(scene.viewport);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        for p in &scene.primitives {
            let Primitive::PositionedText { run, origin, color } = p else {
                panic!("retained run expected");
            };
            let result = place_slug_run(
                system,
                &mut cache,
                run,
                1.0,
                1.0,
                [origin.x, origin.y],
                *color,
            );
            assert!(
                result.bitmap_fallback.is_empty(),
                "no per-scalar repair may reconstruct shaped clusters"
            );
            for g in result.glyphs {
                out.push(Primitive::SlugGlyph(g));
            }
        }
        out
    }
    fn origins(scene: &Scene) -> Vec<[f32; 2]> {
        scene
            .primitives
            .iter()
            .map(|p| match p {
                Primitive::SlugGlyph(g) => g.origin_px,
                _ => panic!("glyph expected"),
            })
            .collect()
    }
    #[test]
    fn measure_and_actual_slug_placement_match_independent_oracle() {
        for size in [11.0, 23.0, 47.5] {
            let (system, spec, lato) = setup(size);
            for &(source, oracle) in CASES {
                let bridge = prepare_bidi_text(
                    system.clone(),
                    source,
                    &spec,
                    None,
                    None,
                    &[lato, spec.font_id],
                    ParagraphDirection::Auto,
                )
                .unwrap();
                geometry(bridge.layout().measured(), source, &spec, oracle);
                let origin = Point::new(16.0, 40.0);
                let scene = bridge
                    .scene(origin, Size::new(512.0, 192.0), Color::rgb(0.0, 0.0, 0.0))
                    .unwrap();
                let actual = origins(&direct(&scene, bridge.system()));
                let expected = origins(&direct(
                    &retained(&reference(source, &spec, oracle), origin),
                    bridge.system(),
                ));
                assert_eq!(actual.len(), expected.len());
                for (a, e) in actual.iter().zip(expected) {
                    near(a[0], e[0]);
                    near(a[1], e[1]);
                }
                // Scene glyphs preserve their measured identity and logical map.
                let painted: Vec<_> = scene
                    .primitives
                    .iter()
                    .flat_map(|p| match p {
                        Primitive::PositionedText { run, .. } => run.glyphs.iter(),
                        _ => panic!("run expected"),
                    })
                    .collect();
                let measured: Vec<_> = bridge
                    .layout()
                    .measured()
                    .runs
                    .iter()
                    .flat_map(|r| &r.glyphs)
                    .filter(|g| g.glyph_id != 1)
                    .collect();
                assert_eq!(painted, measured);
            }
        }
    }
    #[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
    #[test]
    fn actual_mixed_retained_and_direct_readbacks() {
        let (host, mut renderer) = super::gpu::host();
        let origin = Point::new(16.0, 40.0);
        // Exact binary font scales keep byte-exact pixel parity independent of
        // accumulation roundoff: 1000-unit Amiri at 1/32 and 1/16.
        for size in [31.25, 62.5] {
            let (system, spec, lato) = setup(size);
            for &(source, oracle) in CASES {
                let bridge = prepare_bidi_text(
                    system.clone(),
                    source,
                    &spec,
                    None,
                    None,
                    &[lato, spec.font_id],
                    ParagraphDirection::Auto,
                )
                .unwrap();
                geometry(bridge.layout().measured(), source, &spec, oracle);
                let expected = super::gpu::draw(
                    &host,
                    &mut renderer,
                    &retained(&reference(source, &spec, oracle), origin),
                    &*system,
                );
                assert!(expected.iter().step_by(4).filter(|&&c| c < 240).count() > 70);
                let scene = bridge
                    .scene(origin, Size::new(512.0, 192.0), Color::rgb(0.0, 0.0, 0.0))
                    .unwrap();
                for actual in [&scene, &direct(&scene, bridge.system())] {
                    super::shaped_frame::assert_same_frame(
                        &expected,
                        &super::gpu::draw(&host, &mut renderer, actual, bridge.system()),
                    );
                }
                if source == MIXED {
                    for factor in [0.0, -1.0, 2.0] {
                        let mut wrong = scene.clone();
                        for p in &mut wrong.primitives {
                            if let Primitive::PositionedText { run, .. } = p {
                                for g in &mut Arc::make_mut(run).glyphs {
                                    g.x_offset_px *= factor;
                                    g.y_offset_px *= factor;
                                }
                            }
                        }
                        for actual in [&wrong, &direct(&wrong, bridge.system())] {
                            assert_ne!(
                                expected,
                                super::gpu::draw(&host, &mut renderer, actual, bridge.system()),
                                "offset factor {factor}"
                            );
                        }
                    }
                }
                let mut wrong = scene.clone();
                for p in &mut wrong.primitives {
                    if let Primitive::PositionedText { run, .. } = p {
                        let run = Arc::make_mut(run);
                        let last = run.glyphs.last().unwrap().x_px;
                        for g in &mut run.glyphs {
                            g.x_px = last - g.x_px;
                        }
                    }
                }
                assert_ne!(
                    expected,
                    super::gpu::draw(&host, &mut renderer, &wrong, bridge.system()),
                    "visual order must matter"
                );
                assert_ne!(
                    expected,
                    super::gpu::draw(
                        &host,
                        &mut renderer,
                        &retained(&system.layout(source, &spec, None), origin),
                        &*system
                    )
                );
            }
        }
    }
}

#[cfg(all(feature = "slug", feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "common/shaped_frame.rs"]
mod shaped_frame;

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
mod gpu {
    use super::*;
    use mikui_wgpu::render::{
        embedded::{EmbeddedColorSpace, EmbeddedRenderer},
        offscreen::OffscreenRenderer,
    };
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
        eprintln!("Bidi bridge adapter: {:?}", host.adapter_info());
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
    fn explicit_whole_source_bitmap_degradation_remains_visible_in_both_lanes() {
        let (host, mut renderer) = host();
        let (system, spec, _) = setup(23.0);
        let source = "aאבz bitmap fi"; // unsupported input remains intact for caller degradation
        assert!(prepare_bidi_text(
            system.clone(),
            source,
            &spec,
            None,
            None,
            &[spec.font_id],
            ParagraphDirection::Auto
        )
        .is_err());
        let runs = system.layout(source, &LayoutSpec::default(), None);
        assert_eq!(
            runs.iter().map(|r| r.glyphs.len()).sum::<usize>(),
            source.chars().count()
        );
        let mut scene = Scene::new(Size::new(512.0, 192.0));
        for run in runs {
            assert_eq!(run.font_id, mikui_text::FontId::BITMAP);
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
