//! #230: frame resource accounting and bitmap geometry reuse.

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
        triangle_reused_bytes: 0,
        triangle_cache_bytes: 100,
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

fn bitmap_text(content: &str) -> crate::types::Text {
    crate::types::Text {
        rect: Rect::new(Point::new(4.0, 4.0), Size::new(56.0, 32.0)),
        content: content.into(),
        style: crate::WgpuTheme::dark().text_style(crate::TextVariant::Body),
    }
}

fn bitmap_scene(content: &str) -> Scene {
    let mut scene = Scene::new(Size::new(64.0, 64.0));
    scene.text(bitmap_text(content));
    scene
}

#[test]
fn bitmap_snapshot_bounds_include_all_text_and_markers() {
    let mut scene = bitmap_scene(&"a".repeat(MAX_BITMAP_TEXT_BYTES));
    assert!(TriangleGeometry::eligible(&scene.primitives));
    scene.text(bitmap_text("b"));
    assert!(!TriangleGeometry::eligible(&scene.primitives));
    let mut scene = bitmap_scene("a");
    scene
        .primitives
        .resize(MAX_TRIANGLE_PRIMITIVES, Primitive::PopClip);
    assert!(TriangleGeometry::eligible(&scene.primitives));
    scene.pop_clip();
    assert!(!TriangleGeometry::eligible(&scene.primitives));
}

#[test]
fn bitmap_key_preserves_float_bits_and_rejects_nan() {
    use crate::types::{NodeTransform, Stroke};

    let viewport = Size::new(0.0, 64.0);
    assert!(!viewport.bitmap_key_eq(&Size::new(-0.0, 64.0)));
    let inputs = |value| {
        let mut text = bitmap_text("A");
        text.rect.size.width = value;
        let rect = shadow().rect;
        [
            Primitive::Text(text),
            Primitive::PushClipRounded(rect, CornerRadii::all(value)),
            Primitive::PushTransform(NodeTransform {
                pivot: rect.origin,
                rotation: value,
                scale: 1.0,
                opacity: 1.0,
            }),
            Primitive::Quad(crate::Quad {
                rect,
                fill: shadow().color,
                corner_radii: CornerRadii::all(0.0),
                stroke: Some(Stroke {
                    color: Color::rgb(0.5, 0.5, value),
                    width: 1.0,
                }),
            }),
        ]
    };
    let positive = inputs(0.0);
    let negative = inputs(-0.0);
    assert_eq!(positive, negative); // Public scene equality remains numeric.
    let snapshot = negative.clone().map(Some);
    assert!(TriangleGeometry::matches(&snapshot, &inputs(-0.0)));
    assert!(!TriangleGeometry::matches(&snapshot, &negative[..3]));
    for (a, b) in positive.iter().zip(&negative) {
        assert!(!a.bitmap_key_eq(b));
    }
    for primitive in inputs(f32::NAN) {
        assert!(!primitive.bitmap_key_eq(&primitive));
    }
}

#[cfg(feature = "gpu-tests")]
mod resources {
    use super::*;
    use crate::render::image::{upload_rgba8_srgb, DECODED_TEXTURE_CACHE_CAP};
    use crate::render::offscreen::OffscreenRenderer;
    use crate::types::{ImageEncoding, ImageSource, PlacedImage};
    use mikui_text::{
        BitmapTextSystem, FontId, FontQuery, GlyphCacheKey, GlyphImage, LayoutRun, LayoutSpec,
        TextError,
    };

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
        render_with_text(host, renderer, scene, &BitmapTextSystem)
    }

    fn render_with_text(
        host: &OffscreenRenderer,
        renderer: &mut EmbeddedRenderer,
        scene: &Scene,
        text: &dyn TextSystem,
    ) -> EmbeddedFrameMemory {
        let mut encoder = host.device().create_command_encoder(&Default::default());
        renderer.render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            host.view(),
            (64, 64),
            scene,
            text,
        );
        host.queue().submit([encoder.finish()]);
        renderer.last_frame_memory()
    }

    #[test]
    fn bitmap_replay_preserves_order_clips_transforms_layout_and_pending_draws() {
        let host = host();
        let device = host.device();
        let new_renderer =
            || EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
        let mut renderer = new_renderer();
        let pixels = |renderer: &mut EmbeddedRenderer, scene: &Scene| {
            host.clear(wgpu::Color::BLACK);
            render(&host, renderer, scene);
            host.read_rgba().unwrap()
        };
        let mut scene = bitmap_scene(" "); // Empty run before two nonempty ones.
        let rect = Rect::new(Point::new(0.0, 0.0), scene.viewport);
        scene.push_clip_rounded(rect, CornerRadii::all(4.0));
        scene.quad(crate::Quad {
            rect,
            fill: Color::rgb(0.5, 0.0, 0.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_clip();
        scene.push_transform(crate::types::NodeTransform {
            pivot: rect.origin,
            rotation: 0.0,
            scale: 1.0,
            opacity: 1.0,
        });
        scene.text(bitmap_text("A"));
        scene.pop_transform();
        let mut previous = Vec::new();
        let mut check = |scene: &Scene| {
            let fresh = pixels(&mut new_renderer(), scene);
            assert!(fresh != previous, "mutation must be visible");
            assert!(pixels(&mut renderer, scene) == fresh);
            let cold = renderer.last_frame_memory();
            assert!(cold.triangle_vertex_bytes > 0);
            assert_eq!(cold.triangle_cache_bytes, cold.triangle_vertex_bytes);
            assert!(pixels(&mut renderer, &scene.clone()) == fresh);
            let warm = renderer.last_frame_memory();
            assert_eq!(warm.triangle_vertex_bytes, 0);
            assert_eq!(warm.triangle_reused_bytes, cold.triangle_vertex_bytes);
            assert_eq!(warm.clip_mask_bytes, cold.clip_mask_bytes);
            assert_eq!(warm.ui_gpu_mem_bytes(), cold.ui_gpu_mem_bytes());
            assert_eq!(
                renderer.last_frame_ui_vertex_bytes() as u64,
                warm.triangle_reused_bytes
            );
            previous = fresh;
        };
        check(&scene);
        scene.primitives[5] = Primitive::Text(bitmap_text("B"));
        check(&scene);
        let Primitive::Text(text) = &mut scene.primitives[5] else {
            unreachable!()
        };
        text.rect.origin.x += 8.0;
        check(&scene);
        let Primitive::PushTransform(transform) = &mut scene.primitives[4] else {
            unreachable!()
        };
        transform.opacity = 0.4;
        check(&scene);
        scene.primitives[1] = Primitive::PushClipRounded(rect, CornerRadii::all(24.0));
        check(&scene);
        scene.primitives[1..].rotate_left(3); // Draw the quad over the text.
        check(&scene);
        scene.viewport.height = 80.0;
        check(&scene);

        // Record a hit, evict its buffers before submitting, then read the
        // earlier render in isolation. Rewriting buffers would corrupt it.
        host.clear(wgpu::Color::BLACK);
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.render_into(
            device,
            host.queue(),
            &mut encoder,
            host.view(),
            (64, 64),
            &scene,
            &BitmapTextSystem,
        );
        assert!(renderer.last_frame_memory().triangle_reused_bytes > 0);
        let mut next = device.create_command_encoder(&Default::default());
        scene.viewport.height = 64.0;
        renderer.render_into(
            device,
            host.queue(),
            &mut next,
            host.view(),
            (64, 64),
            &scene,
            &BitmapTextSystem,
        );
        assert!(renderer.last_frame_memory().triangle_vertex_bytes > 0);
        host.queue().submit([encoder.finish()]);
        assert!(host.read_rgba().unwrap() == previous);
        host.queue().submit([next.finish()]);
        assert_eq!(
            render(&host, &mut renderer, &Scene::new(scene.viewport)).triangle_cache_bytes,
            0
        );
    }

    #[cfg(feature = "slug")]
    #[test]
    fn slug_replay_keeps_glyphs_live_and_invalidates_changed_triangle_runs() {
        let host = host();
        let device = host.device();
        let mut text = mikui_text::CompositeTextSystem::new();
        let font = text
            .register_sfnt_face(
                std::sync::Arc::from(
                    include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();
        let renderer = || {
            let mut r = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
            r.set_slug_font(Some(font));
            r
        };
        let draw = |r: &mut EmbeddedRenderer, scene: &Scene| {
            host.clear(wgpu::Color::BLACK);
            let memory = render_with_text(&host, r, scene, &text);
            (host.read_rgba().unwrap(), memory)
        };
        let mut r = renderer();
        let mut scene = Scene::new(Size::new(64.0, 64.0));
        let quad = crate::Quad {
            rect: Rect::new(Point::new(0.0, 0.0), scene.viewport),
            fill: Color::rgb(0.2, 0.0, 0.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        };
        scene.push_clip_rounded(quad.rect, CornerRadii::all(8.0));
        scene.quad(quad);
        scene.text(bitmap_text("A"));
        scene.quad(crate::Quad {
            fill: Color::rgba(0.0, 0.0, 1.0, 0.25),
            ..quad
        });
        scene.pop_clip();
        let (first, cold) = draw(&mut r, &scene);
        assert!(cold.slug_draw_bytes > 0 && cold.triangle_vertex_bytes > 0);
        assert_eq!(cold.triangle_cache_bytes, cold.triangle_vertex_bytes);

        // A fresh glyph in the same slot must draw over the first run and
        // under the second, even while both triangle buffers are reused.
        scene.primitives[2] = Primitive::Text(bitmap_text("B"));
        let (second, warm) = draw(&mut r, &scene);
        assert!(second != first);
        assert!(second == draw(&mut renderer(), &scene).0);
        assert_eq!(warm.triangle_vertex_bytes, 0);
        assert_eq!(warm.triangle_reused_bytes, cold.triangle_vertex_bytes);
        assert_eq!(warm.clip_mask_bytes, cold.clip_mask_bytes);
        assert!(warm.slug_geometry_uploaded_bytes > 0);

        // Moving the boundary changes the triangle runs even at equal length.
        scene.primitives.swap(2, 3);
        let (changed, rebuilt) = draw(&mut r, &scene);
        assert!(changed != second);
        assert!(changed == draw(&mut renderer(), &scene).0);
        assert_eq!(rebuilt.triangle_reused_bytes, 0);
        assert_eq!(rebuilt.triangle_vertex_bytes, cold.triangle_vertex_bytes);
        assert_eq!(rebuilt.slug_geometry_uploaded_bytes, 0);

        // Same source scene, but the bitmap run now belongs to the triangles.
        r.set_slug_font(None);
        let (bitmap, memory) = draw(&mut r, &scene);
        assert!(bitmap != changed);
        assert_eq!(memory.slug_draw_bytes, 0);
        assert_eq!(memory.triangle_reused_bytes, 0);
        assert!(memory.triangle_vertex_bytes > cold.triangle_vertex_bytes);
    }

    #[test]
    fn oversized_bitmap_buffers_fall_back_without_retention() {
        let host = host();
        let mut renderer =
            EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
        let mut scene = bitmap_scene("W");
        scene
            .primitives
            .resize(MAX_TRIANGLE_PRIMITIVES, scene.primitives[0].clone());
        assert!(TriangleGeometry::eligible(&scene.primitives));
        for _ in 0..2 {
            let frame = render(&host, &mut renderer, &scene);
            assert!(frame.triangle_vertex_bytes > MAX_TRIANGLE_BUFFER_BYTES);
            assert_eq!(frame.triangle_cache_bytes, 0);
            assert_eq!(frame.triangle_reused_bytes, 0);
        }
    }

    struct Atlas {
        revision: Option<FontRegistryRevision>,
        offset: i32,
    }
    impl TextSystem for Atlas {
        fn bitmap_geometry_revision(&self) -> Option<FontRegistryRevision> {
            self.revision
        }
        fn font_registry_revision(&self) -> Option<FontRegistryRevision> {
            BitmapTextSystem.font_registry_revision()
        }
        fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
            BitmapTextSystem.resolve_font(query)
        }
        fn register_font_bytes(
            &self,
            bytes: std::sync::Arc<[u8]>,
            index: u32,
        ) -> Result<FontId, TextError> {
            BitmapTextSystem.register_font_bytes(bytes, index)
        }
        fn layout(&self, text: &str, spec: &LayoutSpec, width: Option<f32>) -> Vec<LayoutRun> {
            // A stable provider can observe signed zero in the public layout inputs.
            let mut runs = BitmapTextSystem.layout(text, spec, width);
            if spec.font_size_px.is_sign_negative() {
                for run in &mut runs {
                    run.origin_x_px += 10.0;
                }
            }
            runs
        }
        fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
            let mut image = BitmapTextSystem.rasterize(key)?;
            image.left_px += self.offset;
            Ok(image)
        }
        fn families(&self) -> Vec<String> {
            BitmapTextSystem.families()
        }
    }

    #[test]
    fn bitmap_signed_zero_invalidates_geometry_with_stable_revision() {
        let host = host();
        let device = host.device();
        let new_renderer =
            || EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
        let atlas = Atlas {
            revision: Some(FontRegistryRevision::fresh()),
            offset: 0,
        };
        let draw = |renderer: &mut EmbeddedRenderer, size| {
            let mut text = bitmap_text("A");
            text.style.font_size_px = size;
            let mut scene = Scene::new(Size::new(64.0, 64.0));
            scene.text(text);
            host.clear(wgpu::Color::BLACK);
            render_with_text(&host, renderer, &scene, &atlas);
            host.read_rgba().unwrap()
        };
        let mut renderer = new_renderer();
        let positive = draw(&mut renderer, 0.0);
        let negative = draw(&mut new_renderer(), -0.0);
        let changed_pixels = |pixels: &[u8]| {
            pixels
                .chunks(4)
                .zip(negative.chunks(4))
                .filter(|(a, b)| a != b)
                .count()
        };
        assert_eq!(changed_pixels(&positive), 36);
        assert_eq!(changed_pixels(&draw(&mut renderer, -0.0)), 0);
        let cold = renderer.last_frame_memory();
        assert!(cold.triangle_vertex_bytes > 0);
        assert_eq!(cold.triangle_reused_bytes, 0);
        assert_eq!(changed_pixels(&draw(&mut renderer, -0.0)), 0);
        let warm = renderer.last_frame_memory();
        assert_eq!(warm.triangle_vertex_bytes, 0);
        assert_eq!(warm.triangle_reused_bytes, cold.triangle_vertex_bytes);
        assert!(draw(&mut renderer, 0.0) == positive);
    }

    #[test]
    fn bitmap_raster_revision_controls_reuse_independently_of_layout() {
        let host = host();
        let device = host.device();
        let mut renderer = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
        let scene = bitmap_scene("A");
        let mut atlas = Atlas {
            revision: Some(FontRegistryRevision::fresh()),
            offset: 0,
        };
        let mut draw = |atlas: &Atlas, hit| {
            host.clear(wgpu::Color::BLACK);
            let memory = render_with_text(&host, &mut renderer, &scene, atlas);
            assert_eq!(memory.triangle_reused_bytes > 0, hit);
            assert_eq!(memory.triangle_cache_bytes > 0, atlas.revision.is_some());
            host.read_rgba().unwrap()
        };
        let first = draw(&atlas, false);
        assert!(first == draw(&atlas, true));
        atlas.offset = 10;
        atlas.revision = Some(FontRegistryRevision::fresh());
        let changed = draw(&atlas, false);
        assert!(first != changed);
        assert!(changed == draw(&atlas, true));
        atlas.revision = None;
        assert!(changed == draw(&atlas, false));
        atlas.offset = 0;
        assert!(first == draw(&atlas, false));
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
