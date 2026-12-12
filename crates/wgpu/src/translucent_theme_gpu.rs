//! #452: screenshot values from audit-translucent.mjs, using real hover /
//! held resolution and the real embedded pipeline. The sRGB attachment lets
//! hardware encode after linear blending, avoiding the dark-end quantization
//! of capture's 8-bit linear intermediate + CPU encode.
use super::*;
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;

#[test]
fn css_neutral_translucent_button_pixels() {
    let host = OffscreenRenderer::new(64, 64).expect("Lavapipe adapter");
    eprintln!("translucent token adapter: {:?}", host.adapter_info());
    assert_eq!(host.adapter_info().backend, wgpu::Backend::Vulkan);
    assert_eq!(host.adapter_info().device_type, wgpu::DeviceType::Cpu);
    let device = host.device();
    let queue = host.queue();
    let mut failures = Vec::new();
    for (space, format, color_space, encode_linear_bytes) in [
        (
            BlendSpace::Linear,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            EmbeddedColorSpace::Linear,
            false,
        ),
        // Native's actual 8-bit linear intermediate + present's OETF.
        (
            BlendSpace::Linear,
            wgpu::TextureFormat::Rgba8Unorm,
            EmbeddedColorSpace::Linear,
            true,
        ),
        (
            BlendSpace::SrgbDirect,
            wgpu::TextureFormat::Rgba8Unorm,
            EmbeddedColorSpace::EncodedUnorm,
            false,
        ),
    ] {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("CSS token pixel target"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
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
            label: Some("CSS token readback"),
            size: 64 * 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut renderer = EmbeddedRenderer::new(device, format, color_space);
        // Pinned DOM center pixels: default hover/held /90 and Ghost's
        // dark:hover:bg-accent/50. Both bare page and card backgrounds.
        for (dark, background, default_pixel, ghost_pixel, native_default, native_ghost) in [
            (false, 255, 46, 245, 46, 245),
            (false, 245, 45, 245, 46, 245),
            (true, 10, 208, 24, 207, 28),
            (true, 23, 209, 30, 209, 28),
        ] {
            let theme = if dark {
                WgpuTheme::dark()
            } else {
                WgpuTheme::light()
            };
            let bg = Color::from_srgb(
                background as f32 / 255.0,
                background as f32 / 255.0,
                background as f32 / 255.0,
            );
            for (variant, expected, native_expected) in [
                (ThemeButtonVariant::Default, default_pixel, native_default),
                (ThemeButtonVariant::Ghost, ghost_pixel, native_ghost),
            ] {
                for armed in [false, true] {
                    let (_, fill, ..) = resolve_button_colors(
                        &theme,
                        variant,
                        ButtonSize::Default,
                        ButtonColorInput {
                            resolved: &ResolvedStyle::default(),
                            disabled: false,
                            hovered: true,
                            armed,
                            highlighted: false,
                            backdrop: bg,
                            blend_space: space,
                        },
                    );
                    let mut scene = Scene::new(Size::new(64.0, 64.0));
                    for color in [bg, fill] {
                        scene.primitives.push(Primitive::Quad(Quad {
                            rect: Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0)),
                            fill: color,
                            corner_radii: CornerRadii::all(0.0),
                            stroke: None,
                        }));
                    }
                    let mut encoder = device.create_command_encoder(&Default::default());
                    renderer.render_into(
                        device,
                        queue,
                        &mut encoder,
                        &view,
                        (64, 64),
                        &scene,
                        &BitmapTextSystem::new(),
                    );
                    encoder.copy_texture_to_buffer(
                        texture.as_image_copy(),
                        wgpu::TexelCopyBufferInfo {
                            buffer: &readback,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(256),
                                rows_per_image: None,
                            },
                        },
                        wgpu::Extent3d {
                            width: 64,
                            height: 64,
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
                    let mut pixel: [u8; 4] = bytes[32 * 256 + 32 * 4..32 * 256 + 32 * 4 + 4]
                        .try_into()
                        .unwrap();
                    if encode_linear_bytes {
                        for c in &mut pixel[..3] {
                            *c = (crate::types::linear_to_srgb(*c as f32 / 255.0) * 255.0).round()
                                as u8;
                        }
                    }
                    eprintln!("{space:?}/{format:?} dark={dark} bg={background} {variant:?} held={armed}: {pixel:?}, DOM={expected}");
                    // Pin measured native bytes separately: both background
                    // and blend quantize. Dark Ghost reads 28 rather than
                    // DOM's 24 / 30; the sRGB attachment isolates calibration.
                    let reference = if encode_linear_bytes {
                        native_expected
                    } else {
                        expected
                    };
                    if pixel[..3].iter().any(|&v| v.abs_diff(reference) > 1) || pixel[3] != 255 {
                        failures.push(format!("{space:?}/{format:?} dark={dark} bg={background} {variant:?} held={armed}: {pixel:?} != {reference} (DOM={expected})"));
                    }
                    drop(bytes);
                    readback.unmap();
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
