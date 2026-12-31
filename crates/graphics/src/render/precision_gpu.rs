//! #464: compare storage through real UI + present pipelines, without changing
//! renderer defaults. Flat probes deliberately exclude blur/edge coverage and
//! Slug geometry: this is a precision experiment, not a card screenshot oracle.
//! Run with `--features gpu-tests --lib precision_gpu -- --nocapture`.

use super::offscreen::OffscreenRenderer;
use super::{
    build_present_pipeline, build_ui_pipeline, create_present_bind_group,
    create_present_flags_buffer, create_present_sampler, gui_vertices, GuiTriangle,
    INTERMEDIATE_FORMAT,
};
use crate::theme::WgpuTheme;
use crate::types::{linear_alpha_for_srgb_blend, Color, Point};
use wgpu::util::DeviceExt;

const W: u32 = 48;
const H: u32 = 16;

fn quad(left: f32, right: f32, color: Color) -> [GuiTriangle; 2] {
    let a = Point::new(left, 0.0);
    let b = Point::new(right, 0.0);
    let c = Point::new(left, H as f32);
    let d = Point::new(right, H as f32);
    [
        GuiTriangle::solid([a, b, c], color),
        GuiTriangle::solid([b, d, c], color),
    ]
}

// Three adjacent flat regions: untouched surface, overlay, overlay + card.
// `overlay.a` is the effective alpha AFTER shadow coverage / the 0.6 factor.
fn probe(
    renderer: &OffscreenRenderer,
    format: wgpu::TextureFormat,
    samples: u32,
    encoded_direct: bool,
    overlay: Color,
) -> [[u8; 4]; 3] {
    let device = renderer.device();
    let theme = WgpuTheme::dark();
    let [r, g, b, _] = theme.tokens.surface.to_linear_rgba();
    let clear = if encoded_direct {
        [
            theme.tokens.surface.r,
            theme.tokens.surface.g,
            theme.tokens.surface.b,
        ]
    } else {
        [r, g, b]
    };
    let texture = |sample_count| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("#464 isolated candidate"),
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    };
    let source = texture(1);
    let source_view = source.create_view(&Default::default());
    let msaa = (samples > 1).then(|| texture(samples));
    let msaa_view = msaa.as_ref().map(|t| t.create_view(&Default::default()));
    let entry = if encoded_direct {
        "fs_ui_triangles_encode_srgb"
    } else {
        "fs_ui_triangles"
    };
    let pipeline = build_ui_pipeline(device, format, samples, entry);
    let mut triangles = quad(16.0, 48.0, overlay).to_vec();
    triangles.extend(quad(32.0, 48.0, theme.tokens.card_fill));
    let vertices = gui_vertices(&triangles, W as f32, H as f32, None);
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("#464 probes"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("#464 storage"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: msaa_view.as_ref().unwrap_or(&source_view),
                depth_slice: None,
                resolve_target: msaa_view.as_ref().map(|_| &source_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: clear[0] as f64,
                        g: clear[1] as f64,
                        b: clear[2] as f64,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..vertices.len() as u32, 0..1);
    }
    renderer.queue().submit(Some(encoder.finish()));
    // For the encoded-direct control, an sRGB attachment view + no manual
    // encode would re-encode. Instead sample the encoded source through the
    // shader's pass-through branch into the plain UNORM target.
    let (present, layout) = build_present_pipeline(device, renderer.format());
    let sampler = create_present_sampler(device);
    let flags = create_present_flags_buffer(device, encoded_direct, false);
    let group = create_present_bind_group(device, &layout, &source_view, &sampler, &flags);
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("#464 display-byte readback"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: renderer.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&present);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    renderer.queue().submit(Some(encoder.finish()));
    let bytes = renderer.read_rgba().expect("#464 readback");
    [8, 24, 40].map(|x| {
        let index = ((H / 2 * W + x) * 4) as usize;
        bytes[index..index + 4].try_into().unwrap()
    })
}

#[test]
fn near_black_storage_and_present_comparison() {
    let backends = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let renderer =
        OffscreenRenderer::with_backends(backends, W, H).expect("#464 needs a real adapter");
    eprintln!("#464 adapter: {:?}", renderer.adapter_info());
    let theme = WgpuTheme::dark();
    let white = Color::rgba(1.0, 1.0, 1.0, 1.0);
    let calibrated = linear_alpha_for_srgb_blend(white, theme.tokens.surface, 0.03);
    // Preserve both shipped layers' full-coverage alphas. This does not model
    // their distinct spatial falloffs, only the maximum combined opacity.
    let layers = super::card_shadow_fixture::shadowed_card(&theme)
        .shadow
        .unwrap();
    let shipped = 1.0
        - layers
            .iter()
            .map(|s| 1.0 - 0.6 * s.color.a)
            .product::<f32>();
    for samples in [1, 4] {
        for (format, direct) in [
            (INTERMEDIATE_FORMAT, false),
            (wgpu::TextureFormat::Rgba8UnormSrgb, false),
            (wgpu::TextureFormat::Rgba16Float, false),
            (wgpu::TextureFormat::Rgba8Unorm, true),
        ] {
            for (name, overlay) in [
                ("zero", Color::rgba(0.0, 0.0, 0.0, 0.0)),
                ("black-10pct", Color::rgba(0.0, 0.0, 0.0, 0.1)),
                ("shipped-full-coverage", white.with_alpha(shipped)),
                ("white-css-03", white.with_alpha(calibrated)),
            ] {
                let pixels = probe(&renderer, format, samples, direct, overlay);
                eprintln!("#464 {format:?} samples={samples} direct={direct} {name} alpha={} surface/overlay/card={pixels:?}", overlay.a);
                assert!(pixels.iter().all(|p| p[3] == 255));
                if format == INTERMEDIATE_FORMAT && !direct && name == "black-10pct" {
                    assert_eq!(
                        pixels[0], pixels[1],
                        "linear8 erases faint near-black occlusion"
                    );
                }
                if !direct && format != INTERMEDIATE_FORMAT {
                    let authored = (theme.tokens.surface.r * 255.0).round() as u8;
                    assert!(
                        pixels[0][0].abs_diff(authored) <= 1,
                        "surface round trip: {pixels:?}"
                    );
                    if name == "black-10pct" {
                        assert!(
                            pixels[1][0] < pixels[0][0],
                            "candidate must retain occlusion: {pixels:?}"
                        );
                    }
                    if name == "white-css-03" {
                        assert!(
                            pixels[0][0] < pixels[1][0] && pixels[1][0] < pixels[2][0],
                            "candidate headroom: {pixels:?}"
                        );
                    }
                }
            }
        }
    }
}
