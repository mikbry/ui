//! Present-pass premultiplied-alpha GPU acceptance tests (#558 vibrancy
//! review round 4).
//!
//! `present.wgsl`'s `fs_present` must un-premultiply the shared
//! intermediate's premultiplied alpha before applying the sRGB OETF, then
//! re-premultiply the *encoded* result — see that shader's own doc. These
//! tests feed a known premultiplied pixel directly into a source texture
//! (bypassing the UI blend pipeline entirely, since that's #135's own
//! `linear_blend_gpu`'s job — this isolates the present pass's own
//! unpremultiply/encode/re-premultiply math) and read back what the real
//! present pipeline (`build_present_pipeline`, `fs_present`) writes to a
//! target using both linear and sRGB attachment views.

use super::offscreen::OffscreenRenderer;
use super::{
    build_present_pipeline, create_present_bind_group, create_present_flags_buffer,
    create_present_sampler,
};

const W: u32 = 8;
const H: u32 = 8;

fn harness() -> OffscreenRenderer {
    let renderer = if cfg!(target_os = "macos") {
        OffscreenRenderer::with_backends(wgpu::Backends::METAL, W, H)
    } else {
        OffscreenRenderer::new(W, H)
    }
    .expect("offscreen present tests need an adapter and device");
    let info = renderer.adapter_info();
    eprintln!(
        "present-premultiply offscreen adapter: name={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    if cfg!(target_os = "macos") {
        assert_eq!(info.backend, wgpu::Backend::Metal);
    } else {
        assert_eq!(info.backend, wgpu::Backend::Vulkan);
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    }
    // Non-sRGB target — `format.is_srgb()` must be false here so
    // `present_flags_bytes`/`create_present_flags_buffer` picks
    // `encode_srgb == 1`, the branch under test.
    assert!(!renderer.format().is_srgb());
    renderer
}

/// Writes `premultiplied_rgba` (already-premultiplied linear, one value
/// for every pixel) into a fresh `Rgba8Unorm` source texture, runs it
/// through the real present pipeline onto `renderer`'s own target, and
/// reads back the center pixel's RGBA bytes.
fn present_pixel(renderer: &OffscreenRenderer, premultiplied_rgba: [u8; 4]) -> [u8; 4] {
    present_pixel_with_format(renderer, premultiplied_rgba, renderer.format())
}

fn present_pixel_with_format(
    renderer: &OffscreenRenderer,
    premultiplied_rgba: [u8; 4],
    format: wgpu::TextureFormat,
) -> [u8; 4] {
    let device = renderer.device();
    let queue = renderer.queue();

    let source = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("present-premultiply test source"),
        size: wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let pixels: Vec<u8> = premultiplied_rgba
        .iter()
        .copied()
        .cycle()
        .take((W * H * 4) as usize)
        .collect();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &source,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(W * 4),
            rows_per_image: Some(H),
        },
        wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    let source_view = source.create_view(&wgpu::TextureViewDescriptor::default());

    let target_view = renderer
        .texture()
        .create_view(&wgpu::TextureViewDescriptor {
            format: Some(format),
            ..Default::default()
        });
    let (pipeline, bind_group_layout) = build_present_pipeline(device, format);
    let sampler = create_present_sampler(device);
    let flags_buffer = create_present_flags_buffer(device, format.is_srgb(), true);
    let bind_group = create_present_bind_group(
        device,
        &bind_group_layout,
        &source_view,
        &sampler,
        &flags_buffer,
    );

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("present-premultiply test encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("present-premultiply test pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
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
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    queue.submit(Some(encoder.finish()));

    let out = renderer.read_rgba().expect("readback must succeed");
    let idx = (((H / 2) * W + W / 2) * 4) as usize;
    [out[idx], out[idx + 1], out[idx + 2], out[idx + 3]]
}

#[test]
fn srgb_surface_stores_the_same_premultiplied_bytes_as_unorm() {
    let renderer = harness();
    let source = [32, 48, 64, 128];
    let unorm = present_pixel(&renderer, source);
    let srgb = present_pixel_with_format(&renderer, source, wgpu::TextureFormat::Rgba8UnormSrgb);
    assert_eq!(srgb[3], 128);
    for (actual, expected) in srgb.into_iter().zip(unorm) {
        assert!(
            actual.abs_diff(expected) <= 1,
            "sRGB {srgb:?} vs UNORM {unorm:?}"
        );
    }
}

#[test]
fn white_at_half_coverage_unpremultiplies_before_the_oetf() {
    // Premultiplied linear white at 50% coverage: (0.5, 0.5, 0.5, 0.5) ->
    // byte ~128 for every channel including alpha.
    let px = present_pixel(&harness(), [128, 128, 128, 128]);
    // Correct: un-premultiply recovers straight white (1.0, 1.0, 1.0) --
    // white is a fixed point of the sRGB OETF, so the encoded color is
    // still white -- then re-premultiply by the real alpha: byte ~128 on
    // every RGB channel, alpha unchanged at ~128.
    //
    // The bug this replaces (`linear_to_srgb(c.rgb)` with no
    // unpremultiply) would instead encode the *premultiplied* 0.502
    // value directly -- `linear_to_srgb(0.502) ≈ 0.735` -> byte ~187 --
    // clearly distinct from the correct ~128, so this is discriminating.
    for &c in &px[..3] {
        assert!(
            (123..=132).contains(&c),
            "white@50% coverage must read back RGB ~128 after the present pass, got {c} \
             (187 would mean the OETF was applied to the still-premultiplied value)"
        );
    }
    assert!(
        (123..=132).contains(&px[3]),
        "alpha must pass through ~unchanged, got {}",
        px[3]
    );
}

#[test]
fn fully_covered_white_is_unaffected() {
    // alpha == 1.0 (byte 255): un-premultiply divides by 1 (no-op), so
    // this must reproduce the pre-#558 opaque-path behavior exactly --
    // white stays white, fully opaque.
    let px = present_pixel(&harness(), [255, 255, 255, 255]);
    assert_eq!(px, [255, 255, 255, 255]);
}

#[test]
fn fully_transparent_pixel_has_no_divide_by_zero_artifact() {
    // alpha == 0.0: the `select` guard must avoid a NaN/Inf from
    // dividing by zero, producing a clean (0,0,0,0), not garbage.
    let px = present_pixel(&harness(), [0, 0, 0, 0]);
    assert_eq!(px, [0, 0, 0, 0]);
}

#[test]
fn a_color_at_quarter_coverage_unpremultiplies_correctly() {
    // Premultiplied linear mid-gray (straight linear 0.5) at 25% coverage:
    // premultiplied = (0.5*0.25, ..., 0.25) = (0.125, 0.125, 0.125, 0.25)
    // -> bytes (32, 32, 32, 64) (0.125*255≈32, 0.25*255≈64).
    let px = present_pixel(&harness(), [32, 32, 32, 64]);
    // Un-premultiply: 32/64 = 0.5 (straight linear mid-gray) -> sRGB OETF
    // of 0.5 linear ≈ 0.735 -> byte ~188 -- then re-premultiply by alpha
    // 64/255≈0.251: 188*0.251 ≈ 47.
    for &c in &px[..3] {
        assert!(
            (40..=54).contains(&c),
            "25%-coverage mid-gray must read back RGB in [40,54] after \
             unpremultiply->encode->re-premultiply, got {c}"
        );
    }
    assert!(
        (60..=68).contains(&px[3]),
        "alpha must pass through ~unchanged, got {}",
        px[3]
    );
}
