//! #464: internal integration proof, deliberately not a supported host API.
//! All draws use EmbeddedRenderer, without descriptor interception. The gate
//! rejects layers: Linear currently ignores their group opacity. See the report.

use super::embedded::{EmbeddedBackdropTarget, EmbeddedColorSpace, EmbeddedRenderer};
use super::offscreen::OffscreenRenderer;
use super::*;
use crate::types::{ImageSource, PlacedImage};
use crate::{Backdrop, Color, CornerRadii, Point, Quad, Size, Text};
use mikui_text::{BitmapTextSystem, TextSystem};

const W: u32 = 192;
const H: u32 = 192;
const SRGB: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const LINEAR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const USAGE: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC);

#[derive(Debug, PartialEq, Eq)]
enum Fallback {
    Format,
    ColorSpace,
    Shape,
    Usage,
    Capabilities,
    Viewport,
    Layers,
}

/// Test-only borrowed-target integration gate. No hidden target, copy, submit,
/// clear, resolve or present is added to EmbeddedRenderer. The host owns those.
struct TargetProof {
    renderer: EmbeddedRenderer,
}

impl TargetProof {
    fn new(
        device: &wgpu::Device,
        target: &wgpu::Texture,
        color_space: EmbeddedColorSpace,
    ) -> Result<Self, Fallback> {
        if !matches!(target.format(), LINEAR | SRGB) {
            return Err(Fallback::Format);
        }
        if color_space != EmbeddedColorSpace::Linear {
            return Err(Fallback::ColorSpace);
        }
        Self::validate_target(target)?;
        // Both formats are WebGPU core formats. Use device-enabled guarantees,
        // not an unrelated adapter's optional format capabilities.
        let features = target
            .format()
            .guaranteed_format_features(device.features());
        if !features.allowed_usages.contains(USAGE)
            || !features.flags.contains(
                wgpu::TextureFormatFeatureFlags::BLENDABLE
                    | wgpu::TextureFormatFeatureFlags::FILTERABLE,
            )
        {
            return Err(Fallback::Capabilities);
        }
        Ok(Self {
            renderer: EmbeddedRenderer::new(device, target.format(), color_space),
        })
    }

    fn validate_target(target: &wgpu::Texture) -> Result<(), Fallback> {
        if target.dimension() != wgpu::TextureDimension::D2
            || target.sample_count() != 1
            || target.mip_level_count() != 1
            || target.depth_or_array_layers() != 1
        {
            return Err(Fallback::Shape);
        }
        if !target.usage().contains(USAGE) {
            return Err(Fallback::Usage);
        }
        Ok(())
    }

    fn validate(&self, target: &wgpu::Texture, scene: &Scene) -> Result<(), Fallback> {
        if target.format() != self.renderer.target_format() {
            return Err(Fallback::Format);
        }
        Self::validate_target(target)?;
        if ![scene.viewport.width, scene.viewport.height]
            .into_iter()
            .all(|v| v.is_finite() && v >= 1.0)
        {
            return Err(Fallback::Viewport);
        }
        // Reject even malformed/empty scopes before any command or allocation.
        // A public opt-in must first implement their real group semantics.
        if scene.primitives.iter().any(|p| {
            matches!(
                p,
                crate::Primitive::PushLayer(_) | crate::Primitive::PopLayer
            )
        }) {
            return Err(Fallback::Layers);
        }
        Ok(())
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(w, h))
}

fn quad(scene: &mut Scene, bounds: Rect, fill: Color) {
    scene.quad(Quad {
        rect: bounds,
        fill,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
}

fn texture(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("#464 embedded host target"),
        size: wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: USAGE,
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

fn harness() -> OffscreenRenderer {
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backend, W, H).expect("#464 requires an adapter");
    if cfg!(target_os = "macos") {
        assert_eq!(host.adapter_info().backend, wgpu::Backend::Metal);
    } else {
        assert_eq!(host.adapter_info().backend, wgpu::Backend::Vulkan);
        assert_eq!(host.adapter_info().device_type, wgpu::DeviceType::Cpu);
    }
    host
}

fn raw(host: &OffscreenRenderer, target: &wgpu::Texture) -> Vec<u8> {
    let device = host.device();
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("#464 embedded raw storage"),
        size: u64::from(W * H * 4),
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
                bytes_per_row: Some(W * 4),
                rows_per_image: Some(H),
            },
        },
        target.size(),
    );
    host.queue().submit([encoder.finish()]);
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

fn present(
    host: &OffscreenRenderer,
    source: &wgpu::Texture,
    output_srgb: bool,
    transparent: bool,
    invert_encode: bool,
) -> Vec<u8> {
    let device = host.device();
    let format = if output_srgb { SRGB } else { LINEAR };
    let (pipeline, layout) = build_present_pipeline(device, format);
    let sampler = create_present_sampler(device);
    // invert_encode is a deliberate missing/double-transfer negative control.
    let flags = create_present_flags_buffer(device, output_srgb ^ invert_encode, transparent);
    let source_view = source.create_view(&Default::default());
    let group = create_present_bind_group(device, &layout, &source_view, &sampler, &flags);
    let output = host.texture().create_view(&wgpu::TextureViewDescriptor {
        format: Some(format),
        ..Default::default()
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    host.queue().submit([encoder.finish()]);
    host.read_rgba().unwrap()
}

fn pixel(bytes: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    bytes[i..i + 4].try_into().unwrap()
}

fn probes(bytes: &[u8]) -> Vec<[u8; 4]> {
    [
        (8, 8),
        (72, 88),
        (72, 72),
        (24, 112),
        (56, 112),
        (88, 112),
        (120, 112),
        (156, 28),
        (168, 40),
    ]
    .map(|(x, y)| pixel(bytes, x, y))
    .to_vec()
}

fn max_delta(a: &[u8], b: &[u8]) -> u8 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

fn scene(theme: &crate::WgpuTheme, image: u64) -> Scene {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    crate::components::card(
        &mut scene,
        rect(16.0, 16.0, 112.0, 72.0),
        crate::render::card_shadow_fixture::shadowed_card(theme),
    );
    scene.image(PlacedImage {
        rect: rect(144.0, 16.0, 32.0, 32.0),
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        corner_radii: CornerRadii::all(8.0),
        source: ImageSource::Host(image),
    });
    quad(
        &mut scene,
        rect(152.0, 24.0, 8.0, 8.0),
        Color::rgb(0.0, 1.0, 0.0),
    );
    for (x, color) in [
        (16.0, Color::rgba(0.0, 0.0, 0.0, 0.1)),
        (48.0, Color::rgba(1.0, 1.0, 1.0, 0.5)),
        (80.0, Color::rgb(0.5, 0.5, 0.5)),
        (112.0, Color::rgba(0.25, 0.25, 0.25, 0.5)),
    ] {
        quad(&mut scene, rect(x, 104.0, 24.0, 16.0), color);
    }
    // The same Primitive::Text is dispatched as bitmap or registered SFNT Slug.
    scene.push_clip_rounded(rect(16.0, 132.0, 112.0, 40.0), CornerRadii::all(4.0));
    scene.text(Text {
        rect: rect(20.0, 136.0, 100.0, 32.0),
        content: "Mag".into(),
        style: crate::TextStyle {
            font_size_px: 24.0,
            line_height_px: 28.0,
            color: theme.tokens.surface_foreground,
            ..theme.body_style()
        },
    });
    scene.pop_clip();
    scene
}

#[test]
fn actual_embedded_storage_present_text_and_transparency() {
    let host = harness();
    let device = host.device();
    let mut records = Vec::new();
    let mut bitmap_frames = Vec::new();
    for font_slug in [false, true] {
        if font_slug && !cfg!(feature = "slug") {
            continue;
        }
        let bitmap = BitmapTextSystem::new();
        #[cfg(feature = "slug")]
        let mut fonts = mikui_text::CompositeTextSystem::new();
        #[cfg(feature = "slug")]
        let face = fonts
            .register_sfnt_face(
                std::sync::Arc::from(
                    include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();
        let text: &dyn TextSystem = &bitmap;
        #[cfg(feature = "slug")]
        let text: &dyn TextSystem = if font_slug { &fonts } else { text };
        for dark in [true, false] {
            let theme = if dark {
                crate::WgpuTheme::dark()
            } else {
                crate::WgpuTheme::light()
            };
            for transparent in [false, true] {
                let mut baseline = Vec::new();
                for format in [LINEAR, SRGB] {
                    let target = texture(device, format);
                    let mut proof =
                        TargetProof::new(device, &target, EmbeddedColorSpace::Linear).unwrap();
                    assert_eq!(
                        crate::components::BlendSpace::from(proof.renderer.color_space()),
                        crate::components::BlendSpace::Linear
                    );
                    #[cfg(feature = "slug")]
                    if font_slug {
                        proof.renderer.set_slug_font(Some(face));
                    }
                    let image = super::image::upload_rgba8_srgb(
                        device,
                        host.queue(),
                        1,
                        1,
                        &[64, 128, 192, 128],
                    );
                    let image = proof.renderer.register_texture(device, &image);
                    let scene = scene(&theme, image.0);
                    proof.validate(&target, &scene).unwrap();
                    let view = target.create_view(&Default::default());
                    let mut first_display = Vec::new();
                    for repeat in 0..2 {
                        let mut encoder = device.create_command_encoder(&Default::default());
                        let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
                        clear(
                            &mut encoder,
                            &view,
                            if transparent {
                                wgpu::Color::TRANSPARENT
                            } else {
                                wgpu::Color {
                                    r: r as f64,
                                    g: g as f64,
                                    b: b as f64,
                                    a: 1.0,
                                }
                            },
                        );
                        proof.renderer.render_into(
                            device,
                            host.queue(),
                            &mut encoder,
                            &view,
                            (W, H),
                            &scene,
                            text,
                        );
                        host.queue().submit([encoder.finish()]);
                        let storage = raw(&host, &target);
                        let display = present(&host, &target, false, transparent, false);
                        let hardware = present(&host, &target, true, transparent, false);
                        assert!(max_delta(&display, &hardware) <= 1, "present views");
                        assert_eq!(pixel(&display, 156, 28), [0, 255, 0, 255]);
                        let image_pixel = pixel(&display, 168, 40);
                        assert!(
                            image_pixel[0] < image_pixel[1] && image_pixel[1] < image_pixel[2],
                            "sRGB image decode/sample"
                        );
                        if transparent {
                            for (actual, expected) in image_pixel.into_iter().zip([32, 64, 96, 128])
                            {
                                assert!(
                                    actual.abs_diff(expected) <= 2,
                                    "premultiplied image output"
                                );
                            }
                        }

                        assert_eq!(
                            pixel(&display, 144, 16),
                            pixel(&display, 8, 8),
                            "rounded image corner"
                        );
                        let text_pixels = (136..168)
                            .flat_map(|y| (20..120).map(move |x| (x, y)))
                            .filter(|&(x, y)| pixel(&display, x, y) != pixel(&display, 8, 8))
                            .count();
                        assert!(text_pixels > 50, "text lane must actually draw");
                        #[cfg(feature = "slug")]
                        assert!(proof.renderer.last_frame_slug_bytes() > 0); // card paths plus optional text
                        if transparent {
                            assert!(display
                                .iter()
                                .enumerate()
                                .all(|(i, &channel)| channel <= display[i / 4 * 4 + 3]));
                            assert_eq!(pixel(&display, 8, 8), [0; 4]);
                            assert!(pixel(&display, 56, 112)[0].abs_diff(128) <= 1);
                            assert!(pixel(&display, 120, 112)[0].abs_diff(32) <= 1);
                            assert!(pixel(&display, 120, 112)[3].abs_diff(128) <= 1);
                        } else {
                            assert!(
                                display.iter().skip(3).step_by(4).all(|&a| a == 255),
                                "opaque alpha over entire frame"
                            );
                        }
                        if !transparent && dark {
                            if format == LINEAR {
                                assert_eq!(pixel(&display, 8, 8), pixel(&display, 72, 88));
                            } else {
                                let [surface, halo, card] = [
                                    pixel(&display, 8, 8)[0],
                                    pixel(&display, 72, 88)[0],
                                    pixel(&display, 72, 72)[0],
                                ];
                                assert!(surface < halo && halo < card, "sRGB near-black headroom");
                                assert!(surface.abs_diff(10) <= 1);
                                assert!(pixel(&display, 24, 112)[0] < surface);
                            }
                        }
                        let missing = present(&host, &target, false, transparent, true);
                        let double = present(&host, &target, true, transparent, true);
                        assert!(pixel(&missing, 88, 112)[0] < 60);
                        assert!(pixel(&double, 88, 112)[0] > 180);
                        let wrong_alpha = present(&host, &target, true, false, false);
                        if transparent {
                            assert!(pixel(&wrong_alpha, 56, 112)[0] > 180);
                        }
                        if repeat == 0 {
                            first_display = display.clone();
                            if font_slug {
                                let bitmap: &Vec<u8> = &bitmap_frames[records.len() - 8];
                                let changed = (136..168)
                                    .flat_map(|y| (20..120).map(move |x| (x, y)))
                                    .filter(|&(x, y)| pixel(bitmap, x, y) != pixel(&display, x, y))
                                    .count();
                                assert!(
                                    changed > 50,
                                    "registered Slug text must differ from bitmap fallback"
                                );
                            } else {
                                bitmap_frames.push(display.clone());
                            }
                            if format == LINEAR {
                                baseline = display.clone();
                            }
                            records.push(serde_json::json!({"dark":dark,"transparent":transparent,"font_slug":font_slug,
                                "format":format!("{format:?}"),"raw":probes(&storage),"display":probes(&display),
                                "missing":probes(&missing),"double":probes(&double),"wrong_alpha":probes(&wrong_alpha),
                                "text_pixels":text_pixels,"present_view_max_delta":max_delta(&display,&hardware),
                                "baseline_max_delta":max_delta(&display,&baseline)}));
                            if let Ok(dir) = std::env::var("MIKUI_PRECISION_OUTPUT") {
                                let name =
                                    format!("embedded-{font_slug}-{dark}-{transparent}-{format:?}");
                                std::fs::create_dir_all(&dir).unwrap();
                                std::fs::write(format!("{dir}/{name}-raw.rgba"), &storage).unwrap();
                                std::fs::write(format!("{dir}/{name}-display.rgba"), &display)
                                    .unwrap();
                            }
                        } else {
                            // Reuse the renderer (including text and image caches) and target.
                            assert_eq!(display, first_display, "full-frame repeatability");
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "PRECISION_EMBEDDED_JSON={}",
        serde_json::json!({"adapter":format!("{:?}",host.adapter_info()),"slug_feature":cfg!(feature="slug"),
        "device_features":format!("{:?}",device.features()),
        "core_format_guarantees":([LINEAR,SRGB].map(|format| serde_json::json!({"format":format!("{format:?}"),
            "features":format!("{:?}",format.guaranteed_format_features(device.features()))}))),
        "records":records})
    );
}

#[test]
fn typed_fallback_and_real_layer_negative_control() {
    let host = harness();
    let device = host.device();
    let target = texture(device, SRGB);
    assert!(matches!(
        TargetProof::new(device, &target, EmbeddedColorSpace::EncodedUnorm),
        Err(Fallback::ColorSpace)
    ));
    let wrong = texture(device, wgpu::TextureFormat::Bgra8UnormSrgb);
    assert!(matches!(
        TargetProof::new(device, &wrong, EmbeddedColorSpace::Linear),
        Err(Fallback::Format)
    ));
    let proof = TargetProof::new(device, &target, EmbeddedColorSpace::Linear).unwrap();
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    assert_eq!(
        proof.validate(&texture(device, LINEAR), &scene),
        Err(Fallback::Format)
    );
    scene.viewport.width = f32::NAN;
    assert_eq!(proof.validate(&target, &scene), Err(Fallback::Viewport));
    scene.viewport.width = W as f32;
    let descriptor = |samples, usage| wgpu::TextureDescriptor {
        label: Some("#464 rejected target"),
        size: target.size(),
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format: SRGB,
        usage,
        view_formats: &[],
    };
    let unsampleable =
        device.create_texture(&descriptor(1, wgpu::TextureUsages::RENDER_ATTACHMENT));
    assert!(matches!(
        TargetProof::new(device, &unsampleable, EmbeddedColorSpace::Linear),
        Err(Fallback::Usage)
    ));
    let msaa = device.create_texture(&descriptor(4, wgpu::TextureUsages::RENDER_ATTACHMENT));
    assert!(matches!(
        TargetProof::new(device, &msaa, EmbeddedColorSpace::Linear),
        Err(Fallback::Shape)
    ));
    scene.push_layer_with_opacity(rect(16.0, 16.0, 32.0, 32.0), 0.0);
    quad(
        &mut scene,
        rect(16.0, 16.0, 32.0, 32.0),
        Color::rgb(1.0, 1.0, 1.0),
    );
    scene.pop_layer();
    assert_eq!(proof.validate(&target, &scene), Err(Fallback::Layers));
    // Bypass only the test gate to expose the actual blocker. Linear/sRGB
    // ignores opacity-zero; the existing encoded-UNORM path preserves it.
    let mut records = Vec::new();
    for (format, space) in [
        (SRGB, EmbeddedColorSpace::Linear),
        (LINEAR, EmbeddedColorSpace::EncodedUnorm),
    ] {
        let target = texture(device, format);
        let view = target.create_view(&Default::default());
        let mut renderer = EmbeddedRenderer::new(device, format, space);
        let mut encoder = device.create_command_encoder(&Default::default());
        clear(&mut encoder, &view, wgpu::Color::BLACK);
        renderer.render_into(
            device,
            host.queue(),
            &mut encoder,
            &view,
            (W, H),
            &scene,
            &BitmapTextSystem::new(),
        );
        host.queue().submit([encoder.finish()]);
        let actual = pixel(&raw(&host, &target), 24, 24);
        assert_eq!(
            actual,
            if format == SRGB {
                [255; 4]
            } else {
                [0, 0, 0, 255]
            }
        );
        records.push(serde_json::json!({"format":format!("{format:?}"),"opacity":0,"expected":[0,0,0,255],"actual":actual}));
    }
    // A caller cannot safely pair the encoded fragment lane with an sRGB
    // attachment: authored gray .5 is encoded in the shader AND on write.
    let mut encoded = EmbeddedRenderer::new(device, SRGB, EmbeddedColorSpace::EncodedUnorm);
    let mut gray = Scene::new(scene.viewport);
    quad(
        &mut gray,
        rect(16.0, 16.0, 32.0, 32.0),
        Color::rgb(0.5, 0.5, 0.5),
    );
    let view = target.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    clear(&mut encoder, &view, wgpu::Color::BLACK);
    encoded.render_into(
        device,
        host.queue(),
        &mut encoder,
        &view,
        (W, H),
        &gray,
        &BitmapTextSystem::new(),
    );
    host.queue().submit([encoder.finish()]);
    let double = pixel(&raw(&host, &target), 24, 24);
    assert!(double[0].abs_diff(188) <= 1);
    records
        .push(serde_json::json!({"negative":"encoded lane into sRGB target", "gray_half":double}));
    eprintln!(
        "PRECISION_EMBEDDED_LAYERS_JSON={}",
        serde_json::json!(records)
    );
}

// Independent IEC 61966-2-1 equations: do not call the renderer's Color or
// present helpers for the oracle. Q models each eight-bit attachment write.
fn reference_decode(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn reference_encode(c: f64) -> f64 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn reference_store(c: f64, format: wgpu::TextureFormat) -> u8 {
    let encoded = if format == SRGB {
        reference_encode(c)
    } else {
        c
    };
    (encoded.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn reference_load(byte: u8, format: wgpu::TextureFormat) -> f64 {
    let c = f64::from(byte) / 255.0;
    if format == SRGB {
        reference_decode(c)
    } else {
        c
    }
}

fn reference_source(c: f64, decodes: u32) -> f64 {
    (0..decodes).fold(c, |c, _| reference_decode(c))
}

fn reference_blur(
    formats: (wgpu::TextureFormat, wgpu::TextureFormat),
    transfers: (u32, u32),
    left: [f64; 3],
    right: [f64; 3],
    right_weight: f64,
) -> [u8; 4] {
    let (destination, source) = formats;
    let (source_decodes, present_encodes) = transfers;
    let mut rgba = [255; 4];
    for i in 0..3 {
        let sample = |c| {
            reference_load(
                reference_store(reference_source(c, source_decodes), source),
                source,
            )
        };
        let horizontal = sample(left[i]) * (1.0 - right_weight) + sample(right[i]) * right_weight;
        let scratch = reference_load(reference_store(horizontal, destination), destination);
        // All vertical taps at these probes see the same horizontal result.
        let output = reference_load(reference_store(scratch, destination), destination);
        let displayed = (0..present_encodes).fold(output, |c, _| reference_encode(c));
        rgba[i] = reference_store(displayed, LINEAR);
    }
    rgba
}

fn assert_blur_pixel(actual: [u8; 4], expected: [u8; 4]) {
    assert_eq!(actual[3], 255, "opaque blur alpha");
    assert!(
        max_delta(&actual, &expected) <= 2,
        "blur transfer: {actual:?}, expected {expected:?} +/- 2"
    );
}

#[test]
fn actual_embedded_blur_snapshot_and_host_resolve() {
    let host = harness();
    let device = host.device();
    let mut records = Vec::new();
    for (format, source_format) in [
        (LINEAR, LINEAR),
        (LINEAR, SRGB),
        (SRGB, LINEAR),
        (SRGB, SRGB),
    ] {
        // The extra controls are source-producer faults: omit the authored
        // sRGB decode, or decode twice. Storage/sampling still use the real API.
        let mut pairing = Vec::new();
        for (control, source_decodes) in [
            ("correct", 1),
            ("missing_source_decode", 0),
            ("double_source_decode", 2),
        ] {
            let target = texture(device, format);
            let source = texture(device, source_format);
            let mut proof = TargetProof::new(device, &target, EmbeddedColorSpace::Linear).unwrap();
            let mut snapshot_renderer = EmbeddedRenderer::new(
                device,
                source_format,
                if source_decodes == 0 {
                    EmbeddedColorSpace::EncodedUnorm
                } else {
                    EmbeddedColorSpace::Linear
                },
            );
            let mut snapshot = Scene::new(Size::new(W as f32, H as f32));
            quad(
                &mut snapshot,
                rect(96.0, 0.0, 96.0, H as f32),
                Color::rgb(1.0, 1.0, 1.0),
            );
            // A wide, colored midtone step makes both transfer and linear mixing
            // observable. Plateau probes isolate transfer; the edge tests the mix.
            let left = [0.25, 0.5, 0.75];
            let right = [0.75, 0.25, 0.5];
            for (x, color) in [(0.0, left), (96.0, right)] {
                let authored = color.map(|c| {
                    if source_decodes == 2 {
                        reference_decode(c)
                    } else {
                        c
                    }
                });
                quad(
                    &mut snapshot,
                    rect(x, 128.0, 96.0, 64.0),
                    Color::rgb(authored[0] as f32, authored[1] as f32, authored[2] as f32),
                );
            }
            let mut scene = Scene::new(snapshot.viewport);
            // This destination-only red draw must not leak into the host snapshot.
            quad(
                &mut scene,
                rect(64.0, 48.0, 64.0, 64.0),
                Color::rgb(1.0, 0.0, 0.0),
            );
            scene.push_clip_rounded(rect(64.0, 48.0, 64.0, 64.0), CornerRadii::all(8.0));
            scene.backdrop(Backdrop {
                rect: rect(64.0, 48.0, 64.0, 64.0),
                corner_radii: CornerRadii::all(8.0),
                blur_radius: 8.0,
                tint: Color::TRANSPARENT,
            });
            scene.pop_clip();
            quad(
                &mut scene,
                rect(88.0, 72.0, 16.0, 16.0),
                Color::rgb(0.0, 1.0, 0.0),
            );
            scene.backdrop(Backdrop {
                rect: rect(64.0, 136.0, 64.0, 40.0),
                corner_radii: CornerRadii::all(8.0),
                blur_radius: 8.0,
                tint: Color::TRANSPARENT,
            });
            proof.validate(&target, &scene).unwrap();
            let source_view = source.create_view(&Default::default());
            let target_view = target.create_view(&Default::default());
            let mut encoder = device.create_command_encoder(&Default::default());
            clear(&mut encoder, &source_view, wgpu::Color::BLACK);
            snapshot_renderer.render_into(
                device,
                host.queue(),
                &mut encoder,
                &source_view,
                (W, H),
                &snapshot,
                &BitmapTextSystem::new(),
            );
            // Host-owned 4x clear resolves into the matching single-sample target.
            // EmbeddedRenderer itself remains strictly 1x and loads that resolve.
            let msaa = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("#464 host-owned MSAA"),
                size: target.size(),
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let msaa_view = msaa.create_view(&Default::default());
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&target_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLUE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            }));
            proof
                .renderer
                .render_into_with_backdrop(
                    device,
                    host.queue(),
                    &mut encoder,
                    EmbeddedBackdropTarget {
                        source: &source,
                        destination: &target,
                    },
                    &scene,
                    &BitmapTextSystem::new(),
                )
                .unwrap();
            host.queue().submit([encoder.finish()]);
            let storage = raw(&host, &target);
            let display = present(&host, &target, false, false, false);
            let hardware = present(&host, &target, true, false, false);
            assert!(max_delta(&display, &hardware) <= 1);
            assert_eq!(
                pixel(&display, 8, 8),
                [0, 0, 255, 255],
                "host resolve survives Load"
            );
            assert_eq!(
                pixel(&display, 96, 80),
                [0, 255, 0, 255],
                "later UI remains sharp"
            );
            // Radius 8 at DPR 1 gives sigma 4 and nine unit-spaced taps.
            // At x=96 the center and positive taps are on the right of the step.
            // This is a geometric/kernel expectation, not a measured golden.
            let tail: f64 = (1..=4)
                .map(|i| (-0.5 * f64::from(i * i) / 16.0).exp())
                .sum();
            let right_weight = (1.0 + tail) / (1.0 + 2.0 * tail);
            let formats = (format, source_format);
            let blur = pixel(&display, 96, 96);
            let blur_expected = reference_blur(formats, (1, 1), [0.0; 3], [1.0; 3], right_weight);
            assert_blur_pixel(blur, blur_expected);
            let witnesses = [(80, 152, 0.0), (96, 152, right_weight), (112, 152, 1.0)];
            let mut midtones = Vec::new();
            for (x, y, weight) in witnesses {
                let actual = pixel(&display, x, y);
                let expected = reference_blur(formats, (source_decodes, 1), left, right, weight);
                let correct = reference_blur(formats, (1, 1), left, right, weight);
                assert_blur_pixel(actual, expected);
                let raw_expected = reference_blur(
                    formats,
                    (source_decodes, u32::from(format == SRGB)),
                    left,
                    right,
                    weight,
                );
                let raw_actual = pixel(&storage, x, y);
                assert_blur_pixel(raw_actual, raw_expected);
                if source_decodes != 1 {
                    assert!(
                        max_delta(&actual, &correct) >= 16,
                        "source fault must fail positive bounds"
                    );
                }
                midtones.push(serde_json::json!({"xy":[x,y],"actual":actual,"expected":expected,"correct_expected":correct,"raw":raw_actual,"raw_expected":raw_expected}));
            }
            let mut destination_controls = Vec::new();
            if source_decodes == 1 {
                for (name, output_srgb, encodes) in [
                    ("missing_destination_encode", false, 0),
                    ("double_destination_encode", true, 2),
                ] {
                    let wrong = present(&host, &target, output_srgb, false, true);
                    for (x, y, weight) in witnesses {
                        let actual = pixel(&wrong, x, y);
                        let expected = reference_blur(formats, (1, encodes), left, right, weight);
                        let correct = reference_blur(formats, (1, 1), left, right, weight);
                        assert_blur_pixel(actual, expected);
                        assert!(
                            max_delta(&actual, &correct) >= 16,
                            "destination fault must fail positive bounds"
                        );
                        destination_controls.push(serde_json::json!({"control":name,"xy":[x,y],"actual":actual,"expected":expected}));
                    }
                }
            }
            assert_eq!(
                proof.renderer.backdrop_scratch_bytes(),
                u64::from(W * H * 4)
            );
            // The API rejects source/destination aliasing before touching commands.
            let mut encoder = device.create_command_encoder(&Default::default());
            assert_eq!(
                proof.renderer.render_into_with_backdrop(
                    device,
                    host.queue(),
                    &mut encoder,
                    EmbeddedBackdropTarget {
                        source: &target,
                        destination: &target
                    },
                    &scene,
                    &BitmapTextSystem::new()
                ),
                Err(super::embedded::EmbeddedBackdropError::AliasedTextures)
            );
            let before = raw(&host, &source);
            assert_eq!(pixel(&before, 8, 8), [0, 0, 0, 255]);
            assert_eq!(pixel(&before, 180, 8), [255; 4]);
            for (x, color) in [(80, left), (112, right)] {
                let expected = color
                    .map(|c| reference_store(reference_source(c, source_decodes), source_format));
                let actual = pixel(&before, x, 152);
                assert!(
                    max_delta(&actual[..3], &expected) <= 1,
                    "raw source midtone: {actual:?}, expected {expected:?}"
                );
                assert_eq!(actual[3], 255);
            }
            proof.renderer.release_backdrop_resources();
            assert_eq!(proof.renderer.backdrop_scratch_bytes(), 0);
            assert_eq!(
                before,
                raw(&host, &source),
                "snapshot remains host-owned and unchanged"
            );
            if let Ok(dir) = std::env::var("MIKUI_PRECISION_OUTPUT") {
                std::fs::create_dir_all(&dir).unwrap();
                let name = format!("blur-{format:?}-{source_format:?}-{control}");
                for (boundary, bytes) in [
                    ("source", &before),
                    ("raw", &storage),
                    ("display", &display),
                ] {
                    std::fs::write(format!("{dir}/{name}-{boundary}.rgba"), bytes).unwrap();
                }
            }
            pairing.push(serde_json::json!({"control":control,"source_decodes":source_decodes,"blur":blur,"blur_expected":blur_expected,
            "midtones":midtones,"source_left":pixel(&before,80,152),"source_right":pixel(&before,112,152),
            "destination_controls":destination_controls,
            "untouched":pixel(&display,8,8),"foreground":pixel(&display,96,80),"present_view_max_delta":max_delta(&display,&hardware)}));
        }
        records.push(serde_json::json!({"format":format!("{format:?}"),"source_format":format!("{source_format:?}"),
            "tolerance":2,"cases":pairing}));
    }
    eprintln!(
        "PRECISION_EMBEDDED_BLUR_JSON={}",
        serde_json::json!(records)
    );
}

#[path = "precision_embedded_layers_gpu.rs"]
mod layers;

#[path = "precision_card_gpu.rs"]
mod card_visibility;
