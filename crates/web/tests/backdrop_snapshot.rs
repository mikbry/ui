//! Real browser WebGPU exercise of #250's borrowed host snapshot.
//! Requires an adapter; unavailable WebGPU is a failed gate, not a skip.
#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_graphics::{
    Backdrop, Color, CornerRadii, EmbeddedBackdropTarget, EmbeddedColorSpace, EmbeddedRenderer,
    Point, Quad, Rect, Scene, Size,
};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn clear(encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture, color: wgpu::Color) {
    let view = texture.create_view(&Default::default());
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(color),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    }));
}

#[wasm_bindgen_test(async)]
async fn browser_host_snapshot_decodes_source_and_preserves_foreground() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::BROWSER_WEBGPU;
    let instance = wgpu::Instance::new(descriptor);
    let adapter = instance
        .request_adapter(&Default::default())
        .await
        .expect("browser WebGPU adapter required");
    wasm_bindgen_test::console_log!("#250 browser adapter={:?}", adapter.get_info());
    let (device, queue) = adapter.request_device(&Default::default()).await.unwrap();
    let make_texture = |format, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("#250 browser host texture"),
            size: wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let source = make_texture(
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    // COPY_SRC is solely for this oracle; rendering never samples/copies it.
    let destination = make_texture(
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let mut embedded =
        EmbeddedRenderer::new(&device, destination.format(), EmbeddedColorSpace::Linear);
    let mut scene = Scene::new(Size::new(32.0, 32.0));
    scene.backdrop(Backdrop {
        rect: Rect::new(Point::new(4.0, 4.0), Size::new(24.0, 24.0)),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 8.0,
        tint: Color::TRANSPARENT,
    });
    scene.quad(Quad {
        rect: Rect::new(Point::new(8.0, 8.0), Size::new(4.0, 4.0)),
        fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    clear(
        &mut encoder,
        &source,
        wgpu::Color {
            r: 0.25,
            g: 0.0,
            b: 0.5,
            a: 1.0,
        },
    );
    clear(&mut encoder, &destination, wgpu::Color::RED);
    embedded
        .render_into_with_backdrop(
            &device,
            &queue,
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination,
            },
            &scene,
            &mikui_text::BitmapTextSystem::new(),
        )
        .unwrap();
    queue.submit([encoder.finish()]);

    // Separate readback submission, outside host composition.
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("#250 browser readback"),
        size: 256 * 32,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        destination.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(32),
            },
        },
        destination.size(),
    );
    queue.submit([encoder.finish()]);
    let mapped = js_sys::Promise::new(&mut |resolve, reject| {
        let resolve = resolve.clone();
        let reject = reject.clone();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                match result {
                    Ok(()) => resolve.call0(&JsValue::UNDEFINED),
                    Err(error) => {
                        reject.call1(&JsValue::UNDEFINED, &JsValue::from_str(&error.to_string()))
                    }
                }
                .unwrap();
            });
    });
    wasm_bindgen_futures::JsFuture::from(mapped).await.unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap();
    let pixel = |x: usize, y: usize| &bytes[y * 256 + x * 4..y * 256 + x * 4 + 4];
    assert!(pixel(16, 16)
        .iter()
        .copied()
        .zip([64_u8, 0, 128, 255])
        .all(|(a, b)| a.abs_diff(b) <= 2));
    assert_eq!(pixel(9, 9), [255; 4], "foreground remains sharp");
    assert_eq!(
        pixel(1, 16),
        [255, 0, 0, 255],
        "outside preserves host destination"
    );
    assert_eq!(embedded.backdrop_scratch_bytes(), 4096);
}
