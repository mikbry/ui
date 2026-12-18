//! #452: screenshot values from audit-translucent.mjs, using real hover /
//! held runtime resolution and a separately labeled test-only Secondary
//! candidate, using the real embedded pipeline. The sRGB attachment lets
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
        // Pinned DOM center pixels: Default /90, Ghost accent(/50),
        // Secondary /80. Both exact bare-page and card backgrounds.
        for (
            dark,
            background,
            default_pixel,
            ghost_pixel,
            native_default,
            native_ghost,
            secondary_pixel,
            native_secondary,
        ) in [
            (false, 255, 46, 245, 46, 245, 247, 247),
            (false, 245, 45, 245, 46, 245, 245, 245),
            (true, 10, 208, 24, 207, 28, 32, 34),
            (true, 23, 209, 30, 209, 28, 34, 34),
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
                (
                    ThemeButtonVariant::Secondary,
                    secondary_pixel,
                    native_secondary,
                ),
            ] {
                for (hovered, armed) in [(false, false), (true, false), (true, true)] {
                    if !hovered && variant != ThemeButtonVariant::Secondary {
                        continue;
                    }
                    for candidate in [false, true] {
                        if candidate && variant != ThemeButtonVariant::Secondary {
                            continue;
                        }
                        let (expected, native_expected) = if hovered {
                            (expected, native_expected)
                        } else if dark {
                            (38, 38)
                        } else {
                            (245, 245)
                        };
                        let (_, fill, ..) = resolve_button_colors(
                            &theme,
                            variant,
                            ButtonSize::Default,
                            ButtonColorInput {
                                resolved: &ResolvedStyle::default(),
                                disabled: false,
                                hovered,
                                armed,
                                highlighted: false,
                                backdrop: bg,
                                blend_space: space,
                            },
                        );
                        // Measurement-only candidate, separate from the unchanged
                        // runtime resolver. No public token or fixture entry point
                        // selects this recipe.
                        let fill = if candidate {
                            let idle = theme.tokens.secondary.with_alpha(1.0);
                            if hovered {
                                crate::theme::css_neutral_fill(idle.with_alpha(0.8), bg, space)
                            } else {
                                idle
                            }
                        } else {
                            fill
                        };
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
                                *c = (crate::types::linear_to_srgb(*c as f32 / 255.0) * 255.0)
                                    .round() as u8;
                            }
                        }
                        eprintln!("{space:?}/{format:?} dark={dark} bg={background} {variant:?} hover={hovered} held={armed} candidate={candidate}: {pixel:?}, DOM={expected}");
                        // Pin measured native bytes separately: both background
                        // and blend quantize. Dark Ghost reads 28 rather than
                        // DOM's 24 / 30; the sRGB attachment isolates calibration.
                        let dom_or_native = if encode_linear_bytes {
                            native_expected
                        } else {
                            expected
                        };
                        // Preserve the authored runtime bytes independently of
                        // the candidate's DOM target, including the light tint.
                        let reference = if variant == ThemeButtonVariant::Secondary && !candidate {
                            match (dark, background, hovered) {
                                (false, _, false) => [237, 237, 235],
                                (false, 255, true) => [241, 241, 239],
                                (false, _, true) => [239, 239, 237],
                                (true, _, false) => {
                                    let idle = if encode_linear_bytes
                                        || (space == BlendSpace::Linear && background == 23)
                                    {
                                        38
                                    } else {
                                        37
                                    };
                                    [idle; 3]
                                }
                                (true, _, true) => {
                                    let hover = if encode_linear_bytes {
                                        34
                                    } else if background == 23 {
                                        35
                                    } else if space == BlendSpace::SrgbDirect {
                                        31
                                    } else {
                                        34
                                    };
                                    [hover; 3]
                                }
                            }
                        } else {
                            [dom_or_native; 3]
                        };
                        if pixel[..3]
                            .iter()
                            .zip(reference)
                            .any(|(&v, r)| v.abs_diff(r) > 1)
                            || pixel[3] != 255
                        {
                            failures.push(format!("{space:?}/{format:?} dark={dark} bg={background} {variant:?} hover={hovered} held={armed} candidate={candidate}: {pixel:?} != {reference:?} (DOM={expected})"));
                        }
                        drop(bytes);
                        readback.unmap();
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
