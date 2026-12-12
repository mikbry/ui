//! Cross-consumer GPU acceptance test for the `dot` atom's circle (#142,
//! Sprint 8 Wave 2 — "the killer Sprint 8 demo primitive"). Same dual gate as
//! [`super::slug_gpu`] (`gpu-tests` + `slug`, run on #106's Vulkan/Lavapipe
//! harness).
//!
//! This drives the **real** pipeline on both sides of the #142 comparison:
//!
//! - **vector**: the real `dot()`, compiled with `slug`, emits a
//!   `Primitive::VectorPath` circle. This test lowers it through the exact
//!   scene-level seam the windowed renderer uses
//!   ([`scene_vector_paths`](super::scene_vector_paths) +
//!   [`vector_path_paints`](super::vector_path_paints)) and draws it with the
//!   real [`SlugAdapter`].
//! - **triangulated**: the exact v0.10.0 quad `dot()` emits *off* the `slug`
//!   feature — a `Quad` with `corner_radii` set to the full radius. Since
//!   #212, the native tessellator rounds that corner geometrically (first a
//!   many-sided faceted polygon, then — since #496 — one bounding-box quad
//!   clipped by an analytic per-fragment SDF test), not the plain square it
//!   used to be. Hand-built here because this test binary is compiled
//!   *with* `slug`, so the real `dot()` only ever gives this test the
//!   vector arm. Tessellated with the real
//!   [`tessellate_scene`](crate::tessellate_scene) and drawn with the real
//!   [`build_ui_pipeline`](super::build_ui_pipeline).
//!
//! The acceptance criterion (pre-#212) was that the vector circle is a true
//! round shape with per-fragment AA coverage at its boundary, while the
//! triangulated fallback is visibly polygonal (here: literally square).
//! #212 made the triangulated fallback round its corners too, and #496 gave
//! it the same per-fragment analytic AA coverage the vector lane already
//! had — the two lanes now agree geometrically *and* in anti-aliasing
//! quality at this radius (4px), modulo the small remaining differences a
//! box-SDF circle approximation and a Slug glyph-coverage circle can still
//! have at a boundary this tight.

use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

use mikui_vector2d_wgpu::SlugAdapter;

use super::offscreen::OffscreenRenderer;
use super::{
    build_ui_pipeline, gui_vertices, scene_vector_paths, vector_path_paints, INTERMEDIATE_FORMAT,
};
use crate::components::dot;
use crate::theme::{DotSize, DotVariant, WgpuTheme};
use crate::types::{Color, CornerRadii, DotAnimation, Point, Quad, Rect, Scene, Size, Stroke};

const W: u32 = 32;
const H: u32 = 32;
/// `DotSize::Md`'s radius — issue #142's "typical dot radii".
const RADIUS: f32 = 4.0;
const CENTER: f32 = 16.0;

fn harness() -> OffscreenRenderer {
    let renderer = OffscreenRenderer::new(W, H)
        .expect("offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner");
    let info = renderer.adapter_info();
    eprintln!(
        "dot vector-vs-triangulated offscreen adapter: name={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    assert_eq!(
        info.backend,
        wgpu::Backend::Vulkan,
        "harness must select the Vulkan backend"
    );
    assert_eq!(
        info.device_type,
        wgpu::DeviceType::Cpu,
        "CI harness must run on a CPU (Lavapipe) adapter"
    );
    renderer
}

/// The real `dot()` scene (compiled with `slug`): one `Primitive::VectorPath`
/// circle, `RADIUS` px, centred at `(CENTER, CENTER)`.
fn vector_scene() -> Scene {
    let theme = WgpuTheme::default();
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    dot(
        &mut scene,
        Point::new(CENTER, CENTER),
        DotVariant::Ok,
        DotSize::Md,
        false,
        DotAnimation::None,
        &theme,
    );
    scene
}

/// The exact v0.10.0 quad `dot()` emits off the `slug` feature — hand-built
/// here since this test binary only ever compiles the vector arm of `dot()`
/// (see the module docs).
fn triangulated_scene() -> Scene {
    let theme = WgpuTheme::default();
    let fill = theme.dot_style(DotVariant::Ok, DotSize::Md).fill;
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    let origin = Point::new(CENTER - RADIUS, CENTER - RADIUS);
    scene.quad(Quad {
        rect: Rect::new(origin, Size::new(RADIUS * 2.0, RADIUS * 2.0)),
        fill,
        corner_radii: CornerRadii::all(RADIUS),
        stroke: None,
    });
    scene
}

/// Draw `scene`'s vector paths through the real Slug adapter (the same
/// lowering + draw path the windowed renderer's `VectorPath` render command
/// uses) and read back the full RGBA target, cleared to opaque black first.
fn render_vector(scene: &Scene) -> Vec<u8> {
    let renderer = harness();
    let adapter = SlugAdapter::new(renderer.device(), INTERMEDIATE_FORMAT, 1);
    let paths = scene_vector_paths(&scene.primitives);
    let (paints, _) = vector_path_paints(&paths, None);
    let prepared = adapter
        .prepare_path_paints(
            renderer.device(),
            renderer.queue(),
            [W as f32, H as f32],
            1.0,
            &paints,
        )
        .expect("the dot's vector circle must produce drawable geometry");

    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("dot vector test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dot vector test pass"),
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
        adapter.draw(&mut pass, &prepared);
    }
    renderer.queue().submit(Some(encoder.finish()));
    renderer.read_rgba().expect("vector readback must succeed")
}

/// Draw `scene`'s quads through the real UI pipeline and read back the full
/// RGBA target, cleared to opaque black first.
fn render_triangulated(scene: &Scene) -> Vec<u8> {
    let renderer = harness();
    let pipeline = build_ui_pipeline(renderer.device(), INTERMEDIATE_FORMAT, 1, "fs_ui_triangles");
    let triangles = crate::tessellate_scene(scene);
    let vertices = gui_vertices(&triangles, W as f32, H as f32, None);
    let buffer = renderer
        .device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("dot triangulated test vertices"),
            contents: cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("dot triangulated test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dot triangulated test pass"),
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
        pass.set_pipeline(&pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..vertices.len() as u32, 0..1);
    }
    renderer.queue().submit(Some(encoder.finish()));
    renderer
        .read_rgba()
        .expect("triangulated readback must succeed")
}

fn pixel(buf: &[u8], x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * W + x) * 4) as usize;
    [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
}

/// True once a channel has visibly moved off the opaque-black clear.
fn is_drawn(px: [u8; 4]) -> bool {
    px[0] > 2 || px[1] > 2 || px[2] > 2
}

/// The green channel at the shape's own centre pixel — the "fully covered"
/// reference value each test below normalizes against. Asserted `> 10` at
/// every call site so a pipeline that silently drew nothing (empty geometry,
/// a `None` lane) fails loudly instead of making every other check in this
/// file vacuously pass.
fn full_coverage_green(buf: &[u8]) -> f32 {
    let g = pixel(buf, CENTER as u32, CENTER as u32)[1];
    assert!(
        g > 10,
        "the shape's own centre must be solidly filled, got green={g}"
    );
    g as f32
}

#[test]
fn dot_vector_vs_triangulated_diagonal_corner() {
    // Pre-#212 this probe distinguished the two lanes: the triangulated
    // quad was a plain square, so this point (inside the square's bounding
    // box but outside the circle) was filled on the square and excluded by
    // the circle. Since #212 the triangulated quad's full-radius corners
    // facet into a 32-gon that, at this radius (4px) and segment count,
    // excludes this same point too — `0.875 * RADIUS` on both axes puts it
    // ~0.95px outside RADIUS, far past the faceted polygon's sub-pixel
    // (~0.02px) deviation from a true circle. Kept as a regression guard:
    // the "rounded" corner must actually exclude this point on *both*
    // lanes, not silently stay square on one of them.
    let offset = (RADIUS * 0.875) as u32;
    let cx = CENTER as u32 + offset;
    let cy = CENTER as u32 + offset;

    let triangulated = render_triangulated(&triangulated_scene());
    let vector = render_vector(&vector_scene());

    // Rule out a trivial pass from nothing having rendered at all.
    full_coverage_green(&triangulated);
    full_coverage_green(&vector);

    assert!(
        !is_drawn(pixel(&triangulated, cx, cy)),
        "the triangulated lane's rounded corner (#212) must exclude this point, \
         the same as the circle it now approximates"
    );
    assert!(
        !is_drawn(pixel(&vector, cx, cy)),
        "the circle must NOT cover its bounding square's corner — a vector \
         circle has no visible facets/vertices there"
    );
}

#[test]
fn dot_vector_vs_triangulated_boundary_antialiasing() {
    // Whole-image scan rather than one hand-picked boundary pixel: at
    // RADIUS=4 and an integer centre, any single axis-aligned sample point
    // risks landing exactly on a dilated-quad texel edge (coverage 0 or 1,
    // no partial fragment) — fragile. Scanning the full target instead counts
    // every texel with *partial* coverage (strictly between background and
    // the shape's own full-coverage value), which must be nonzero around
    // both lanes' curved boundary since #496 — the triangulated quad's
    // rounded corner now clips through `ui_triangles.wgsl`'s analytic SDF
    // coverage test, the same conceptual technique the vector lane's Slug
    // coverage pipeline already used, rather than #212's flat-color faceted
    // polygon (which had zero partial-coverage texels; that was the #496
    // bug this test now guards against regressing to).
    let vector = render_vector(&vector_scene());
    let triangulated = render_triangulated(&triangulated_scene());

    let vector_full = full_coverage_green(&vector);
    let triangulated_full = full_coverage_green(&triangulated);

    let partial_count = |buf: &[u8], full: f32| -> u32 {
        (0..W)
            .flat_map(|x| (0..H).map(move |y| (x, y)))
            .filter(|&(x, y)| {
                let g = pixel(buf, x, y)[1] as f32;
                g > 2.0 && g < full - 2.0
            })
            .count() as u32
    };

    let vector_partial = partial_count(&vector, vector_full);
    let triangulated_partial = partial_count(&triangulated, triangulated_full);

    assert!(
        vector_partial >= 4,
        "the circle boundary must show several partial-coverage \
         (anti-aliased) texels around its curved edge, got {vector_partial}"
    );
    assert!(
        triangulated_partial >= 4,
        "#496: the triangulated quad's rounded corner must now show several \
         partial-coverage (analytic-AA) texels too, got {triangulated_partial}"
    );
}

#[test]
fn dot_vector_vs_triangulated_coverage_area() {
    // Integrated coverage (each texel's green channel as a fraction of the
    // shape's own full-coverage value), not a binary "is it drawn" pixel
    // count — a binary count folds the whole AA fringe ring into the
    // measured area, which would overshoot the ~0.97 ratio expected below
    // (see the comment past the `coverage_area` calls), and more so the
    // smaller the radius (the fringe is a larger share of a small circle's
    // area).
    let vector = render_vector(&vector_scene());
    let triangulated = render_triangulated(&triangulated_scene());

    let vector_full = full_coverage_green(&vector);
    let triangulated_full = full_coverage_green(&triangulated);

    let coverage_area = |buf: &[u8], full: f32| -> f32 {
        (0..W)
            .flat_map(|x| (0..H).map(move |y| (x, y)))
            .map(|(x, y)| (pixel(buf, x, y)[1] as f32 / full).min(1.0))
            .sum()
    };

    let vector_area = coverage_area(&vector, vector_full);
    let triangulated_area = coverage_area(&triangulated, triangulated_full);

    // Pre-#212 the triangulated quad was a plain (2*RADIUS)^2 = 64 px^2
    // square and the circle's pi*RADIUS^2 ~= 50.3 px^2 area gave a ratio of
    // pi/4 ~= 0.785. Since #212 the triangulated quad's full-radius corners
    // make it a 32-gon inscribed in that same circle, and since #496 its
    // boundary gets the same analytic per-fragment AA coverage the vector
    // lane's Slug pipeline already had — so both areas should now track
    // each other closely (ratio ~1.0), with only a small residual gap from
    // the box-SDF circle approximation vs. the Slug glyph-coverage circle,
    // hence the still-generous (not tight-analytic) band below.
    let ratio = vector_area / triangulated_area;
    assert!(
        (0.8..=1.25).contains(&ratio),
        "integrated-coverage area ratio (vector/triangulated) should track \
         ~1.0 now both lanes approximate the same circle, got {ratio} \
         (vector_area={vector_area}, triangulated_area={triangulated_area})"
    );
}

#[test]
fn rounded_quad_opaque_fill_with_identical_color_border_matches_plain_fill() {
    // #502 review round 2: a rounded `Quad`'s fill and stroke must
    // composite as ONE shape, not two separately-blended draws — two
    // independently alpha-blended draws that each run their own outer-edge
    // coverage test against the exact same contour double-count a shared
    // ~50%-coverage fringe pixel (combining to ~75% coverage, not 50%),
    // visibly thickening/darkening a bordered rounded corner even when the
    // border is the exact same color as the fill. With an *opaque* fill and
    // an opaque, identical-color border, the combined shape is
    // mathematically indistinguishable from the fill alone at every pixel
    // (mixing an opaque color with itself is a no-op) — so this renders
    // both and requires a pixel-perfect (modulo float/8-bit roundoff) match
    // everywhere, not just outside the border's own band, which a
    // double-composited outer edge would fail.
    let color = Color::rgb(0.2, 0.6, 0.9);
    let rect = Rect::new(
        Point::new(CENTER - RADIUS, CENTER - RADIUS),
        Size::new(RADIUS * 2.0, RADIUS * 2.0),
    );
    let radii = CornerRadii::all(RADIUS);

    let mut plain_scene = Scene::new(Size::new(W as f32, H as f32));
    plain_scene.quad(Quad {
        rect,
        fill: color,
        corner_radii: radii,
        stroke: None,
    });

    let mut bordered_scene = Scene::new(Size::new(W as f32, H as f32));
    bordered_scene.quad(Quad {
        rect,
        fill: color,
        corner_radii: radii,
        stroke: Some(Stroke { color, width: 1.5 }),
    });

    let plain = render_triangulated(&plain_scene);
    let bordered = render_triangulated(&bordered_scene);

    full_coverage_green(&plain);
    full_coverage_green(&bordered);

    for x in 0..W {
        for y in 0..H {
            let p = pixel(&plain, x, y);
            let b = pixel(&bordered, x, y);
            for channel in 0..4 {
                assert!(
                    (i32::from(p[channel]) - i32::from(b[channel])).abs() <= 1,
                    "pixel ({x}, {y}) channel {channel} differs: plain={p:?} \
                     bordered={b:?} — an identical-color opaque border must not \
                     change the rendered shape at all, but a double-composited \
                     outer edge would"
                );
            }
        }
    }
}
