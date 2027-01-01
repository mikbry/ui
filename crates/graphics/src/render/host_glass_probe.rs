//! #250: measured private seam and the opt-in public host snapshot contract.

#[path = "downsample_study.rs"]
mod downsample_study;
#[path = "host_half_resolution.rs"]
mod host_half_resolution;

use super::{BackdropBlur, BackdropCompositeTarget};
use crate::render::{build_clip_mask_bind_group, build_clip_mask_bind_group_layout};
use crate::theme::{GlassMode, WgpuTheme};
use crate::{
    Backdrop, Color, CornerRadii, EmbeddedBackdropError, EmbeddedBackdropTarget,
    EmbeddedColorSpace, EmbeddedRenderer, Point, Quad, Rect, Scene, Size,
};
use std::time::Instant;

fn backends() -> wgpu::Backends {
    if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    }
}

fn texture(
    device: &wgpu::Device,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("#250 host texture"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn clear(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, color: wgpu::Color) {
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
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

fn quad(scene: &mut Scene, rect: Rect, fill: Color) {
    scene.quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
}

fn mapped(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
    let (tx, rx) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    bytes
}

fn read(device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::Texture) -> Vec<u8> {
    let stride = (target.width() * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("#250 coverage readback"),
        size: u64::from(stride * target.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(target.height()),
            },
        },
        target.size(),
    );
    queue.submit([encoder.finish()]);
    mapped(device, &buffer)
        .chunks_exact(stride as usize)
        .flat_map(|row| row[..target.width() as usize * 4].iter().copied())
        .collect()
}

fn pixel(bytes: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    bytes[offset..offset + 4].try_into().unwrap()
}

#[test]
fn embedded_glass_modes_on_an_unsampleable_host_target() {
    let host = crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64)
        .expect("#250 adapter");
    eprintln!("#250 coverage adapter={:?}", host.adapter_info());
    let device = host.device();
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        // COPY_SRC is solely for the oracle; no TEXTURE_BINDING is supplied.
        let target = texture(
            device,
            (64, 64),
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let view = target.create_view(&Default::default());
        let mut embedded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
        let mut style = WgpuTheme::dark().glass_panel_style();
        // Isolate interior behavior from shadow/stroke coverage.
        style.shadow.color = Color::TRANSPARENT;
        style.tint = Color::rgba(0.0, 1.0, 0.0, 1.0);
        style.solid_fill = style.tint;
        let mut results = Vec::new();
        for mode in [GlassMode::Blur, GlassMode::Solid] {
            let mut scene = Scene::new(Size::new(64.0, 64.0));
            crate::components::glass_panel(
                &mut scene,
                Rect::new(Point::new(8.0, 8.0), Size::new(48.0, 48.0)),
                style,
                mode,
            );
            let mut encoder = device.create_command_encoder(&Default::default());
            clear(&mut encoder, &view, wgpu::Color::RED);
            embedded.render_into(
                device,
                host.queue(),
                &mut encoder,
                &view,
                (64, 64),
                &scene,
                &mikui_text::BitmapTextSystem::new(),
            );
            host.queue().submit([encoder.finish()]);
            results.push(pixel(&read(device, host.queue(), &target), 64, 32, 32));
        }
        assert_eq!(
            results[0],
            [255, 0, 0, 255],
            "Blur currently loses its tint as well as blur"
        );
        assert_eq!(
            results[1],
            [0, 255, 0, 255],
            "Solid is the explicit usable embedded fallback"
        );
        eprintln!("#250 fallback {format:?} blur/solid={results:?}");
    }
}

#[test]
fn borrowed_source_composes_in_one_host_submission() {
    let host = crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64)
        .expect("#250 adapter");
    let device = host.device();
    let text = mikui_text::BitmapTextSystem::new();
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        for dpr in [1.0, 2.0] {
            let source = texture(
                device,
                (64, 64),
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            // COPY_SRC is only for the later oracle submission. Rendering
            // neither samples nor copies from the destination.
            let target = texture(
                device,
                (64, 64),
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            );
            let source_view = source.create_view(&Default::default());
            let view = target.create_view(&Default::default());
            let layout = build_clip_mask_bind_group_layout(device);
            let clip = build_clip_mask_bind_group(device, &layout, &[], dpr, dpr);
            let blur = BackdropBlur::new(device, format, 64, 64, 1, &layout);
            let mut embedded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
            let panel = Backdrop {
                rect: Rect::new(
                    Point::new(8.0 / dpr, 8.0 / dpr),
                    Size::new(48.0 / dpr, 48.0 / dpr),
                ),
                corner_radii: CornerRadii::all(12.0 / dpr),
                blur_radius: 16.0 / dpr,
                tint: Color::TRANSPARENT,
            };
            let viewport = Size::new(64.0 / dpr, 64.0 / dpr);
            for left in [
                Color::rgba(1.0, 0.0, 0.0, 1.0),
                Color::rgba(0.0, 1.0, 0.0, 1.0),
            ] {
                let mut background = Scene::new(viewport);
                quad(
                    &mut background,
                    Rect::new(Point::new(0.0, 0.0), viewport),
                    left,
                );
                quad(
                    &mut background,
                    Rect::new(
                        Point::new(32.0 / dpr, 0.0),
                        Size::new(32.0 / dpr, 64.0 / dpr),
                    ),
                    Color::rgba(0.0, 0.0, 1.0, 1.0),
                );
                let mut foreground = Scene::new(viewport);
                quad(
                    &mut foreground,
                    Rect::new(
                        Point::new(30.0 / dpr, 20.0 / dpr),
                        Size::new(4.0 / dpr, 4.0 / dpr),
                    ),
                    Color::rgba(1.0, 1.0, 1.0, 1.0),
                );
                let mut encoder = device.create_command_encoder(&Default::default());
                clear(&mut encoder, &source_view, wgpu::Color::BLACK);
                clear(&mut encoder, &view, wgpu::Color::BLACK);
                embedded.render_into(
                    device,
                    host.queue(),
                    &mut encoder,
                    &source_view,
                    (64, 64),
                    &background,
                    &text,
                );
                // The host explicitly chooses source freshness and insertion
                // point. No intermediate submission or destination copy.
                blur.composite(
                    device,
                    &mut encoder,
                    BackdropCompositeTarget {
                        source: &source_view,
                        draw_target: &view,
                        resolve_target: None,
                    },
                    &panel,
                    None,
                    dpr,
                    None,
                    (0, 0, 64, 64),
                    &clip,
                    |_| {},
                );
                embedded.render_into(
                    device,
                    host.queue(),
                    &mut encoder,
                    &view,
                    (64, 64),
                    &foreground,
                    &text,
                );
                host.queue().submit([encoder.finish()]);
                let bytes = read(device, host.queue(), &target);
                let seam = pixel(&bytes, 64, 32, 32);
                let channel = if left.r > 0.5 { 0 } else { 1 };
                assert!(
                    seam[channel] > 20 && seam[channel] < 235 && seam[2] > 20 && seam[2] < 235,
                    "fresh blurred seam: {seam:?}"
                );
                assert_eq!(seam[1 - channel], 0, "previous frame must not leak");
                assert_eq!(
                    pixel(&bytes, 64, 9, 9),
                    [0, 0, 0, 255],
                    "rounded corner preserves destination"
                );
                assert_eq!(
                    pixel(&bytes, 64, 2, 32),
                    [0, 0, 0, 255],
                    "outside panel preserved"
                );
                assert_eq!(
                    pixel(&bytes, 64, 31, 21),
                    [255, 255, 255, 255],
                    "later UI stays sharp"
                );
                eprintln!("#250 composition {format:?} dpr={dpr} left={channel} seam={seam:?}");
            }
        }
    }
}

const HOST_FORMATS: [wgpu::TextureFormat; 4] = [
    wgpu::TextureFormat::Rgba8Unorm,
    wgpu::TextureFormat::Rgba8UnormSrgb,
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Bgra8UnormSrgb,
];

fn rgba(mut pixel: [u8; 4], format: wgpu::TextureFormat) -> [u8; 4] {
    if matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    ) {
        pixel.swap(0, 2);
    }
    pixel
}

#[test]
fn public_host_snapshot_resize_freshness_and_ordering() {
    let host = crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64)
        .expect("public host snapshot adapter");
    eprintln!("#250 public snapshot adapter={:?}", host.adapter_info());
    let device = host.device();
    let text = mikui_text::BitmapTextSystem::new();
    for destination_format in HOST_FORMATS {
        for source_format in HOST_FORMATS {
            let mut embedded =
                EmbeddedRenderer::new(device, destination_format, EmbeddedColorSpace::Linear);
            let mut painter =
                EmbeddedRenderer::new(device, source_format, EmbeddedColorSpace::Linear);
            assert_eq!(embedded.backdrop_scratch_bytes(), 0);
            for dpr in [1.0, 2.0] {
                // Grow and shrink with the same renderer; each frame supplies
                // new textures. No retained view or stale extent is usable.
                for (frame, (width, height)) in
                    [(64, 64), (96, 48), (64, 64)].into_iter().enumerate()
                {
                    let source = texture(
                        device,
                        (width, height),
                        source_format,
                        wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                    );
                    let destination = texture(
                        device,
                        (width, height),
                        destination_format,
                        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    );
                    let source_view = source.create_view(&Default::default());
                    let destination_view = destination.create_view(&Default::default());
                    let viewport = Size::new(width as f32 / dpr, height as f32 / dpr);
                    let full = Rect::new(Point::new(0.0, 0.0), viewport);
                    let mut background = Scene::new(viewport);
                    quad(
                        &mut background,
                        full,
                        if frame == 1 {
                            Color::rgba(0.0, 1.0, 0.0, 1.0)
                        } else {
                            Color::rgba(1.0, 0.0, 0.0, 1.0)
                        },
                    );
                    quad(
                        &mut background,
                        Rect::new(
                            Point::new(viewport.width / 2.0, 0.0),
                            Size::new(viewport.width / 2.0, viewport.height),
                        ),
                        Color::rgba(0.0, 0.0, 1.0, 1.0),
                    );
                    let panel = Backdrop {
                        rect: Rect::new(
                            Point::new(8.0 / dpr, 8.0 / dpr),
                            Size::new((width - 16) as f32 / dpr, (height - 16) as f32 / dpr),
                        ),
                        corner_radii: CornerRadii::all(12.0 / dpr),
                        blur_radius: 16.0 / dpr,
                        tint: Color::TRANSPARENT,
                    };
                    let mut scene = Scene::new(viewport);
                    // Earlier UI and the first tinted panel must not become
                    // part of the second panel's explicit host snapshot.
                    quad(&mut scene, full, Color::rgba(1.0, 0.0, 1.0, 1.0));
                    scene.backdrop(Backdrop {
                        tint: Color::rgba(1.0, 1.0, 0.0, 1.0),
                        ..panel
                    });
                    quad(&mut scene, panel.rect, Color::rgba(1.0, 0.0, 1.0, 1.0));
                    scene.backdrop(panel);
                    quad(
                        &mut scene,
                        Rect::new(
                            Point::new((width / 2 - 2) as f32 / dpr, 20.0 / dpr),
                            Size::new(4.0 / dpr, 4.0 / dpr),
                        ),
                        Color::rgba(1.0, 1.0, 1.0, 1.0),
                    );
                    let mut encoder = device.create_command_encoder(&Default::default());
                    clear(&mut encoder, &source_view, wgpu::Color::BLACK);
                    clear(&mut encoder, &destination_view, wgpu::Color::BLACK);
                    painter.render_into(
                        device,
                        host.queue(),
                        &mut encoder,
                        &source_view,
                        (width, height),
                        &background,
                        &text,
                    );
                    embedded
                        .render_into_with_backdrop(
                            device,
                            host.queue(),
                            &mut encoder,
                            EmbeddedBackdropTarget {
                                source: &source,
                                destination: &destination,
                            },
                            &scene,
                            &text,
                        )
                        .unwrap();
                    host.queue().submit([encoder.finish()]);
                    let bytes = read(device, host.queue(), &destination);
                    let seam = rgba(
                        pixel(&bytes, width, width / 2, height / 2),
                        destination_format,
                    );
                    let channel = usize::from(frame == 1);
                    assert!(seam[channel] > 20 && seam[channel] < 235 && seam[2] > 20 && seam[2] < 235,
                        "{source_format:?}->{destination_format:?} dpr={dpr} size={width}x{height}: {seam:?}");
                    assert_eq!(
                        seam[1 - channel],
                        0,
                        "stale source or earlier destination UI leaked"
                    );
                    assert_eq!(
                        rgba(pixel(&bytes, width, 9, 9), destination_format),
                        [255, 0, 255, 255],
                        "rounded corner"
                    );
                    assert_eq!(
                        rgba(pixel(&bytes, width, 2, height / 2), destination_format),
                        [255, 0, 255, 255],
                        "outside preserved"
                    );
                    assert_eq!(
                        pixel(&bytes, width, width / 2, 21),
                        [255; 4],
                        "later UI sharp"
                    );
                    assert_eq!(
                        embedded.backdrop_scratch_bytes(),
                        u64::from(width * height * 4)
                    );
                    assert_eq!(embedded.last_frame_shadow_vertex_bytes(), 0);
                    // A legacy call on the same renderer still skips tint/blur.
                    let mut legacy = Scene::new(viewport);
                    legacy.backdrop(Backdrop {
                        tint: Color::rgba(0.0, 1.0, 0.0, 1.0),
                        ..panel
                    });
                    let mut encoder = device.create_command_encoder(&Default::default());
                    embedded.render_into(
                        device,
                        host.queue(),
                        &mut encoder,
                        &destination_view,
                        (width, height),
                        &legacy,
                        &text,
                    );
                    host.queue().submit([encoder.finish()]);
                    assert_eq!(read(device, host.queue(), &destination), bytes);
                }
            }
            embedded.release_backdrop_resources();
            assert_eq!(embedded.backdrop_scratch_bytes(), 0);
        }
    }
}

#[test]
fn public_host_snapshot_sample_format_is_linear_light() {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 32, 32).unwrap();
    let device = host.device();
    for source_format in HOST_FORMATS {
        for destination_format in HOST_FORMATS {
            let source = texture(
                device,
                (32, 32),
                source_format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let destination = texture(
                device,
                (32, 32),
                destination_format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            );
            let mut embedded =
                EmbeddedRenderer::new(device, destination_format, EmbeddedColorSpace::Linear);
            let mut scene = Scene::new(Size::new(32.0, 32.0));
            scene.backdrop(Backdrop {
                rect: Rect::new(Point::new(0.0, 0.0), scene.viewport),
                corner_radii: CornerRadii::all(0.0),
                blur_radius: 8.0,
                tint: Color::TRANSPARENT,
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            clear(
                &mut encoder,
                &source.create_view(&Default::default()),
                wgpu::Color {
                    r: 0.25,
                    g: 0.0,
                    b: 0.5,
                    a: 1.0,
                },
            );
            clear(
                &mut encoder,
                &destination.create_view(&Default::default()),
                wgpu::Color::BLACK,
            );
            embedded
                .render_into_with_backdrop(
                    device,
                    host.queue(),
                    &mut encoder,
                    EmbeddedBackdropTarget {
                        source: &source,
                        destination: &destination,
                    },
                    &scene,
                    &mikui_text::BitmapTextSystem::new(),
                )
                .unwrap();
            host.queue().submit([encoder.finish()]);
            let actual = rgba(
                pixel(&read(device, host.queue(), &destination), 32, 16, 16),
                destination_format,
            );
            let expected: [u8; 4] = if destination_format.is_srgb() {
                [137, 0, 188, 255]
            } else {
                [64, 0, 128, 255]
            };
            assert!(
                actual
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 2),
                "{source_format:?}->{destination_format:?}: {actual:?} expected {expected:?}"
            );
        }
    }
}

#[test]
fn public_host_snapshot_rejects_invalid_inputs_before_recording() {
    use EmbeddedBackdropError as E;
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 32, 32).unwrap();
    let device = host.device();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let source = texture(
        device,
        (32, 32),
        format,
        wgpu::TextureUsages::TEXTURE_BINDING,
    );
    // Neither COPY_SRC nor TEXTURE_BINDING: the public API must accept this.
    let destination = texture(
        device,
        (32, 32),
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let mut scene = Scene::new(Size::new(32.0, 32.0));
    scene.backdrop(Backdrop {
        rect: Rect::new(Point::new(0.0, 0.0), scene.viewport),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 8.0,
        tint: Color::TRANSPARENT,
    });
    let text = mikui_text::BitmapTextSystem::new();
    let mut embedded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
    let mut encoder = device.create_command_encoder(&Default::default());
    embedded
        .render_into_with_backdrop(
            device,
            host.queue(),
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination,
            },
            &scene,
            &text,
        )
        .unwrap();
    let scratch_bytes = embedded.backdrop_scratch_bytes();
    assert_eq!(scratch_bytes, 4096);
    let source_clone = source.clone();
    let wrong_extent = texture(
        device,
        (16, 32),
        format,
        wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let wrong_format = texture(
        device,
        (32, 32),
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let missing_source_usage = texture(device, (32, 32), format, wgpu::TextureUsages::COPY_SRC);
    let missing_destination_usage =
        texture(device, (32, 32), format, wgpu::TextureUsages::COPY_SRC);
    let different_destination = texture(
        device,
        (32, 32),
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    for (source, destination, error) in [
        (&source, &source_clone, E::AliasedTextures),
        (&wrong_extent, &destination, E::ExtentMismatch),
        (&wrong_format, &destination, E::UnsupportedFormat),
        (&missing_source_usage, &destination, E::MissingSourceUsage),
        (
            &source,
            &missing_destination_usage,
            E::MissingDestinationUsage,
        ),
        (
            &source,
            &different_destination,
            E::DestinationFormatMismatch,
        ),
    ] {
        assert_eq!(
            embedded.render_into_with_backdrop(
                device,
                host.queue(),
                &mut encoder,
                EmbeddedBackdropTarget {
                    source,
                    destination
                },
                &scene,
                &text
            ),
            Err(error)
        );
        assert_eq!(embedded.backdrop_scratch_bytes(), scratch_bytes);
    }
    for (dimension, samples, mips, layers) in [
        (wgpu::TextureDimension::D2, 4, 1, 1),
        (wgpu::TextureDimension::D2, 1, 2, 1),
        (wgpu::TextureDimension::D2, 1, 1, 2),
        (wgpu::TextureDimension::D3, 1, 1, 2),
    ] {
        let invalid = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("#250 rejected shape"),
            size: wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: layers,
            },
            dimension,
            sample_count: samples,
            mip_level_count: mips,
            format,
            usage: if samples > 1 {
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT
            } else {
                wgpu::TextureUsages::TEXTURE_BINDING
            },
            view_formats: &[],
        });
        assert_eq!(
            embedded.render_into_with_backdrop(
                device,
                host.queue(),
                &mut encoder,
                EmbeddedBackdropTarget {
                    source: &invalid,
                    destination: &destination
                },
                &scene,
                &text
            ),
            Err(E::UnsupportedShape)
        );
    }
    let mut encoded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::EncodedUnorm);
    assert_eq!(
        encoded.render_into_with_backdrop(
            device,
            host.queue(),
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination
            },
            &scene,
            &text
        ),
        Err(E::UnsupportedColorSpace)
    );
    for axis in [0.0, 0.5, f32::NAN, f32::INFINITY] {
        scene.viewport.width = axis;
        assert_eq!(
            embedded.render_into_with_backdrop(
                device,
                host.queue(),
                &mut encoder,
                EmbeddedBackdropTarget {
                    source: &source,
                    destination: &destination
                },
                &scene,
                &text
            ),
            Err(E::InvalidViewport)
        );
    }
    host.queue().submit([encoder.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert_eq!(encoded.backdrop_scratch_bytes(), 0);
    assert_eq!(embedded.backdrop_scratch_bytes(), scratch_bytes);
}

#[test]
fn public_host_snapshot_glass_shadow_clips_and_empty_reset() {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64).unwrap();
    let device = host.device();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let source = texture(
        device,
        (64, 64),
        format,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let destination = texture(
        device,
        (64, 64),
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let source_view = source.create_view(&Default::default());
    let destination_view = destination.create_view(&Default::default());
    let mut embedded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
    let text = mikui_text::BitmapTextSystem::new();
    let rect = Rect::new(Point::new(8.0, 8.0), Size::new(48.0, 48.0));
    let mut scene = Scene::new(Size::new(64.0, 64.0));
    scene.push_clip_rounded(rect, CornerRadii::all(16.0));
    let mut style = WgpuTheme::dark().glass_panel_style();
    style.tint = Color::TRANSPARENT;
    style.stroke.color = Color::TRANSPARENT;
    crate::components::glass_panel(&mut scene, rect, style, GlassMode::Blur);
    scene.pop_clip();
    let mut encoder = device.create_command_encoder(&Default::default());
    clear(&mut encoder, &source_view, wgpu::Color::BLUE);
    clear(&mut encoder, &destination_view, wgpu::Color::RED);
    embedded
        .render_into_with_backdrop(
            device,
            host.queue(),
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination,
            },
            &scene,
            &text,
        )
        .unwrap();
    host.queue().submit([encoder.finish()]);
    let bytes = read(device, host.queue(), &destination);
    assert_eq!(pixel(&bytes, 64, 32, 32), [0, 0, 255, 255]);
    assert_eq!(
        pixel(&bytes, 64, 9, 9),
        [255, 0, 0, 255],
        "rounded clip excludes panel and shadow"
    );
    assert_eq!(
        pixel(&bytes, 64, 2, 32),
        [255, 0, 0, 255],
        "scissor excludes shadow"
    );
    assert_eq!(
        embedded.last_frame_shadow_vertex_bytes(),
        408,
        "#722 counter remains separate"
    );
    let scratch_bytes = embedded.backdrop_scratch_bytes();
    let mut encoder = device.create_command_encoder(&Default::default());
    let empty = Scene::new(scene.viewport);
    embedded
        .render_into_with_backdrop(
            device,
            host.queue(),
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination,
            },
            &empty,
            &text,
        )
        .unwrap();
    assert_eq!(embedded.last_frame_shadow_vertex_bytes(), 0);
    assert_eq!(embedded.last_frame_ui_vertex_bytes(), 0);
    assert_eq!(
        embedded.backdrop_scratch_bytes(),
        scratch_bytes,
        "retained scratch is not a frame allocation"
    );
    // Fully clipped blur must not draw or contaminate the destination.
    scene.push_clip(Rect::new(Point::new(100.0, 100.0), Size::new(1.0, 1.0)));
    scene.backdrop(Backdrop {
        rect,
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 8.0,
        tint: Color::rgba(0.0, 1.0, 0.0, 1.0),
    });
    // Use only the fully clipped tail in a fresh scene.
    let clipped = Scene {
        primitives: scene.primitives[scene.primitives.len() - 2..].to_vec(),
        ..empty
    };
    embedded
        .render_into_with_backdrop(
            device,
            host.queue(),
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination,
            },
            &clipped,
            &text,
        )
        .unwrap();
    host.queue().submit([encoder.finish()]);
    assert_eq!(read(device, host.queue(), &destination), bytes);
}

#[test]
fn public_host_snapshot_adjacent_halos_preserve_order_and_transform() {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64).unwrap();
    let device = host.device();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let source = texture(
        device,
        (64, 64),
        format,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let destination = texture(
        device,
        (64, 64),
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let mut scene = Scene::new(Size::new(64.0, 64.0));
    let first = Backdrop {
        rect: Rect::new(Point::new(8.0, 8.0), Size::new(48.0, 48.0)),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 8.0,
        tint: Color::rgba(0.0, 0.0, 1.0, 1.0),
    };
    let shadow = crate::Shadow {
        rect: first.rect,
        blur_radius: 0.0,
        spread: 0.0,
        color: Color::TRANSPARENT,
        corner_radii: first.corner_radii,
        offset_x: 0.0,
        offset_y: 0.0,
    };
    scene.push(crate::Primitive::BackdropWithShadow {
        backdrop: first,
        shadow,
    });
    let second = Backdrop {
        rect: Rect::new(Point::new(28.0, 16.0), Size::new(16.0, 32.0)),
        tint: Color::rgba(0.0, 1.0, 0.0, 1.0),
        ..first
    };
    scene.push(crate::Primitive::BackdropWithShadow {
        backdrop: second,
        shadow: crate::Shadow {
            rect: second.rect,
            color: Color::rgba(1.0, 0.0, 0.0, 1.0),
            offset_x: -10.0,
            ..shadow
        },
    });
    let mut embedded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
    let text = mikui_text::BitmapTextSystem::new();
    let mut encoder = device.create_command_encoder(&Default::default());
    clear(
        &mut encoder,
        &source.create_view(&Default::default()),
        wgpu::Color::BLACK,
    );
    clear(
        &mut encoder,
        &destination.create_view(&Default::default()),
        wgpu::Color::BLACK,
    );
    embedded
        .render_into_with_backdrop(
            device,
            host.queue(),
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination,
            },
            &scene,
            &text,
        )
        .unwrap();
    host.queue().submit([encoder.finish()]);
    let bytes = read(device, host.queue(), &destination);
    let halo_over_blue = pixel(&bytes, 64, 20, 32);
    assert!(
        halo_over_blue[0] > 100 && halo_over_blue[2] < 200 && halo_over_blue[1] == 0,
        "second analytic halo paints over first panel: {halo_over_blue:?}"
    );
    assert_eq!(
        pixel(&bytes, 64, 32, 32),
        [0, 255, 0, 255],
        "second interior covers its own halo"
    );
    assert_eq!(pixel(&bytes, 64, 48, 32), [0, 0, 255, 255]);
    // Scale a halo panel about the origin. Both coverage and shadow must
    // follow the affine, while sampling stays in full-frame screen space.
    let mut transformed = Scene::new(scene.viewport);
    transformed.push_transform(crate::scene::NodeTransform {
        pivot: Point::new(0.0, 0.0),
        rotation: 0.0,
        scale: 2.0,
        opacity: 1.0,
    });
    transformed.push(crate::Primitive::BackdropWithShadow {
        backdrop: Backdrop {
            rect: Rect::new(Point::new(8.0, 8.0), Size::new(16.0, 16.0)),
            ..first
        },
        shadow,
    });
    transformed.pop_transform();
    let mut encoder = device.create_command_encoder(&Default::default());
    clear(
        &mut encoder,
        &destination.create_view(&Default::default()),
        wgpu::Color::BLACK,
    );
    embedded
        .render_into_with_backdrop(
            device,
            host.queue(),
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &source,
                destination: &destination,
            },
            &transformed,
            &text,
        )
        .unwrap();
    host.queue().submit([encoder.finish()]);
    let bytes = read(device, host.queue(), &destination);
    assert_eq!(
        pixel(&bytes, 64, 40, 40),
        [0, 0, 255, 255],
        "scaled coverage"
    );
    assert_eq!(
        pixel(&bytes, 64, 10, 10),
        [0, 0, 0, 255],
        "unscaled coverage not painted"
    );
}

// Empty control only. Blur measurements timestamp the actual horizontal-pass
// beginning and composite-pass end, using test-only hooks in BackdropBlur.
fn marker(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    queries: &wgpu::QuerySet,
    index: u32,
) {
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("#250 timestamp boundary"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
            query_set: queries,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: None,
        }),
        ..Default::default()
    }));
}

#[test]
#[ignore = "explicit offscreen GPU timing experiment; run release with --ignored --nocapture"]
fn profile_full_resolution_host_glass() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends();
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        apply_limit_buckets: false,
        ..Default::default()
    }))
    .expect("#250 timing adapter");
    let info = adapter.get_info();
    assert!(
        adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY),
        "#250 timing needs GPU timestamps"
    );
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..crate::render::device_descriptor(crate::render::device_limits(&adapter))
    }))
    .expect("#250 timestamp device");
    let period = queue.get_timestamp_period();
    assert!(period.is_finite() && period > 0.0);
    eprintln!("#250 timing adapter={info:?} period_ns={period} mode=offscreen timing=actual-passes source=8px-checkerboard samples=1 format=Rgba8Unorm dpr=1 cold=1 warm=30");
    let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count: 2,
    });
    let resolve = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        let source = texture(
            &device,
            (width, height),
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let target = texture(
            &device,
            (width, height),
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let source_view = source.create_view(&Default::default());
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        // A nonuniform source avoids measuring only a compressible solid
        // clear. Upload and host scene generation are outside the interval.
        let pixels: Vec<u8> = (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    if (x / 8 + y / 8) % 2 == 0 {
                        [255, 32, 0, 255]
                    } else {
                        [0, 64, 255, 255]
                    }
                })
            })
            .collect();
        queue.write_texture(
            source.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            source.size(),
        );
        clear(&mut encoder, &view, wgpu::Color::BLACK);
        queue.submit([encoder.finish()]);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let layout = build_clip_mask_bind_group_layout(&device);
        let clip = build_clip_mask_bind_group(&device, &layout, &[], 1.0, 1.0);
        // The first pass remains full-screen even for a quarter-area panel.
        // Radius changes tap spacing, not tap count or scratch resolution.
        for (case, radius, fraction) in [
            ("empty", 0.0, 1.0),
            ("small", 16.0, 1.0),
            ("large", 128.0, 1.0),
            ("quarter", 128.0, 0.5),
        ] {
            let setup = Instant::now();
            let mut blur = BackdropBlur::new(
                &device,
                wgpu::TextureFormat::Rgba8Unorm,
                width,
                height,
                1,
                &layout,
            );
            let setup_ms = setup.elapsed().as_secs_f64() * 1000.0;
            blur.timing_queries = Some(queries.clone());
            let panel = Backdrop {
                rect: Rect::new(
                    Point::new(0.0, 0.0),
                    Size::new(width as f32 * fraction, height as f32 * fraction),
                ),
                corner_radii: CornerRadii::all(12.0),
                blur_radius: radius,
                tint: Color::rgba(0.0, 0.0, 0.0, 0.2),
            };
            for frame in 0..31 {
                let mut encoder = device.create_command_encoder(&Default::default());
                if case == "empty" {
                    marker(&mut encoder, &view, &queries, 0);
                }
                let start = Instant::now();
                if case != "empty" {
                    blur.composite(
                        &device,
                        &mut encoder,
                        BackdropCompositeTarget {
                            source: &source_view,
                            draw_target: &view,
                            resolve_target: None,
                        },
                        &panel,
                        None,
                        1.0,
                        None,
                        (0, 0, width, height),
                        &clip,
                        |_| {},
                    );
                }
                let cpu_encode_ms = start.elapsed().as_secs_f64() * 1000.0;
                if case == "empty" {
                    marker(&mut encoder, &view, &queries, 1);
                }
                let wait = Instant::now();
                queue.submit([encoder.finish()]);
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let submit_wait_ms = wait.elapsed().as_secs_f64() * 1000.0;
                // Resolve after query completion, as in #694. Resolve/map
                // overhead is excluded from CPU encode and submit/wait.
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
                encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, 16);
                queue.submit([encoder.finish()]);
                let bytes = mapped(&device, &readback);
                let ticks: &[u64] = bytemuck::cast_slice(&bytes);
                assert!(ticks[1] > ticks[0], "invalid timestamp interval: {ticks:?}");
                let gpu_ms = (ticks[1] - ticks[0]) as f64 * f64::from(period) / 1e6;
                eprintln!("glass_sample width={width} height={height} case={case} radius={radius} area_fraction={} frame={frame} phase={} setup_ms={setup_ms:.6} cpu_encode_ms={cpu_encode_ms:.6} submit_wait_ms={submit_wait_ms:.6} gpu_pass_ms={gpu_ms:.6} scratch_bytes={} begin_tick={} end_tick={}", fraction*fraction, if frame==0 { "cold" } else { "warm" }, u64::from(width)*u64::from(height)*4, ticks[0],ticks[1]);
            }
        }
    }
}
