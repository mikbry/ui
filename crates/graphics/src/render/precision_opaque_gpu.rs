//! #464: native opaque storage, resolve, and present regression tests.
//! Exercises the original resolve/transfer gate and the production native frame
//! on a GPU texture in place of a window surface.

use super::image::{upload_rgba8_srgb, ImageTextures};
use super::offscreen::OffscreenRenderer;
use super::*;
use crate::scene::{ImageSource, PlacedImage, Primitive, Quad, Text};
use crate::types::{Color, Point, Size};
use mikui_text::BitmapTextSystem;

const W: u32 = 192;
const H: u32 = 128;
const CANDIDATE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(w, h))
}

fn scene(theme: &crate::WgpuTheme, image: u64) -> Scene {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    crate::components::card(
        &mut scene,
        rect(16.0, 16.0, 112.0, 72.0),
        crate::render::card_shadow_fixture::shadowed_card(theme),
    );
    scene.text(Text {
        rect: rect(28.0, 32.0, 88.0, 24.0),
        content: "Opaque".into(),
        style: theme.body_style(),
    });
    scene.image(PlacedImage {
        rect: rect(144.0, 16.0, 32.0, 32.0),
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        corner_radii: CornerRadii::all(8.0),
        source: ImageSource::Host(image),
    });
    // Later UI must survive switching from the image lane back to triangles.
    scene.quad(Quad {
        rect: rect(152.0, 24.0, 8.0, 8.0),
        fill: Color::rgba(0.0, 1.0, 0.0, 1.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    // Precision control, kept outside the card: identical scene/alpha in both
    // formats, without retuning any component token or parity fixture (#452).
    scene.quad(Quad {
        rect: rect(16.0, 104.0, 32.0, 16.0),
        fill: Color::rgba(0.0, 0.0, 0.0, 0.1),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    scene
}

struct OpaqueFrame {
    source: wgpu::Texture,
    source_view: wgpu::TextureView,
    msaa_view: Option<wgpu::TextureView>,
    ui: wgpu::RenderPipeline,
    image: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    #[cfg(feature = "slug")]
    slug: SlugAdapter,
    draws: Vec<LaneDraw>,
    clear: wgpu::Color,
}

impl OpaqueFrame {
    fn new(
        host: &OffscreenRenderer,
        format: wgpu::TextureFormat,
        samples: u32,
        dark: bool,
    ) -> Self {
        let device = host.device();
        let texture = |sample_count| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("#464 opaque attachment"),
                size: wgpu::Extent3d {
                    width: W,
                    height: H,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: if sample_count == 1 {
                    wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC
                } else {
                    wgpu::TextureUsages::RENDER_ATTACHMENT
                },
                view_formats: &[],
            })
        };
        let source = texture(1);
        let source_view = source.create_view(&Default::default());
        let msaa_view = (samples > 1).then(|| texture(samples).create_view(&Default::default()));
        let mask_layout = build_clip_mask_bind_group_layout(device);
        let mask = build_clip_mask_bind_group(device, &mask_layout, &[], W as f32, H as f32);
        let ui = build_ui_pipeline_clip_masked(
            device,
            format,
            samples,
            "fs_ui_triangles_clip_masked",
            &mask_layout,
        );
        let shadow = build_shadow_pipeline_clip_masked(
            device,
            format,
            samples,
            "fs_shadow_clip_masked",
            &mask_layout,
        );
        let mut images = ImageTextures::new(device);
        let image = build_image_pipeline_clip_masked(
            device,
            format,
            samples,
            images.bind_group_layout(),
            "fs_image_clip_masked",
            &mask_layout,
        );
        let image_view = upload_rgba8_srgb(device, host.queue(), 1, 1, &[64, 128, 192, 128]);
        let handle = images.register_host_texture(device, &image_view);
        #[cfg(feature = "slug")]
        let slug = SlugAdapter::with_fragment_entry_point_clip_masked(
            device,
            format,
            "fs_slug",
            "fs_slug_clip_masked",
            samples,
            &mask_layout,
        );
        let theme = if dark {
            crate::WgpuTheme::dark()
        } else {
            crate::WgpuTheme::light()
        };
        let scene = scene(&theme, handle);
        let mut draws = Vec::new();
        // This fixture has no scope markers. Keep its actual primitive order,
        // and use the same vertex/paint seams as the native command builder.
        for primitive in &scene.primitives {
            match primitive {
                Primitive::Shadow(s) => {
                    let vertices = shadow_vertices(s, W as f32, H as f32, 1.0, None);
                    draws.push(LaneDraw::Shadow {
                        buffer: shadow_vertex_buffer(device, &vertices).unwrap(),
                        vertex_count: vertices.len() as u32,
                        clip: None,
                        mask_bind_group: mask.clone(),
                    });
                }
                Primitive::Image(placed) => draws.push(LaneDraw::Image {
                    buffer: image_vertex_buffer(device, placed, W as f32, H as f32, None),
                    bind_group: images
                        .resolve(device, host.queue(), &placed.source)
                        .unwrap()
                        .clone(),
                    clip: None,
                    mask_bind_group: mask.clone(),
                }),
                #[cfg(feature = "slug")]
                Primitive::VectorPath(path) => {
                    let (paints, rotation) = vector_path_paints(&[(path, None)], None);
                    for prepared in slug.prepare_vector_paints(
                        device,
                        host.queue(),
                        [W as f32, H as f32],
                        1.0,
                        &paints,
                        rotation,
                    ) {
                        draws.push(LaneDraw::Slug(prepared, None, mask.clone()));
                    }
                }
                _ => {
                    let triangles = tessellate_primitives_with_scale(
                        std::slice::from_ref(primitive),
                        &BitmapTextSystem::new(),
                        1.0,
                        1.0,
                    );
                    let vertices = gui_vertices(&triangles, W as f32, H as f32, None);
                    assert!(!vertices.is_empty(), "fixture primitive must draw");
                    draws.push(LaneDraw::Triangles {
                        buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("#464 opaque UI"),
                            contents: bytemuck::cast_slice(&vertices),
                            usage: wgpu::BufferUsages::VERTEX,
                        }),
                        vertex_count: vertices.len() as u32,
                        clip: None,
                        mask_bind_group: mask.clone(),
                    });
                }
            }
        }
        // A hard diagonal gives MSAA actual fractional geometric coverage;
        // the earlier flat study and a uniform clear cannot exercise that.
        let vertices = gui_vertices(
            &[GuiTriangle::solid(
                [
                    Point::new(144.0, 80.0),
                    Point::new(180.0, 116.0),
                    Point::new(144.0, 116.0),
                ],
                if dark {
                    Color::rgba(1.0, 1.0, 1.0, 0.5)
                } else {
                    Color::rgba(0.0, 0.0, 0.0, 0.5)
                },
            )],
            W as f32,
            H as f32,
            None,
        );
        draws.push(LaneDraw::Triangles {
            buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("#464 geometric MSAA control"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            vertex_count: vertices.len() as u32,
            clip: None,
            mask_bind_group: mask,
        });
        let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
        Self {
            source,
            source_view,
            msaa_view,
            ui,
            image,
            shadow,
            #[cfg(feature = "slug")]
            slug,
            draws,
            clear: wgpu::Color {
                r: r as f64,
                g: g as f64,
                b: b as f64,
                a: 1.0,
            },
        }
    }

    fn render(&self, host: &OffscreenRenderer, output: wgpu::TextureFormat) -> Vec<u8> {
        let device = host.device();
        let mut encoder = device.create_command_encoder(&Default::default());
        draw_pass_segment(
            &mut encoder,
            &UiPassTarget {
                intermediate_view: Some(&self.source_view),
                msaa_color_view: self.msaa_view.as_ref(),
                clear: self.clear,
            },
            &mut false,
            &self.ui,
            &self.image,
            &self.shadow,
            #[cfg(feature = "slug")]
            &self.slug,
            #[cfg(feature = "slug")]
            None,
            &self.draws,
            W,
            H,
        );
        if let Some(msaa) = &self.msaa_view {
            force_msaa_resolve(&mut encoder, msaa, &self.source_view);
        }
        let (pipeline, layout) = build_present_pipeline(device, output);
        let sampler = create_present_sampler(device);
        let flags = create_present_flags_buffer(device, output.is_srgb(), false);
        let group = create_present_bind_group(device, &layout, &self.source_view, &sampler, &flags);
        let view = host.texture().create_view(&wgpu::TextureViewDescriptor {
            format: Some(output),
            ..Default::default()
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("#464 opaque present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
        host.read_rgba().expect("opaque present readback")
    }

    fn raw(&self, host: &OffscreenRenderer) -> Vec<u8> {
        read_attachment(host.device(), host.queue(), &self.source)
    }
}

fn read_attachment(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<u8> {
    // Texture-to-buffer copies preserve storage bytes without a decode or
    // encode. Keep this separate from the display-byte harness target.
    let bytes_per_row = texture.width() * 4;
    assert_eq!(bytes_per_row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("#464 raw attachment bytes"),
        size: u64::from(bytes_per_row) * u64::from(texture.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(texture.height()),
            },
        },
        texture.size(),
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    bytes
}

fn pixel(bytes: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    bytes[i..i + 4].try_into().unwrap()
}

fn diff(a: &[u8], b: &[u8]) -> serde_json::Value {
    let differences: Vec<_> = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).collect();
    serde_json::json!({
        "max_channel_delta": differences.iter().max().unwrap(),
        "changed_channels": differences.iter().filter(|&&d| d != 0).count(),
        "mean_channel_delta": differences.iter().map(|&d| d as u64).sum::<u64>() as f64 / a.len() as f64,
    })
}

fn probes(bytes: &[u8]) -> Vec<[u8; 4]> {
    [
        (8, 8),
        (72, 88),
        (72, 72),
        (24, 112),
        (168, 40),
        (156, 28),
        (160, 96),
    ]
    .map(|(x, y)| pixel(bytes, x, y))
    .to_vec()
}

#[test]
fn opaque_scene_msaa_and_present_compatibility() {
    assert_eq!(
        INTERMEDIATE_FORMAT,
        wgpu::TextureFormat::Rgba8Unorm,
        "baseline must remain stable"
    );
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host =
        OffscreenRenderer::with_backends(backend, W, H).expect("#464 requires a real adapter");
    let info = host.adapter_info();
    if cfg!(target_os = "macos") {
        assert_eq!(info.backend, wgpu::Backend::Metal);
    } else {
        assert_eq!(info.backend, wgpu::Backend::Vulkan);
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    }
    eprintln!(
        "#464 opaque adapter: {info:?}; slug={}",
        cfg!(feature = "slug")
    );
    let mut records = Vec::new();
    for dark in [true, false] {
        let mut single = Vec::new();
        for samples in [1, 4] {
            let mut baseline = Vec::new();
            let candidate =
                (samples == 1 || info.backend == wgpu::Backend::Metal).then_some(CANDIDATE);
            for format in std::iter::once(INTERMEDIATE_FORMAT).chain(candidate) {
                let frame = OpaqueFrame::new(&host, format, samples, dark);
                let display = frame.render(&host, wgpu::TextureFormat::Rgba8Unorm);
                let srgb_display = frame.render(&host, CANDIDATE);
                assert!(
                    display
                        .iter()
                        .zip(&srgb_display)
                        .all(|(a, b)| a.abs_diff(*b) <= 1),
                    "present views must agree: {}",
                    diff(&display, &srgb_display)
                );
                assert_eq!(
                    display,
                    frame.render(&host, wgpu::TextureFormat::Rgba8Unorm),
                    "reused attachments must render deterministically"
                );
                let raw = frame.raw(&host);
                assert!(display.iter().skip(3).step_by(4).all(|&alpha| alpha == 255));
                assert_eq!(
                    pixel(&display, 156, 28),
                    [0, 255, 0, 255],
                    "foreground after image lane"
                );
                assert_eq!(
                    pixel(&display, 144, 16),
                    pixel(&display, 8, 8),
                    "rounded image corner excludes source"
                );
                if dark {
                    if format == INTERMEDIATE_FORMAT {
                        assert_eq!(
                            pixel(&display, 8, 8),
                            pixel(&display, 24, 112),
                            "linear8 erases faint occlusion"
                        );
                    } else {
                        assert!(
                            pixel(&display, 24, 112)[0] < pixel(&display, 8, 8)[0],
                            "candidate preserves near-black occlusion"
                        );
                        assert!(
                            pixel(&display, 8, 8)[0].abs_diff(10) <= 1,
                            "no double encoding"
                        );
                        assert!(
                            pixel(&display, 8, 8)[0] < pixel(&display, 72, 88)[0]
                                && pixel(&display, 72, 88)[0] < pixel(&display, 72, 72)[0],
                            "current spatial shadow must fit between surface and card"
                        );
                    }
                }
                let index = usize::from(format == CANDIDATE);
                let msaa_diff = if samples == 1 {
                    single.push(display.clone());
                    serde_json::Value::Null
                } else {
                    for (x, y) in [(8, 8), (72, 72), (24, 112), (168, 40), (156, 28)] {
                        assert!(
                            pixel(&display, x, y)
                                .iter()
                                .zip(pixel(&single[index], x, y))
                                .all(|(a, b)| a.abs_diff(b) <= 1),
                            "MSAA must preserve flat interiors"
                        );
                    }
                    assert_ne!(
                        pixel(&display, 160, 96),
                        pixel(&single[index], 160, 96),
                        "MSAA must exercise partial geometric coverage"
                    );
                    diff(&single[index], &display)
                };
                let baseline_diff = if format == INTERMEDIATE_FORMAT {
                    baseline = display.clone();
                    serde_json::Value::Null
                } else {
                    diff(&baseline, &display)
                };
                records.push(serde_json::json!({
                    "theme": if dark { "dark" } else { "light" }, "samples": samples,
                    "storage": format!("{format:?}"), "raw_probes": probes(&raw),
                    "display_probes": probes(&display), "present_view_diff": diff(&display, &srgb_display),
                    "halo_vertical_display": (88..=92).map(|y| pixel(&display, 72, y)).collect::<Vec<_>>(),
                    "vs_linear8": baseline_diff, "vs_1x": msaa_diff,
                }));
                if let Some(directory) = std::env::var_os("MIKUI_PRECISION_OUTPUT") {
                    let directory = std::path::PathBuf::from(directory);
                    std::fs::create_dir_all(&directory).unwrap();
                    let stem = format!(
                        "{}-{format:?}-{samples}x",
                        if dark { "dark" } else { "light" }
                    );
                    std::fs::write(directory.join(format!("{stem}-raw.rgba")), raw).unwrap();
                    std::fs::write(directory.join(format!("{stem}-display.rgba")), display)
                        .unwrap();
                }
            }
        }
    }
    eprintln!(
        "PRECISION_OPAQUE_JSON={}",
        serde_json::json!({
            "adapter": format!("{info:?}"), "slug": cfg!(feature = "slug"), "width": W, "height": H,
            "probe_order": ["surface", "card_halo", "card_interior", "black_10pct", "image", "foreground", "diagonal_edge"],
            "records": records,
        })
    );
}

fn scoped_scene(theme: &crate::WgpuTheme, image: u64) -> Scene {
    let mut scene = scene(theme, image);
    let fill = |bounds, color| Quad {
        rect: bounds,
        fill: color,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    };
    let group = rect(140.0, 52.0, 44.0, 40.0);
    scene.push_clip_rounded(group, CornerRadii::all(12.0));
    scene.push_clip_rounded(rect(148.0, 56.0, 32.0, 28.0), CornerRadii::all(8.0));
    scene.push_layer_with_opacity(group, 0.5);
    scene.quad(fill(group, Color::rgba(0.7, 0.3, 0.15, 1.0)));
    scene.pop_layer();
    scene.pop_clip();
    scene.pop_clip();

    let hidden = rect(144.0, 96.0, 30.0, 24.0);
    scene.push_layer_with_opacity(hidden, 0.0);
    scene.quad(fill(hidden, Color::rgba(1.0, 0.0, 0.0, 1.0)));
    scene.pop_layer();

    scene.quad(fill(
        rect(112.0, 96.0, 24.0, 28.0),
        Color::rgba(1.0, 1.0, 1.0, 1.0),
    ));
    scene.backdrop(Backdrop {
        rect: rect(96.0, 100.0, 32.0, 20.0),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 4.0,
        tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
    });
    scene
}

#[test]
fn native_frame_preserves_dark_elevation_with_clips_blur_layers_and_resize() {
    pollster::block_on(async {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        let instance = wgpu::Instance::new(descriptor);
        let adapter = instance
            .request_adapter(&Default::default())
            .await
            .expect("#464 native adapter");
        let (device, queue) = adapter
            .request_device(&device_descriptor(device_limits(&adapter)))
            .await
            .unwrap();
        let info = adapter.get_info();
        let candidate_features = adapter.get_texture_format_features(CANDIDATE);
        let preferred_samples = pick_sample_count(
            adapter
                .get_texture_format_features(INTERMEDIATE_FORMAT)
                .flags,
            MSAA_SAMPLE_COUNT_PREF,
            adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::MULTISAMPLED_SHADING),
        );

        let theme = crate::WgpuTheme::dark();
        let bitmap = BitmapTextSystem::new();
        #[cfg(feature = "slug")]
        let mut fonts = mikui_text::CompositeTextSystem::new();
        #[cfg(feature = "slug")]
        let face = fonts
            .register_sfnt_face(
                Arc::from(
                    include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();

        // Always exercise the copy-based 1x compositor, plus the production
        // sample-indexed path when the adapter supports it.
        for samples in
            std::iter::once(1).chain((preferred_samples > 1).then_some(preferred_samples))
        {
            for use_slug in [false, true] {
                if use_slug && !cfg!(feature = "slug") {
                    continue;
                }
                let text: &dyn TextSystem = &bitmap;
                #[cfg(feature = "slug")]
                let text: &dyn TextSystem = if use_slug { &fonts } else { text };

                let mut reference = Vec::new();
                for output in [
                    wgpu::TextureFormat::Rgba8Unorm,
                    wgpu::TextureFormat::Bgra8UnormSrgb,
                ] {
                    let config = wgpu::SurfaceConfiguration {
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                        format: output,
                        color_space: wgpu::SurfaceColorSpace::Auto,
                        width: W,
                        height: H,
                        present_mode: wgpu::PresentMode::Fifo,
                        alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                        view_formats: vec![],
                        desired_maximum_frame_latency: 2,
                    };
                    let selected = pick_intermediate_format(
                        &config,
                        false,
                        info.backend,
                        samples,
                        candidate_features,
                    );
                    let expected = if samples == 1 || info.backend == wgpu::Backend::Metal {
                        CANDIDATE
                    } else {
                        INTERMEDIATE_FORMAT
                    };
                    assert_eq!(selected, expected, "{info:?} {samples}x");
                    // Vulkan MSAA renders the selected linear fallback once.
                    // At 1x and on Metal MSAA, compare the candidate to legacy.
                    let candidate = (selected != INTERMEDIATE_FORMAT).then_some(selected);
                    for (storage_index, storage) in std::iter::once(INTERMEDIATE_FORMAT)
                        .chain(candidate)
                        .enumerate()
                    {
                        let mut frame = NativeFrame::new(
                            device.clone(),
                            queue.clone(),
                            output,
                            false,
                            storage,
                            samples,
                            (W, H),
                        );
                        #[cfg(feature = "slug")]
                        if use_slug {
                            frame.slug_font_id = Some(face);
                        }
                        frame.set_clear_color(theme.tokens.surface);
                        let image = upload_rgba8_srgb(&device, &queue, 1, 1, &[72, 131, 197, 255]);
                        let handle = frame.image_textures.register_host_texture(&device, &image);

                        for (width, height) in [(W, H), (W + 64, H + 16)] {
                            if width != W {
                                frame.resize(width, height);
                            }
                            let mut scene = scoped_scene(&theme, handle);
                            scene.viewport = Size::new(width as f32, height as f32);
                            let target = device.create_texture(&wgpu::TextureDescriptor {
                                label: Some("#464 native frame output"),
                                size: wgpu::Extent3d {
                                    width,
                                    height,
                                    depth_or_array_layers: 1,
                                },
                                mip_level_count: 1,
                                sample_count: 1,
                                dimension: wgpu::TextureDimension::D2,
                                format: output,
                                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                                    | wgpu::TextureUsages::COPY_SRC,
                                view_formats: &[],
                            });
                            validate_layer_primitives(&scene.primitives).unwrap();
                            let view = target.create_view(&Default::default());
                            queue.submit([frame.encode(&scene, text, &view)]);
                            let mut bytes = read_attachment(&device, &queue, &target);
                            if output == wgpu::TextureFormat::Bgra8UnormSrgb {
                                for offset in (0..bytes.len()).step_by(4) {
                                    bytes.swap(offset, offset + 2);
                                }
                            }
                            let pixel = |x, y| {
                                let offset = ((y * width + x) * 4) as usize;
                                <[u8; 4]>::try_from(&bytes[offset..offset + 4]).unwrap()
                            };
                            let [surface, halo, card] =
                                [pixel(8, 8), pixel(72, 88), pixel(72, 72)].map(|p| p[0]);
                            eprintln!("#464 native {info:?} {storage:?} → {output:?} {samples}x slug={use_slug} {width}x{height}: surface={surface} halo={halo} card={card}");
                            assert!(bytes.iter().skip(3).step_by(4).all(|&alpha| alpha == 255));
                            assert_eq!(pixel(152, 108), pixel(8, 8), "zero opacity");
                            assert_eq!(pixel(145, 68), pixel(8, 8), "inner rounded clip");
                            assert_eq!(pixel(149, 57), pixel(8, 8), "rounded corner");
                            assert_eq!(pixel(156, 28), [0, 255, 0, 255], "paint order");
                            assert!(
                                (32..210).contains(&pixel(110, 108)[0]),
                                "blur samples across the edge"
                            );
                            assert!(
                                pixel(113, 108)[0] < 250,
                                "blur composites over the white side"
                            );

                            if storage == CANDIDATE {
                                assert!(surface.abs_diff(10) <= 1 && surface < halo && halo < card);
                                for (actual, expected) in
                                    pixel(158, 68).into_iter().zip([94u8, 43, 24, 255])
                                {
                                    assert!(
                                        actual.abs_diff(expected) <= 2,
                                        "disabled group opacity: {:?}",
                                        pixel(158, 68)
                                    );
                                }
                                for (actual, expected) in
                                    pixel(168, 40).into_iter().zip([72u8, 131, 197, 255])
                                {
                                    assert!(actual.abs_diff(expected) <= 1, "image transfer");
                                }
                                assert!(
                                    (32..=55).any(|y| (28..=112).any(|x| pixel(x, y)[0] > 80)),
                                    "text pixels"
                                );
                            } else {
                                assert_eq!(surface, halo, "legacy control");
                            }
                            if output == wgpu::TextureFormat::Rgba8Unorm {
                                reference.push(bytes);
                            } else {
                                let index = 2 * storage_index + usize::from(width != W);
                                assert!(
                                    bytes
                                        .iter()
                                        .zip(&reference[index])
                                        .all(|(a, b)| a.abs_diff(*b) <= 1),
                                    "shader and attachment present transfer differ"
                                );
                            }
                        }
                    }
                }
            }
        }
    });
}
