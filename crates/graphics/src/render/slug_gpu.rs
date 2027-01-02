//! Offscreen GPU acceptance tests for the Slug lane (#66).
//!
//! These run through #106's surfaceless [`OffscreenRenderer`] (Vulkan/Lavapipe,
//! CPU adapter) and contain **no TTF/font parser** — every glyph is a
//! hand-authored curve/band record (font parsing + fixtures are #67). They
//! prove:
//!
//! - the Slug pipeline builds and rasterizes hand-authored records into an
//!   offscreen target with a calibrated nonzero changed-pixel count vs a
//!   clear-only baseline,
//! - overlapping UI and Slug commands composite in `Scene::primitives` order —
//!   the later command wins the overlap region, in both orders,
//! - the adapter runs on #106's asserted Vulkan + CPU contract,
//! - and frame timing is reported diagnostically (not a pass/fail gate).

use std::sync::Arc;
use std::time::Instant;

use mikui_vector::Vec2;
use mikui_vector2d_wgpu::{
    BandRange, FillRule, GlyphBounds, PlacedSlugGlyph, SlugAdapter, SlugCurve, SlugGlyph,
};

use super::offscreen::{OffscreenRenderer, BYTES_PER_PIXEL};

const W: u32 = 64;
const H: u32 = 64;

/// Provision the #106 harness and assert the Vulkan + CPU adapter contract.
/// Adapter/device unavailability fails the test (no silent skip).
fn harness() -> OffscreenRenderer {
    let renderer = OffscreenRenderer::new(W, H)
        .expect("offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner");
    let info = renderer.adapter_info();
    eprintln!(
        "slug offscreen adapter: name={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    assert_eq!(
        info.backend,
        wgpu::Backend::Vulkan,
        "Slug GPU tests must select the Vulkan backend (#106 contract)"
    );
    assert_eq!(
        info.device_type,
        wgpu::DeviceType::Cpu,
        "Slug GPU tests must run on a CPU (Lavapipe) adapter (#106 contract)"
    );
    renderer
}

/// A hand-authored filled square glyph, font units y-up, bounds (0,0)-(100,100).
///
/// The four edges are stored as line records (duplicated-endpoint sentinel).
/// The two horizontal edges (bottom, top) are axis-parallel to a horizontal
/// scan ray, so they are excluded from the horizontal band; it lists only the
/// two vertical edges, exactly what the encoder would emit. Symmetrically,
/// the two vertical edges (right, left) are axis-parallel to a vertical scan
/// ray and excluded from the vertical band, which lists the two horizontal
/// edges (#157 Phase 1: both bands are real inputs to the dual-ray shader,
/// so a hand-authored fixture must supply both, matching what
/// `encode_slug_glyph` would produce for this shape). A ray cast through any
/// interior sample crosses both of its axis's bounding edges → coverage 1.
fn square_glyph() -> Arc<SlugGlyph> {
    let line = |p0: Vec2, p2: Vec2| SlugCurve { p0, p1: p2, p2 };
    Arc::new(SlugGlyph {
        revision: 1,
        fill_rule: FillRule::NonZero,
        bounds: GlyphBounds {
            x_min: 0.0,
            y_min: 0.0,
            x_max: 100.0,
            y_max: 100.0,
        },
        curves: vec![
            line(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0)), // 0: bottom (horizontal)
            line(Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0)), // 1: right (vertical)
            line(Vec2::new(100.0, 100.0), Vec2::new(0.0, 100.0)), // 2: top (horizontal)
            line(Vec2::new(0.0, 100.0), Vec2::new(0.0, 0.0)), // 3: left (vertical)
        ],
        // One full-height row listing the two vertical edges, descending max-x
        // (both endpoints at x=100 and x=0 respectively — curve 1 first).
        horizontal_bands: vec![BandRange {
            lower: 0.0,
            upper: 100.0,
            first_curve: 0,
            curve_count: 2,
        }],
        horizontal_curve_indices: vec![1, 3],
        // One full-width column listing the two horizontal edges, descending
        // max-y (curve 2 at y=100 before curve 0 at y=0).
        vertical_bands: vec![BandRange {
            lower: 0.0,
            upper: 100.0,
            first_curve: 0,
            curve_count: 2,
        }],
        vertical_curve_indices: vec![2, 0],
    })
}

/// Place the square so it lands at screen x∈[7,57], y∈[7,57] in the 64×64
/// target: scale 0.5 px/unit, pen origin at the glyph's bottom-left.
fn placed_square(color: [f32; 4]) -> PlacedSlugGlyph {
    PlacedSlugGlyph {
        blob: square_glyph(),
        origin_px: [7.0, 57.0],
        scale_px_per_unit: 0.5,
        color,
        // Hand-authored fixture, not text — opts out of the Phase 3
        // small-text baseline snap.
        cap_height_px: f32::INFINITY,
        snap_pen_x: false,
        snap_baseline: false,
        rotation: 0.0,
    }
}

/// Clear `renderer`'s target to `clear`, optionally draw a solid-red fullscreen
/// quad and the Slug glyph in the requested order, submit, and read back RGBA.
fn render_pixels(
    renderer: &OffscreenRenderer,
    adapter: &SlugAdapter,
    glyphs: &[PlacedSlugGlyph],
    draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
    clear: wgpu::Color,
) -> Vec<u8> {
    let prepared = adapter.prepare(
        renderer.device(),
        renderer.queue(),
        [W as f32, H as f32],
        1.0,
        glyphs,
    );
    renderer.queue().submit([record_slug_draw(
        renderer,
        adapter,
        prepared.as_ref(),
        draw,
        clear,
    )]);
    renderer.read_rgba().expect("readback must succeed")
}

fn record_slug_draw(
    renderer: &OffscreenRenderer,
    adapter: &SlugAdapter,
    prepared: Option<&mikui_vector2d_wgpu::PreparedSlug>,
    draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
    clear: wgpu::Color,
) -> wgpu::CommandBuffer {
    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("slug test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("slug test pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: renderer.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let draw_slug = |pass: &mut wgpu::RenderPass<'_>| {
            if let Some(prepared) = prepared {
                adapter.draw(pass, prepared);
            }
        };
        // The caller decides the draw order; `draw_slug` is the Slug command.
        draw(&mut pass);
        draw_slug(&mut pass);
    }
    encoder.finish()
}

#[test]
fn resident_slug_geometry_survives_eviction_with_submitted_and_recorded_draws() {
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
    let prepare = |glyphs: &[PlacedSlugGlyph]| {
        adapter
            .prepare(
                renderer.device(),
                renderer.queue(),
                [W as f32, H as f32],
                1.0,
                glyphs,
            )
            .unwrap()
    };
    let green = placed_square([0.0, 1.0, 0.0, 1.0]);
    let cold = prepare(&[green.clone(), green.clone()]);
    assert_eq!(cold.geometry_uploaded_bytes(), 4 * 24 + 2 * 16 + 4 * 4);
    assert_eq!(cold.instance_count(), 2);
    let warm = prepare(std::slice::from_ref(&green));
    assert_eq!(warm.geometry_uploaded_bytes(), 0);

    let record = |prepared: &mikui_vector2d_wgpu::PreparedSlug| {
        record_slug_draw(
            &renderer,
            &adapter,
            Some(prepared),
            |_| {},
            wgpu::Color::BLACK,
        )
    };
    let recorded = record(&cold);
    renderer.queue().submit([record(&warm)]);
    drop((cold, warm));

    let mut blue = placed_square([0.0, 0.0, 1.0, 1.0]);
    let blob = Arc::make_mut(&mut blue.blob);
    // Keep the referenced curves, but narrow their footprint and fill all
    // curve slots so this prepare must replace the original arena.
    for curve in &mut blob.curves {
        for point in [&mut curve.p0, &mut curve.p1, &mut curve.p2] {
            point.x *= 0.25;
        }
    }
    blob.curves.resize(8192, blob.curves[0]);
    let replacement = prepare(&[blue.clone(), blue.clone()]);
    let stats = adapter.geometry_cache_stats();
    assert_eq!(stats.gpu_evictions, 1);
    assert_eq!(stats.gpu_entries, 1);
    assert_eq!(stats.gpu_allocated_bytes, 896 * 1024);
    assert!(stats.gpu_used_bytes <= stats.gpu_allocated_bytes);
    assert_eq!(replacement.geometry_uploaded_bytes(), stats.gpu_used_bytes);
    assert_eq!(
        texel(&renderer.read_rgba().unwrap(), 32, 32),
        [0, 255, 0, 255]
    );

    renderer.queue().submit([recorded]);
    assert_eq!(
        texel(&renderer.read_rgba().unwrap(), 32, 32),
        [0, 255, 0, 255]
    );

    let mut oversized = blue.clone();
    let blob = Arc::make_mut(&mut oversized.blob);
    blob.curves.resize(8 * 8192 + 1, blob.curves[0]);
    let fallback = prepare(&[oversized.clone(), oversized]);
    assert_eq!(
        fallback.geometry_uploaded_bytes(),
        stats.gpu_used_bytes + (8 * 8192 + 1 - 8192) * 24
    );
    assert_eq!(adapter.geometry_cache_stats(), stats);
    renderer.queue().submit([record(&fallback)]);
    let fallback_pixels = renderer.read_rgba().unwrap();

    renderer.queue().submit([record(&replacement)]);
    let pixels = renderer.read_rgba().unwrap();
    assert_eq!(pixels, fallback_pixels);
    assert_eq!(texel(&pixels, 12, 32), [0, 0, 255, 255]);
    assert_eq!(texel(&pixels, 32, 32), [0, 0, 0, 255]);
    assert_eq!(prepare(&[blue]).geometry_uploaded_bytes(), 0);
}

#[test]
fn dropped_preparations_charge_arena_rollovers_until_submission_completes() {
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
    let prepare = |curves, mut glyph: PlacedSlugGlyph| {
        let blob = Arc::make_mut(&mut glyph.blob);
        blob.curves.resize(curves, blob.curves[0]);
        adapter
            .prepare(
                renderer.device(),
                renderer.queue(),
                [W as f32, H as f32],
                1.0,
                &[glyph],
            )
            .unwrap()
    };
    let green = [0.0, 1.0, 0.0, 1.0];
    assert_eq!(
        prepare(8192, placed_square(green)).resident_geometry_arena(),
        Some((0, 448 * 1024))
    );
    assert_eq!(
        prepare(16384, placed_square(green)).resident_geometry_arena(),
        Some((1, 896 * 1024))
    );
    for _ in 0..4 {
        let fallback = prepare(16384, placed_square(green));
        assert_eq!(fallback.resident_geometry_arena(), None);
        drop(fallback);
    }
    assert_eq!(adapter.geometry_cache_stats().gpu_evictions, 1);

    let fallback = prepare(16384, placed_square(green));
    let recorded = record_slug_draw(
        &renderer,
        &adapter,
        Some(&fallback),
        |_| {},
        wgpu::Color::BLACK,
    );
    drop(fallback);
    renderer.queue().submit([recorded]);
    assert_eq!(
        texel(&renderer.read_rgba().unwrap(), 32, 32),
        [0, 255, 0, 255]
    );
    assert_eq!(
        prepare(16384, placed_square(green)).resident_geometry_arena(),
        Some((2, 1792 * 1024))
    );
}

/// A bar of `width` px in a box of 8 px at `x`, with `curves` curve records.
fn strip(curves: usize, x: f32, width: u32, color: [f32; 4]) -> PlacedSlugGlyph {
    let mut glyph = placed_square(color);
    let blob = Arc::make_mut(&mut glyph.blob);
    for curve in &mut blob.curves {
        for point in [&mut curve.p0, &mut curve.p1, &mut curve.p2] {
            // 100 units wide, at half a pixel for each unit.
            point.x *= width as f32 * 0.02;
        }
    }
    blob.bounds.x_max = 16.0;
    blob.curves.resize(curves, blob.curves[0]);
    glyph.origin_px[0] = x;
    glyph
}

/// Prepare each batch on its own, draw them all in one pass, and wait until the
/// device is done. Returns the geometry bytes uploaded by the whole frame.
fn draw_batches(
    renderer: &OffscreenRenderer,
    adapter: &SlugAdapter,
    batches: &[PlacedSlugGlyph],
) -> u64 {
    let prepared: Vec<_> = batches
        .iter()
        .map(|glyph| {
            adapter
                .prepare(
                    renderer.device(),
                    renderer.queue(),
                    [W as f32, H as f32],
                    1.0,
                    std::slice::from_ref(glyph),
                )
                .unwrap()
        })
        .collect();
    renderer.queue().submit([record_slug_draw(
        renderer,
        adapter,
        None,
        |pass| {
            for draw in &prepared {
                adapter.draw(pass, draw);
            }
        },
        wgpu::Color::BLACK,
    )]);
    renderer
        .device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the device must finish the frame");
    prepared
        .iter()
        .map(|draw| draw.geometry_uploaded_bytes())
        .sum()
}

#[test]
fn batches_that_only_fit_alone_stay_resident_after_the_arena_grows() {
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
        [0, 255, 255, 255],
    ];
    // Five batches of 6,000 curves: 30,000 together, 8,192 in the first arena.
    let batches: Vec<_> = (0..)
        .zip(colors)
        .map(|(i, color)| {
            let color = color.map(|channel| f32::from(channel) / 255.0);
            // A width of its own, so a wrong offset shows.
            strip(6000, 2.0 + 12.0 * i as f32, 3 + i, color)
        })
        .collect();

    assert!(draw_batches(&renderer, &adapter, &batches) > 0);
    for _ in 0..2 {
        draw_batches(&renderer, &adapter, &batches);
    }
    assert_eq!(
        draw_batches(&renderer, &adapter, &batches),
        0,
        "the fourth frame must upload no geometry"
    );
    let pixels = renderer.read_rgba().unwrap();
    for (i, color) in (0..).zip(colors) {
        let edge = 2 + 12 * i + 3 + i;
        assert_eq!(texel(&pixels, edge - 1, 32), color, "batch {i}");
        assert_eq!(texel(&pixels, edge, 32), [0, 0, 0, 255], "past batch {i}");
    }
    assert_eq!(
        adapter.geometry_cache_stats().gpu_allocated_bytes,
        4 * 448 * 1024
    );
}

#[test]
fn a_large_batch_is_resident_under_the_arena_limit_and_transient_over_it() {
    let renderer = harness();
    let green = [0.0, 1.0, 0.0, 1.0];
    let prepare = |adapter: &SlugAdapter, glyph: &PlacedSlugGlyph| {
        adapter
            .prepare(
                renderer.device(),
                renderer.queue(),
                [W as f32, H as f32],
                1.0,
                std::slice::from_ref(glyph),
            )
            .unwrap()
    };
    let large = strip(20000, 2.0, 8, green);

    // As the first batch of an adapter, and after a small one.
    for small_first in [false, true] {
        let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
        if small_first {
            prepare(&adapter, &placed_square(green));
        }
        let cold = prepare(&adapter, &large);
        assert!(cold.geometry_uploaded_bytes() > 0);
        assert_eq!(
            cold.resident_geometry_arena(),
            Some((u64::from(small_first), 4 * 448 * 1024))
        );
        assert_eq!(prepare(&adapter, &large).geometry_uploaded_bytes(), 0);
    }

    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
    prepare(&adapter, &placed_square(green));
    let stats = adapter.geometry_cache_stats();
    let over = strip(8 * 8192 + 1, 30.0, 8, green);
    for _ in 0..2 {
        let draw = prepare(&adapter, &over);
        assert!(draw.geometry_uploaded_bytes() > 0);
        assert_eq!(draw.resident_geometry_arena(), None);
    }
    assert_eq!(adapter.geometry_cache_stats(), stats);
    draw_batches(&renderer, &adapter, std::slice::from_ref(&over));
    let pixels = renderer.read_rgba().unwrap();
    assert_eq!(texel(&pixels, 34, 32), [0, 255, 0, 255]);
    assert_eq!(texel(&pixels, 12, 32), [0, 0, 0, 255]);
}

#[test]
fn an_arena_replaced_for_its_entry_count_keeps_its_size() {
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
    // One curve and one band each, so the entry limit of 4,096 is reached
    // while every stream of the arena still has room.
    let mut one_curve = square_glyph();
    let blob = Arc::make_mut(&mut one_curve);
    blob.curves.truncate(1);
    blob.horizontal_curve_indices = vec![0];
    blob.vertical_curve_indices.clear();
    blob.horizontal_bands[0].curve_count = 1;
    blob.vertical_bands.clear();
    let glyphs: Vec<_> = (0..4097)
        .map(|_| PlacedSlugGlyph {
            blob: Arc::new((*one_curve).clone()),
            ..placed_square([1.0; 4])
        })
        .collect();
    for (range, arena) in [(0..4096, 0), (4096..4097, 1)] {
        let draw = adapter
            .prepare(
                renderer.device(),
                renderer.queue(),
                [W as f32, H as f32],
                1.0,
                &glyphs[range],
            )
            .unwrap();
        assert_eq!(draw.resident_geometry_arena(), Some((arena, 448 * 1024)));
    }
}

/// Number of texels that differ between two equal-length RGBA byte buffers.
fn changed_pixels(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(BYTES_PER_PIXEL as usize)
        .zip(b.chunks_exact(BYTES_PER_PIXEL as usize))
        .filter(|(x, y)| x != y)
        .count()
}

/// Linear index of the first byte of texel (x, y).
fn texel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * BYTES_PER_PIXEL) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

/// A solid-red fullscreen-triangle pipeline standing in for the UI/bitmap lane.
fn solid_red_pipeline(renderer: &OffscreenRenderer) -> wgpu::RenderPipeline {
    let shader = renderer
        .device()
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("slug test solid"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
                @vertex
                fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
                    var p = array<vec2<f32>, 3>(
                        vec2<f32>(-1.0, -1.0),
                        vec2<f32>( 3.0, -1.0),
                        vec2<f32>(-1.0,  3.0),
                    );
                    return vec4<f32>(p[vi], 0.0, 1.0);
                }
                @fragment
                fn fs() -> @location(0) vec4<f32> {
                    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
                }
                "#
                .into(),
            ),
        });
    let layout = renderer
        .device()
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("slug test solid layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
    renderer
        .device()
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("slug test solid pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: renderer.format(),
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

#[test]
fn slug_pipeline_renders_handauthored_glyph_with_calibrated_changed_pixels() {
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);

    // Baseline: clear to black, no glyph.
    let baseline = render_pixels(&renderer, &adapter, &[], |_| {}, wgpu::Color::BLACK);

    // Draw the hand-authored square in green.
    let start = Instant::now();
    let drawn = render_pixels(
        &renderer,
        &adapter,
        &[placed_square([0.0, 1.0, 0.0, 1.0])],
        |_| {},
        wgpu::Color::BLACK,
    );
    eprintln!(
        "slug frame timing (diagnostic, not a gate): {:?} for a {}x{} target",
        start.elapsed(),
        W,
        H
    );

    let changed = changed_pixels(&baseline, &drawn);
    // The square spans ~50×50 px; require a calibrated floor well below the
    // 2500-px ideal (AA-eroded edges + conservative margin) but far above zero.
    assert!(
        changed > 1500,
        "hand-authored Slug glyph must change a calibrated number of pixels; got {changed}"
    );
    assert!(
        changed < (W * H) as usize,
        "the glyph must not cover the entire target; got {changed}"
    );

    // A texel deep inside the square must be solidly green.
    assert_eq!(
        texel(&drawn, 32, 32),
        [0, 255, 0, 255],
        "interior of the Slug square must be fully covered green"
    );
    // A corner texel well outside the square must remain the black clear.
    assert_eq!(
        texel(&drawn, 1, 1),
        [0, 0, 0, 255],
        "outside the glyph quad must stay the clear color"
    );
}

#[test]
fn overlapping_ui_and_slug_respect_command_order_both_ways() {
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
    let solid = solid_red_pipeline(&renderer);

    // Order A: UI (red, fills target) first, then the green Slug glyph → the
    // glyph wins its region.
    let ui_then_slug = render_pixels(
        &renderer,
        &adapter,
        &[placed_square([0.0, 1.0, 0.0, 1.0])],
        |pass| {
            pass.set_pipeline(&solid);
            pass.draw(0..3, 0..1);
        },
        wgpu::Color::BLACK,
    );

    // Order B: the green Slug glyph first, then UI red fills the target → the
    // UI fill wins the same region. `render_pixels` always draws the Slug
    // command last, so to put UI last we draw it *inside* a second pass run
    // with no Slug glyph and a red clear-equivalent fill ordering swap.
    let slug_then_ui = {
        let prepared = adapter
            .prepare(
                renderer.device(),
                renderer.queue(),
                [W as f32, H as f32],
                1.0,
                &[placed_square([0.0, 1.0, 0.0, 1.0])],
            )
            .expect("glyph prepares");
        let mut encoder =
            renderer
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("slug-then-ui encoder"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("slug-then-ui pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: renderer.view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // Slug first, UI red second.
            adapter.draw(&mut pass, &prepared);
            pass.set_pipeline(&solid);
            pass.draw(0..3, 0..1);
        }
        renderer.queue().submit(Some(encoder.finish()));
        renderer.read_rgba().expect("readback")
    };

    // Inside the glyph (texel 32,32) the later command must win in each order.
    assert_eq!(
        texel(&ui_then_slug, 32, 32),
        [0, 255, 0, 255],
        "UI-then-Slug: the Slug glyph (drawn later) must win the overlap"
    );
    assert_eq!(
        texel(&slug_then_ui, 32, 32),
        [255, 0, 0, 255],
        "Slug-then-UI: the UI fill (drawn later) must win the overlap"
    );
    assert_ne!(
        texel(&ui_then_slug, 32, 32),
        texel(&slug_then_ui, 32, 32),
        "command order must change the overlap winner"
    );
}

/// Cross-lane integration test (#139, Sprint 7 #67/#120 pattern applied to the
/// VectorPath lane): a real `Scene` carrying both a `Primitive::VectorPath`
/// and a `Primitive::SlugGlyph`, routed through the real
/// `build_render_commands`/`classify_primitive` seam and the production
/// `scene_slug_glyphs`/`scene_vector_paths`/`vector_path_paints` collectors —
/// not the raw adapter calls the other tests in this file use. Both
/// primitives paint the identical screen-space square so the overlap region
/// unambiguously shows which one composited last, exercising the same
/// later-wins invariant `overlapping_ui_and_slug_respect_command_order_both_ways`
/// proves for the UI/Slug pair, now proven across two distinct Slug-pipeline
/// lanes (`SlugGlyphs`, `VectorPath`) in both scene orders.
#[test]
fn vector_path_and_slug_glyph_compose_in_scene_order_through_render_commands() {
    use crate::render_command::{build_render_commands, classify_primitive, RenderCommand};
    use crate::types::{Color, Primitive, Scene, Size};
    use mikui_vector2d_wgpu::{Bounds, FillRule, PathCommand, VectorPath};

    let square_path = || crate::types::PlacedVectorPath {
        path: Arc::new(VectorPath::new(
            vec![
                PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                PathCommand::LineTo(Vec2::new(100.0, 0.0)),
                PathCommand::LineTo(Vec2::new(100.0, 100.0)),
                PathCommand::LineTo(Vec2::new(0.0, 100.0)),
                PathCommand::Close,
            ],
            FillRule::NonZero,
            Bounds::new(Vec2::ZERO, Vec2::ZERO),
        )),
        stroke: None,
        stroke_color: Color::rgba(0.0, 0.0, 0.0, 1.0),
        fill_color: Some(Color::rgba(0.0, 0.0, 1.0, 1.0)),
        // Same placement as `placed_square` so the two shapes fully overlap.
        origin_px: [7.0, 57.0],
        scale_px_per_unit: 0.5,
    };

    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);

    let render_scene = |primitives: [Primitive; 2], warm: bool| -> Vec<u8> {
        let mut scene = Scene::new(Size::new(W as f32, H as f32));
        for primitive in primitives {
            scene.push(primitive);
        }
        let commands = build_render_commands(&scene.primitives, classify_primitive);
        assert_eq!(
            commands.len(),
            2,
            "two adjacent distinct lanes must not coalesce"
        );

        let mut prepared_in_order = Vec::new();
        for command in &commands {
            let range = command.primitives();
            match command {
                RenderCommand::SlugGlyphs(_) => {
                    let glyphs = super::scene_slug_glyphs(&scene.primitives[range], None);
                    if let Some(prepared) = adapter.prepare(
                        renderer.device(),
                        renderer.queue(),
                        [W as f32, H as f32],
                        1.0,
                        &glyphs,
                    ) {
                        prepared_in_order.push(prepared);
                    }
                }
                RenderCommand::VectorPath(_) => {
                    let paths = super::scene_vector_paths(&scene.primitives[range]);
                    let (paints, rotation) = super::vector_path_paints(&paths, None);
                    if let Some(prepared) = adapter.prepare_rotated_path_paints(
                        renderer.device(),
                        renderer.queue(),
                        [W as f32, H as f32],
                        1.0,
                        &paints,
                        rotation,
                    ) {
                        prepared_in_order.push(prepared);
                    }
                }
                RenderCommand::UiTriangles(_)
                | RenderCommand::BitmapText(_)
                | RenderCommand::Backdrop(_)
                | RenderCommand::Image(_)
                | RenderCommand::Shadow(_)
                | RenderCommand::Clip(_)
                | RenderCommand::Transform(_)
                | RenderCommand::Layer(_)
                | RenderCommand::Scrim(_) => {
                    panic!("test scene carries only Slug-pipeline primitives");
                }
            }
        }

        for prepared in &prepared_in_order {
            assert_eq!(prepared.geometry_uploaded_bytes() == 0, warm);
        }

        let mut encoder =
            renderer
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("cross-lane test encoder"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cross-lane test pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: renderer.view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // Draw each prepared command in scene order within one pass — the
            // same invariant `Renderer::render` relies on.
            for prepared in &prepared_in_order {
                adapter.draw(&mut pass, prepared);
            }
        }
        renderer.queue().submit(Some(encoder.finish()));
        renderer.read_rgba().expect("readback must succeed")
    };

    // Order A: VectorPath (blue) first, SlugGlyph (green) second → green wins.
    let glyph = placed_square([0.0, 1.0, 0.0, 1.0]);
    let vp_then_slug = render_scene(
        [
            Primitive::VectorPath(square_path()),
            Primitive::SlugGlyph(glyph.clone()),
        ],
        false,
    );
    // Order B: SlugGlyph (green) first, VectorPath (blue) second → blue wins.
    let slug_then_vp = render_scene(
        [
            Primitive::SlugGlyph(glyph.clone()),
            Primitive::VectorPath(square_path()),
        ],
        true,
    );

    assert_eq!(
        texel(&vp_then_slug, 32, 32),
        [0, 255, 0, 255],
        "VectorPath-then-SlugGlyph: the glyph (drawn later) must win the overlap"
    );
    assert_eq!(
        texel(&slug_then_vp, 32, 32),
        [0, 0, 255, 255],
        "SlugGlyph-then-VectorPath: the vector path (drawn later) must win the overlap"
    );
    assert_ne!(
        texel(&vp_then_slug, 32, 32),
        texel(&slug_then_vp, 32, 32),
        "scene order must change the overlap winner"
    );
}

#[test]
fn slug_adapter_builds_on_the_vulkan_cpu_contract() {
    // The harness asserts the #106 Vulkan + CPU contract; building the Slug
    // pipeline against that device proves the adapter provisions there.
    let renderer = harness();
    let _adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
}

/// Render `placed_square` with `cap_height_px: 12.0` (below
/// `SMALL_TEXT_CAP_HEIGHT_PX`) at the given pen Y and `device_pixel_ratio`,
/// through the real `SlugAdapter::prepare`/`draw` path — no test-local math,
/// only the production `pack` codepath.
fn render_small_text_at(
    renderer: &OffscreenRenderer,
    adapter: &SlugAdapter,
    origin_y: f32,
    device_pixel_ratio: f32,
) -> Vec<u8> {
    let placed = PlacedSlugGlyph {
        blob: square_glyph(),
        origin_px: [7.0, origin_y],
        scale_px_per_unit: 0.5,
        color: [0.0, 1.0, 0.0, 1.0],
        cap_height_px: 12.0,
        snap_pen_x: false,
        snap_baseline: false,
        rotation: 0.0,
    };
    let prepared = adapter.prepare(
        renderer.device(),
        renderer.queue(),
        [W as f32, H as f32],
        device_pixel_ratio,
        &[placed],
    );
    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("small-text snap test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("small-text snap test pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: renderer.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(prepared) = prepared.as_ref() {
            adapter.draw(&mut pass, prepared);
        }
    }
    renderer.queue().submit(Some(encoder.finish()));
    renderer.read_rgba().expect("readback must succeed")
}

#[test]
fn small_text_snap_reaches_real_pixels_at_a_fractional_device_pixel_ratio() {
    // dame-rubric.md § Phase 3 (N), and Codex round 1 of the Phase 3 PR
    // review: the piecewise-constancy unit tests on `snap_to_physical_pixel`
    // and on `pack`'s `GpuGlyph` output prove the *math*; this proves the
    // snap actually reaches rendered pixels through the real
    // `SlugAdapter::prepare`/`draw` path, at a fractional DPR (1.5x) —
    // exactly the case Codex flagged (an earlier revision baked a stale DPR
    // into the baseline before the real per-frame value was known).
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), renderer.format(), 1);
    let device_pixel_ratio = 1.5f32;

    // At 1.5x DPR, snap_to_physical_pixel(v, 1.5) = round(v*1.5)/1.5:
    // 57.0 and 57.4 both round to physical row 86 (57.333...); 57.7 rounds to
    // physical row 87 (58.0) — a real cell boundary crossing.
    let same_cell_a = render_small_text_at(&renderer, &adapter, 57.0, device_pixel_ratio);
    let same_cell_b = render_small_text_at(&renderer, &adapter, 57.4, device_pixel_ratio);
    assert_eq!(
        same_cell_a, same_cell_b,
        "two pen positions in the same physical-pixel cell must render byte-identical \
         once the small-text snap is applied"
    );

    let other_cell = render_small_text_at(&renderer, &adapter, 57.7, device_pixel_ratio);
    assert_ne!(
        same_cell_a, other_cell,
        "crossing the physical-pixel cell boundary must change the render"
    );
}
