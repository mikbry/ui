//! Linear-space blending GPU acceptance tests (#135).
//!
//! These run through #106's surfaceless [`OffscreenRenderer`] (Vulkan/Lavapipe,
//! CPU adapter), whose target is `Rgba8Unorm` — the same linear
//! [`INTERMEDIATE_FORMAT`](super::INTERMEDIATE_FORMAT) the windowed renderer
//! composites into. They drive the **real** UI pipeline
//! ([`build_ui_pipeline`](super::build_ui_pipeline)) + the real per-vertex
//! linearization ([`gui_vertices`](super::gui_vertices)) and read back raw
//! bytes, proving two halves of the gamma-correct contract:
//!
//! 1. authored sRGB-perceptual colors are linearized before they reach the
//!    linear target (an sRGB `0.5` gray stores as ~`0.214`, byte ~55 — NOT the
//!    byte 128 that un-linearized/sRGB-space compositing produced pre-Sprint-8),
//! 2. alpha blending composites in linear light (white at 50% over black is the
//!    linear midpoint, byte ~128).
//!
//! The windowed present pass (linear→sRGB encode to the swapchain) has no
//! offscreen surface to target, so it is covered by naga validation
//! (`present_wgsl_parses_and_validates`) + the deferred operator smoke, not here.

use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

use super::offscreen::OffscreenRenderer;
use super::{build_ui_pipeline, gui_vertices, GuiTriangle, INTERMEDIATE_FORMAT};
use crate::scene::{NodeTransform, Scene, Shadow};
use crate::tessellation::tessellate_scene;
use crate::types::{Color, CornerRadii, Point, Rect, Size};

const W: u32 = 32;
const H: u32 = 32;

/// Provision the #106 harness and assert the Vulkan + CPU adapter contract.
fn harness() -> OffscreenRenderer {
    let renderer = OffscreenRenderer::new(W, H)
        .expect("offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner");
    let info = renderer.adapter_info();
    eprintln!(
        "linear-blend offscreen adapter: name={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    assert_eq!(info.backend, wgpu::Backend::Vulkan);
    assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    // The harness target must be the linear format the windowed renderer blends
    // in, or the readback bytes wouldn't reflect the linear pipeline.
    assert_eq!(renderer.format(), INTERMEDIATE_FORMAT);
    renderer
}

/// Draw one full-viewport quad of `fill` over `clear` through the real UI
/// pipeline, then read back the center pixel's RGBA bytes.
fn render_center_pixel(clear: wgpu::Color, fill: Color) -> [u8; 4] {
    // Two triangles covering the whole 32×32 target, authored in logical pixels.
    let quad = [
        GuiTriangle::solid(
            [
                Point::new(0.0, 0.0),
                Point::new(W as f32, 0.0),
                Point::new(0.0, H as f32),
            ],
            fill,
        ),
        GuiTriangle::solid(
            [
                Point::new(W as f32, 0.0),
                Point::new(W as f32, H as f32),
                Point::new(0.0, H as f32),
            ],
            fill,
        ),
    ];
    pixel(&render_triangles(clear, &quad), W / 2, H / 2)
}

fn render_triangles(clear: wgpu::Color, triangles: &[GuiTriangle]) -> Vec<u8> {
    let renderer = harness();
    let pipeline = build_ui_pipeline(renderer.device(), INTERMEDIATE_FORMAT, 1, "fs_ui_triangles");
    let vertices = gui_vertices(triangles, W as f32, H as f32, None);
    let buffer = renderer
        .device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("linear-blend test vertices"),
            contents: cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("linear-blend test encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("linear-blend test pass"),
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
        pass.set_pipeline(&pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..vertices.len() as u32, 0..1);
    }
    renderer.queue().submit(Some(encoder.finish()));

    renderer.read_rgba().expect("readback must succeed")
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let index = ((y * W + x) * 4) as usize;
    pixels[index..index + 4].try_into().unwrap()
}

fn render_tessellated_shadow(clear: wgpu::Color, alpha: f32, opacity: f32) -> Vec<u8> {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    scene.push_transform(NodeTransform {
        pivot: Point::new(0.0, 0.0),
        rotation: 0.0,
        scale: 1.0,
        opacity,
    });
    scene.shadow(Shadow {
        rect: Rect::new(Point::new(10.0, 9.0), Size::new(12.0, 12.0)),
        blur_radius: 16.0,
        spread: -1.0,
        color: Color::rgba(0.0, 0.0, 0.0, alpha),
        corner_radii: CornerRadii::all(4.0),
        offset_x: 0.0,
        offset_y: 0.0,
    });
    scene.pop_transform();
    render_triangles(clear, &tessellate_scene(&scene))
}

#[test]
fn faint_tessellated_shadow_survives_unorm_blending() {
    let frame = render_tessellated_shadow(wgpu::Color::WHITE, 0.02, 1.0);
    let center = pixel(&frame, 15, 12)[0];
    let halo = pixel(&frame, 15, 4)[0];
    assert_eq!(pixel(&frame, 15, 31), [255; 4]);
    // Effective alpha 0.02 * 0.6 darkens white by about three bytes.
    assert!(center.abs_diff(252) <= 1, "center byte: {center}");
    assert!(center < halo && halo < 255, "halo byte: {halo}");
}

#[test]
fn tessellated_shadow_applies_transform_opacity_once() {
    let frame = render_tessellated_shadow(wgpu::Color::TRANSPARENT, 1.0, 0.5);
    let center = pixel(&frame, 15, 12)[3];
    let halo = pixel(&frame, 15, 4)[3];
    assert_eq!(pixel(&frame, 15, 31), [0; 4]);
    // Alpha 0.6 * 0.5 = 0.30 at the center, and half that in this band.
    assert!(center.abs_diff(77) <= 1, "center alpha byte: {center}");
    assert!(halo.abs_diff(38) <= 1, "halo alpha byte: {halo}");
}

#[test]
fn scaled_tessellated_shadow_keeps_its_outer_aa_fringe() {
    // Both silhouettes start at x=8.9 after scaling. The outermost blur
    // band extends 10.5 local units, so offset the blurred rect by that much.
    for (blur_radius, offset_x, expected_alpha) in [(0.0, 0.0, 15), (16.0, 10.5, 2)] {
        let mut scene = Scene::new(Size::new(W as f32, H as f32));
        scene.push_transform(NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale: 0.25,
            opacity: 1.0,
        });
        scene.shadow(Shadow {
            rect: Rect::new(Point::new(35.6, 24.0), Size::new(64.0, 64.0)),
            blur_radius,
            spread: 0.0,
            color: Color::rgb(0.0, 0.0, 0.0),
            corner_radii: CornerRadii::all(8.0),
            offset_x,
            offset_y: 0.0,
        });
        scene.pop_transform();
        let frame = render_triangles(wgpu::Color::TRANSPARENT, &tessellate_scene(&scene));

        assert_eq!(pixel(&frame, 7, 14), [0; 4], "blur radius {blur_radius}");
        let fringe = pixel(&frame, 8, 14)[3];
        // The x=8.5 sample gets 10% coverage. One blend at alpha 0.6
        // (zero blur) or 0.6 / 8 (outer band) gives the expected byte.
        assert!(
            fringe.abs_diff(expected_alpha) <= 1,
            "blur radius {blur_radius}: expected fringe alpha {expected_alpha}, got {fringe}"
        );
    }
}

#[test]
fn authored_srgb_gray_is_linearized_into_the_target() {
    // sRGB 0.5 → linear ~0.214 → byte ~55. The pre-Sprint-8 bug (compositing
    // the un-linearized 0.5 straight into the target) would have produced ~128.
    let px = render_center_pixel(wgpu::Color::BLACK, Color::from_srgb(0.5, 0.5, 0.5));
    for &c in &px[..3] {
        assert!(
            (50..=60).contains(&c),
            "sRGB 0.5 must linearize to ~55, got {c} (128 would mean sRGB-space compositing)"
        );
    }
    assert_eq!(px[3], 255, "opaque quad stays opaque");
}

#[test]
fn alpha_blend_composites_in_linear_light() {
    // White (linear 1.0) at 50% alpha over black: linear midpoint 0.5 → byte
    // ~128. Proves the blend equation runs on linear values in the linear
    // intermediate, not on sRGB-encoded framebuffer bytes.
    let px = render_center_pixel(wgpu::Color::BLACK, Color::from_srgb_a(1.0, 1.0, 1.0, 0.5));
    for &c in &px[..3] {
        assert!(
            (123..=132).contains(&c),
            "white@50% over black must be the linear midpoint ~128, got {c}"
        );
    }
}

/// #558 vibrancy review round 2, Finding 1: translucent content drawn over
/// a *transparent* clear must not pick up any of the clear's own RGB, even
/// when that RGB is a theme's ordinary opaque color (e.g. light-theme
/// white) with its alpha forced to `0.0` for vibrancy. The two tests above
/// only ever clear to `wgpu::Color::BLACK` — RGB `0` either way, so they
/// can't tell a correctly premultiplied clear apart from the old, buggy
/// "theme RGB, alpha 0" one (both give RGB `0`). This test clears to a
/// *non-zero*-RGB color at alpha `0`, which only the fix
/// ([`super::premultiply_clear`]) forces to real `(0,0,0,0)`.
#[test]
fn translucent_draw_over_transparent_clear_is_not_contaminated_by_clear_rgb() {
    // `premultiply_clear`'s own contract: light-theme white, alpha forced
    // to 0 for vibrancy, must premultiply down to a real (0,0,0,0) clear —
    // exactly what `Renderer::set_clear_color` does before this ever
    // reaches a real render pass.
    let clear = {
        let [r, g, b, a] = super::premultiply_clear(1.0, 1.0, 1.0, 0.0, true);
        wgpu::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: a as f64,
        }
    };
    assert_eq!(
        clear,
        wgpu::Color::TRANSPARENT,
        "sanity: the clear itself must be real zero"
    );

    // 50%-opacity black over that clear: the *old* bug (clearing to
    // "white, alpha 0" unpremultiplied) would blend this to mid-gray at
    // ~50% coverage (`out.rgb = 0*0.5 + white*0.5 = 0.5`, byte ~188 once
    // sRGB-encoded) instead of real black at 50% coverage.
    let px = render_center_pixel(clear, Color::from_srgb_a(0.0, 0.0, 0.0, 0.5));
    for &c in &px[..3] {
        assert_eq!(c, 0, "black at 50% coverage over a transparent clear must read back RGB 0, not a fraction of the clear's un-premultiplied color");
    }
    assert!(
        (123..=132).contains(&px[3]),
        "50% coverage must read back alpha ~128, got {}",
        px[3]
    );

    // The premultiplied-alpha invariant `premultiply_clear`'s doc relies
    // on for its induction argument: every channel's RGB byte must never
    // exceed the pixel's own alpha byte. A contaminated blend (RGB bleeding
    // in from a nonzero-RGB/zero-alpha clear) is exactly the kind of bug
    // that violates this on partially-covered pixels.
    for &c in &px[..3] {
        assert!(
            c <= px[3],
            "premultiplied invariant violated: channel {c} > alpha {}",
            px[3]
        );
    }
}
