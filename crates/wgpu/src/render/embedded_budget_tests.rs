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

#[test]
fn frame_total_counts_references_once_and_excludes_uploads_and_idle_capacity() {
    let memory = EmbeddedFrameMemory {
        triangle_vertex_bytes: 100,
        shadow_vertex_bytes: 408,
        image_vertex_bytes: 264,
        image_texture_allocated_bytes: 8,
        image_texture_referenced_bytes: 24,
        image_cache_bytes: 80,
        clip_mask_bytes: 80,
        noop_clip_mask_bytes: 48,
        used_noop_clip_mask: true,
        slug_draw_bytes: 128,
        slug_geometry_uploaded_bytes: 512,
        slug_geometry_resident_bytes: 4096,
    };
    assert_eq!(memory.transient_buffer_bytes(), 980);
    assert_eq!(memory.ui_gpu_mem_bytes(), 980 + 24 + 48 + 4096);
}

#[cfg(feature = "gpu-tests")]
mod resources {
    use super::*;
    use crate::render::image::{upload_rgba8_srgb, DECODED_TEXTURE_CACHE_CAP};
    use crate::render::offscreen::OffscreenRenderer;
    use crate::types::{ImageEncoding, ImageSource, PlacedImage};
    use mikui_text::BitmapTextSystem;

    fn host() -> OffscreenRenderer {
        let backend = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        OffscreenRenderer::with_backends(backend, 64, 64).expect("offscreen resource accounting")
    }

    fn render(
        host: &OffscreenRenderer,
        renderer: &mut EmbeddedRenderer,
        scene: &Scene,
    ) -> EmbeddedFrameMemory {
        let mut encoder = host.device().create_command_encoder(&Default::default());
        renderer.render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            host.view(),
            (64, 64),
            scene,
            &BitmapTextSystem::new(),
        );
        host.queue().submit([encoder.finish()]);
        renderer.last_frame_memory()
    }

    fn image(source: ImageSource) -> PlacedImage {
        PlacedImage {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0)),
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            corner_radii: CornerRadii::all(0.0),
            source,
        }
    }

    fn png() -> std::sync::Arc<[u8]> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 3, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[255; 24]).unwrap();
        }
        bytes.into()
    }

    #[test]
    fn shared_images_nested_masks_and_empty_frames() {
        let host = host();
        let device = host.device();
        let mut renderer = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
        let initial = renderer.last_frame_memory();
        assert_eq!(
            initial,
            EmbeddedFrameMemory {
                noop_clip_mask_bytes: 48,
                ..Default::default()
            }
        );
        let placed = image(ImageSource::Encoded {
            encoding: ImageEncoding::Png,
            bytes: png(),
            cache_key: 42,
        });
        let vertex_bytes = image_vertex_buffer(device, &placed, 64.0, 64.0, None).size();
        let mut scene = Scene::new(placed.rect.size);
        scene.push_clip_rounded(placed.rect, CornerRadii::all(8.0));
        scene.push(Primitive::Image(placed.clone()));
        scene.push_clip_rounded(placed.rect, CornerRadii::all(4.0));
        scene.push(Primitive::Image(placed));
        scene.pop_clip();
        scene.pop_clip();
        for allocated in [24, 0] {
            host.clear(wgpu::Color::BLACK);
            let m = render(&host, &mut renderer, &scene);
            assert_eq!(m.image_vertex_bytes, 2 * vertex_bytes);
            assert_eq!(m.image_texture_allocated_bytes, allocated);
            assert_eq!(m.image_texture_referenced_bytes, 24);
            assert_eq!(m.image_cache_bytes, 24);
            assert_eq!(m.clip_mask_bytes, (16 + 32) + (16 + 2 * 32));
            assert!(!m.used_noop_clip_mask);
            assert_eq!(m.ui_gpu_mem_bytes(), 2 * vertex_bytes + 24 + 128);
            let pixels = host.read_rgba().unwrap();
            assert_eq!(pixels[0], 0);
            assert_eq!(pixels[(32 * 64 + 32) * 4], 255);
        }
        let idle = render(&host, &mut renderer, &Scene::new(scene.viewport));
        assert_eq!(
            idle,
            EmbeddedFrameMemory {
                image_cache_bytes: 24,
                ..initial
            }
        );
        assert_eq!(idle.ui_gpu_mem_bytes(), 0);
    }

    #[test]
    fn host_images_share_the_noop_mask_and_unresolved_images_allocate_nothing() {
        let host = host();
        let device = host.device();
        let mut renderer = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
        let view = upload_rgba8_srgb(device, host.queue(), 1, 1, &[255; 4]);
        let handle = renderer.register_texture(device, &view);
        let placed = image(ImageSource::Host(handle.0));
        let mut scene = Scene::new(placed.rect.size);
        scene.push(Primitive::Image(placed.clone()));
        scene.push_clip(placed.rect);
        scene.push(Primitive::Image(placed.clone()));
        scene.pop_clip();
        scene.push_clip_rounded(placed.rect, CornerRadii::all(4.0));
        scene.push(Primitive::Image(image(ImageSource::Encoded {
            encoding: ImageEncoding::Png,
            bytes: b"bad png".as_slice().into(),
            cache_key: 1,
        })));
        scene.pop_clip();
        let initial = renderer.last_frame_memory();
        let m = render(&host, &mut renderer, &scene);
        let vertex_bytes = image_vertex_buffer(device, &placed, 64.0, 64.0, None).size();
        assert_eq!(
            m,
            EmbeddedFrameMemory {
                used_noop_clip_mask: true,
                image_vertex_bytes: 2 * vertex_bytes,
                ..initial
            }
        );
        assert_eq!(m.ui_gpu_mem_bytes(), 2 * vertex_bytes + 48);
        renderer.unregister_texture(handle);
        assert_eq!(render(&host, &mut renderer, &scene), initial);
    }

    #[test]
    fn cache_clear_preserves_earlier_references_and_counts_recreated_textures() {
        let host = host();
        let mut renderer =
            EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
        let mut scene = Scene::new(Size::new(64.0, 64.0));
        let bytes = png();
        for cache_key in (0..=DECODED_TEXTURE_CACHE_CAP as u64).chain([0, 0]) {
            scene.push(Primitive::Image(image(ImageSource::Encoded {
                encoding: ImageEncoding::Png,
                bytes: bytes.clone(),
                cache_key,
            })));
        }
        let m = render(&host, &mut renderer, &scene);
        assert_eq!(
            m.image_texture_allocated_bytes,
            (DECODED_TEXTURE_CACHE_CAP as u64 + 2) * 24
        );
        assert_eq!(
            m.image_texture_referenced_bytes,
            m.image_texture_allocated_bytes
        );
        assert_eq!(m.image_cache_bytes, 2 * 24);
    }

    #[cfg(feature = "slug")]
    #[test]
    fn rounded_vector_and_shadow_masks_are_distinct_from_slug_geometry() {
        use crate::theme::{DotSize, DotVariant, WgpuTheme};
        use crate::types::DotAnimation;
        let host = host();
        let mut renderer =
            EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
        let mut scene = Scene::new(Size::new(64.0, 64.0));
        scene.push_clip_rounded(
            Rect::new(Point::new(0.0, 0.0), scene.viewport),
            CornerRadii::all(4.0),
        );
        scene.shadow(shadow());
        crate::components::dot(
            &mut scene,
            Point::new(16.0, 16.0),
            DotVariant::Ok,
            DotSize::Md,
            false,
            DotAnimation::None,
            &WgpuTheme::default(),
        );
        scene.pop_clip();
        for cold in [true, false] {
            let m = render(&host, &mut renderer, &scene);
            assert_eq!(m.clip_mask_bytes, 2 * 48);
            assert!(!m.used_noop_clip_mask);
            assert_eq!(m.shadow_vertex_bytes, 408);
            assert!(m.slug_draw_bytes > 0);
            assert_eq!(m.slug_geometry_uploaded_bytes > 0, cold);
            assert!(m.slug_geometry_resident_bytes > 0);
            assert_eq!(m.slug_draw_bytes, renderer.last_frame_slug_bytes() as u64);
            assert_eq!(
                m.ui_gpu_mem_bytes(),
                96 + 408 + m.slug_draw_bytes + m.slug_geometry_resident_bytes
            );
        }
        let idle = render(&host, &mut renderer, &Scene::new(scene.viewport));
        assert_eq!(idle.ui_gpu_mem_bytes(), 0);
        assert!(renderer.slug_geometry_cache_stats().gpu_allocated_bytes > 0);
    }
}
