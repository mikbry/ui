#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    pollster::block_on(measure());
}

#[cfg(not(target_arch = "wasm32"))]
async fn measure() {
    use mikui_graphics::{EmbeddedColorSpace, EmbeddedRenderer};
    use mikui_text::BitmapTextSystem;
    use scrollbar_track_audit::{scene, HEIGHT, WIDTH};
    // Platform adapter, separate from the Vulkan-only CI offscreen harness.
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions::default())
        .await
        .expect("native GPU adapter");
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .expect("native device");
    let mut rows = Vec::new();
    for (mode, format, color_space) in [
        (
            "linear-srgb",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            EmbeddedColorSpace::Linear,
        ),
        (
            "native-linear8",
            wgpu::TextureFormat::Rgba8Unorm,
            EmbeddedColorSpace::Linear,
        ),
        (
            "encoded",
            wgpu::TextureFormat::Rgba8Unorm,
            EmbeddedColorSpace::EncodedUnorm,
        ),
    ] {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("isolated scrollbar track audit"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scrollbar track readback"),
            size: u64::from(WIDTH * HEIGHT * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut renderer = EmbeddedRenderer::new(&device, format, color_space);
        for (dark, background) in [(false, 255), (false, 245), (true, 10), (true, 23)] {
            let theme = if dark {
                mikui_graphics::theme::WgpuTheme::dark()
            } else {
                mikui_graphics::theme::WgpuTheme::light()
            };
            let track_fill = theme.scrollbar().track_fill;
            let mut control = None;
            for include_track in [false, true] {
                let scene = scene(dark, background, include_track);
                let mut encoder = device.create_command_encoder(&Default::default());
                renderer.render_into(
                    &device,
                    &queue,
                    &mut encoder,
                    &view,
                    (WIDTH, HEIGHT),
                    &scene,
                    &BitmapTextSystem::new(),
                );
                encoder.copy_texture_to_buffer(
                    texture.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &readback,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(WIDTH * 4),
                            rows_per_image: None,
                        },
                    },
                    wgpu::Extent3d {
                        width: WIDTH,
                        height: HEIGHT,
                        depth_or_array_layers: 1,
                    },
                );
                queue.submit(Some(encoder.finish()));
                let (tx, rx) = std::sync::mpsc::channel();
                readback
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                rx.recv().unwrap().unwrap();
                let bytes = readback.slice(..).get_mapped_range().unwrap();
                let raw_sample = |x: usize, y: usize| -> [u8; 4] {
                    let offset = (y * WIDTH as usize + x) * 4;
                    bytes[offset..offset + 4].try_into().unwrap()
                };
                let sample = |x: usize, y: usize| {
                    let offset = (y * WIDTH as usize + x) * 4;
                    let mut pixel: [u8; 4] = bytes[offset..offset + 4].try_into().unwrap();
                    if mode == "native-linear8" {
                        for c in &mut pixel[..3] {
                            *c = (mikui_graphics::types::linear_to_srgb(*c as f32 / 255.0) * 255.0)
                                .round() as u8;
                        }
                    }
                    assert_eq!(pixel[3], 255);
                    pixel
                };
                assert_eq!(sample(29, 44), sample(0, 0), "track versus backdrop");
                assert_eq!(sample(29, 50), sample(0, 0), "second track probe");
                if let Some(control) = &control {
                    assert_eq!(&bytes[..], control, "full-frame track-free control");
                } else {
                    control = Some(bytes.to_vec());
                }
                rows.push(serde_json::json!({"mode":mode,"format":format!("{format:?}"),"colorSpace":format!("{color_space:?}"),"dark":dark,"background":background,"includeTrack":include_track,"trackFill":[track_fill.r,track_fill.g,track_fill.b,track_fill.a],"pixel":sample(29,44),"secondPixel":sample(29,50),"backdropPixel":sample(0,0),"rawPixel":raw_sample(29,44),"rawBackdropPixel":raw_sample(0,0),"fullFrameControlMaxDelta":0}));
                drop(bytes);
                readback.unmap();
            }
        }
    }
    // Optional regression against a recorded hardware run. Do not equate this
    // reference with DOM parity: the linear modes have documented mismatches.
    if let Some(path) = std::env::args().nth(1) {
        let reference: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let expected = reference["rows"].as_array().unwrap();
        assert_eq!(rows.len(), expected.len());
        for (row, expected) in rows.iter().zip(expected) {
            for key in [
                "mode",
                "format",
                "colorSpace",
                "dark",
                "background",
                "includeTrack",
                "trackFill",
                "fullFrameControlMaxDelta",
            ] {
                assert_eq!(row[key], expected[key]);
            }
            for key in [
                "pixel",
                "secondPixel",
                "backdropPixel",
                "rawPixel",
                "rawBackdropPixel",
            ] {
                for (value, expected) in row[key]
                    .as_array()
                    .unwrap()
                    .iter()
                    .zip(expected[key].as_array().unwrap())
                {
                    assert!(
                        value.as_u64().unwrap().abs_diff(expected.as_u64().unwrap()) <= 1,
                        "{row} vs {expected}"
                    );
                }
            }
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"adapter":format!("{:?}",adapter.get_info()),"trackToken":"scrollbar_track", "rows":rows})
        )
        .unwrap()
    );
}
