//! #230: resource accounting proofs, isolated from draw preparation.

use super::*;
use crate::render::shadow::{shadow_vertices_for_range, ShadowVertex};
use crate::{Color, CornerRadii, Point, Primitive, Rect, Shadow, Size};

fn shadow() -> Shadow {
    Shadow {
        rect: Rect::new(Point::new(32.0, 32.0), Size::new(64.0, 64.0)),
        blur_radius: 8.0,
        spread: 0.0,
        color: Color::rgba(1.0, 1.0, 1.0, 1.0),
        corner_radii: CornerRadii::all(0.0),
        offset_x: 0.0,
        offset_y: 0.0,
    }
}

#[test]
fn shadow_vertex_payload_is_separate_from_triangle_payload() {
    let primitives = [Primitive::Shadow(shadow()), Primitive::Shadow(shadow())];
    let vertices = shadow_vertices_for_range(&primitives, 1920.0, 1080.0, 1.0, None);
    assert_eq!(
        build_render_commands(&primitives, classify_primitive),
        vec![RenderCommand::Shadow(0..2)],
    );
    assert_eq!(std::mem::size_of::<ShadowVertex>(), 68);
    assert_eq!(vertices.len(), 12);
    assert_eq!(std::mem::size_of_val(vertices.as_slice()), 816);
    println!(
        "shadow_budget_proof mode=cpu_payload shadows=2 triangle_bytes=0 shadow_payload_bytes=816"
    );
}

/// A separate GPU lane: no backdrop, text, shared fixture or font changes.
/// Run with `--features gpu-tests`, on Metal (macOS) or Vulkan (elsewhere).
#[cfg(feature = "gpu-tests")]
#[test]
fn shadow_vertex_accounting_tracks_allocations_and_resets() {
    use crate::render::offscreen::OffscreenRenderer;
    use mikui_text::BitmapTextSystem;

    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backend, 1920, 1080)
        .expect("shadow accounting proof requires an offscreen adapter");
    let device = host.device();
    let queue = host.queue();
    let mut embedded = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
    let text = BitmapTextSystem::new();
    let mut scene = Scene::new(Size::new(1920.0, 1080.0));
    scene.shadow(shadow());
    // A clip boundary forces two draw buffers, proving that the counter
    // sums every run instead of keeping only the final buffer's size.
    scene.push_clip(Rect::new(Point::new(0.0, 0.0), scene.viewport));
    scene.shadow(shadow());
    scene.pop_clip();
    assert_eq!(embedded.last_frame_shadow_vertex_bytes(), 0);

    // Measure the real buffer helper's allocation, not an assumed stride.
    let vertices = shadow_vertices_for_range(&scene.primitives, 1920.0, 1080.0, 1.0, None);
    let buffer = shadow_vertex_buffer(device, &vertices).expect("nonempty shadow vertices");
    let allocated = buffer.size();
    assert_eq!(allocated, 816);
    drop(buffer);

    // Cold and unchanged warm frames each allocate the same payload. This
    // counter describes one frame, never an accumulation across frames.
    for frame in 0..2 {
        host.clear(wgpu::Color::BLACK);
        let mut encoder = device.create_command_encoder(&Default::default());
        embedded.render_into(
            device,
            queue,
            &mut encoder,
            host.view(),
            (1920, 1080),
            &scene,
            &text,
        );
        queue.submit([encoder.finish()]);
        let rgba = host.read_rgba().expect("shadow proof readback");
        let center = (64 * 1920 + 64) * 4;
        assert!(rgba[center] > 200, "the shadow must actually draw");
        assert_eq!(embedded.last_frame_ui_vertex_bytes(), 0);
        assert_eq!(embedded.last_frame_shadow_vertex_bytes(), allocated);
        #[cfg(feature = "slug")]
        {
            assert_eq!(embedded.last_frame_slug_bytes(), 0);
            assert_eq!(embedded.last_frame_slug_geometry_resident_bytes(), 0);
        }
        println!(
            "shadow_budget_proof mode=offscreen backend={:?} frame={frame} triangle_bytes=0 shadow_vertex_bytes={allocated}",
            host.adapter_info().backend
        );
    }

    let empty = Scene::new(scene.viewport);
    let mut encoder = device.create_command_encoder(&Default::default());
    embedded.render_into(
        device,
        queue,
        &mut encoder,
        host.view(),
        (1920, 1080),
        &empty,
        &text,
    );
    assert_eq!(embedded.last_frame_shadow_vertex_bytes(), 0);
}
