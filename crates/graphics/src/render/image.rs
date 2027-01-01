//! GPU texture-sampling pipeline for `Primitive::Image` (#196): a textured
//! quad with a per-fragment rounded-rect SDF clip. See `image.wgsl` for the
//! shader this wires up, and [`crate::components::image`] for the CPU-side
//! fit/UV math that produces the [`PlacedImage`] this module draws.
//!
//! Unlike every other lane in [`super`], an `Image` draw needs no pass-
//! splitting dance (contrast [`super::backdrop`], which must sample the
//! frame itself) — it samples its own independent texture, so it draws
//! inside the same open UI render pass as everything else, just with its
//! own pipeline bound for the duration of each draw call.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::{borrow::Cow, collections::HashMap};

use super::buffer_init::BufferInit as _;
use bytemuck::{Pod, Zeroable};

use crate::types::{ActiveTransform, ImageEncoding, ImageSource, PlacedImage};

/// Cap on distinct decoded-bytes cache entries, mirroring
/// `components::card`'s `ROUNDED_RECT_CACHE_CAP` — a steady-state UI has a
/// small, fixed set of images; a clear-all-on-overflow is simplest and
/// this cache is cold again within a frame or two if it ever is hit.
pub(super) const DECODED_TEXTURE_CACHE_CAP: usize = 128;

/// Limits on the glyph pictures kept on the GPU. A frame that draws more than
/// this keeps them all; the next one makes room.
const MAX_PICTURE_TEXTURES: usize = 512;
const MAX_PICTURE_TEXTURE_BYTES: u64 = 16 * 1024 * 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct ImageVertex {
    position: [f32; 3],
    uv: [f32; 2],
    local_pos: [f32; 2],
    rect_size: [f32; 2],
    /// Top-left, top-right, bottom-right, bottom-left.
    corner_radii: [f32; 4],
    /// Per-node opacity (#267), `1.0` for an untransformed node — multiplied
    /// into the sampled texture's alpha in `image.wgsl`'s fragment stage.
    /// Rotation/scale need no *vertex* change: `position` is rotated/scaled
    /// directly on the CPU side in [`image_vertices`] (the same "rotate in
    /// pixel space before the NDC map" approach `render::gui_vertices` uses
    /// for the triangle lane), while `local_pos`/`rect_size` deliberately
    /// stay in the box's own unrotated, unscaled local space so the rounded-
    /// corner SDF's sign test stays correct under either. The SDF's *AA
    /// ramp width*, unlike its sign test, did need a shader fix (#267 review
    /// follow-up) — see `image.wgsl`'s `fs_image` for why a fixed local-unit
    /// ramp blurred/aliased under scale and how `fwidth` corrects it.
    alpha: f32,
}

impl ImageVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x2,
        2 => Float32x2,
        3 => Float32x2,
        4 => Float32x4,
        5 => Float32,
    ];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

/// Map `placed`'s pixel-space rect/UV into NDC plus the per-vertex SDF
/// inputs `image.wgsl`'s fragment stage needs — the textured-quad analogue
/// of `render::gui_vertices`. Two triangles (6 vertices, no index buffer),
/// same convention `gui_vertices` uses; `cull_mode: None` (the pipeline's
/// default) means winding direction is not load-bearing.
/// `transform` (#267) is the composed rotation/scale/opacity active when
/// `placed` was pushed (`None` for an untransformed caller, same as every
/// pre-#267 call site) — mirrors `render::gui_vertices`'s own `transform`
/// parameter exactly, including *why* it rotates `px` (pixel-space corners,
/// before the NDC map) rather than `position` after: `local_pos`/
/// `rect_size` below must stay in the box's own unrotated local space for
/// the rounded-corner SDF to stay correct under rotation.
pub(crate) fn image_vertices(
    placed: &PlacedImage,
    width: f32,
    height: f32,
    transform: Option<&ActiveTransform>,
) -> [ImageVertex; 6] {
    let width = width.max(1.0);
    let height = height.max(1.0);
    let r = placed.rect;
    let own = match placed.source {
        ImageSource::Pixels { opacity, .. } => opacity,
        _ => 1.0,
    };
    let alpha = own * transform.map_or(1.0, |t| t.opacity);

    // Corner order: top-left, top-right, bottom-left, bottom-right.
    let corners = [
        (r.origin.x, r.origin.y),
        (r.origin.x + r.size.width, r.origin.y),
        (r.origin.x, r.origin.y + r.size.height),
        (r.origin.x + r.size.width, r.origin.y + r.size.height),
    ];
    let px = corners.map(|(x, y)| match transform {
        Some(transform) => {
            let p = transform.affine.apply(crate::types::Point::new(x, y));
            (p.x, p.y)
        }
        None => (x, y),
    });
    let uv = [
        (placed.uv_min[0], placed.uv_min[1]),
        (placed.uv_max[0], placed.uv_min[1]),
        (placed.uv_min[0], placed.uv_max[1]),
        (placed.uv_max[0], placed.uv_max[1]),
    ];
    let local = [
        (0.0, 0.0),
        (r.size.width, 0.0),
        (0.0, r.size.height),
        (r.size.width, r.size.height),
    ];
    // Each radius is clamped to half the shorter side, mirroring
    // `components::button::rounded_rect_path`'s own
    // `radius.max(0.0).min(w.min(h) * 0.5)` convention (#331) — otherwise a
    // theme radius larger than a small image's own box overshoots the SDF's
    // valid range in `image.wgsl` and renders a distorted, partially
    // transparent shape instead of a clamped rounded square.
    let radii = placed.corner_radii;
    let limit = r.size.width.min(r.size.height) * 0.5;
    let corner_radii = [
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
    ]
    .map(|radius| radius.max(0.0).min(limit));
    let rect_size = [r.size.width, r.size.height];

    let vertex = |i: usize| ImageVertex {
        position: [
            (px[i].0 / width) * 2.0 - 1.0,
            1.0 - (px[i].1 / height) * 2.0,
            0.0,
        ],
        uv: [uv[i].0, uv[i].1],
        local_pos: [local[i].0, local[i].1],
        rect_size,
        corner_radii,
        alpha,
    };

    [
        vertex(0),
        vertex(1),
        vertex(2),
        vertex(1),
        vertex(3),
        vertex(2),
    ]
}

/// Bind group layout every `Image` draw shares: a filterable texture plus a
/// filtering sampler, both fragment-only.
pub(crate) fn image_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mikui-graphics Image Bind Group Layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// Linear-filtered, clamp-to-edge sampler shared by every `Image` draw.
/// Clamping never matters for `ImageFit::Contain`'s letterbox bars — the
/// fragment shader already treats an out-of-`[0,1]` `uv` as transparent
/// before it would sample the clamped edge pixel — but it is still the
/// correct no-surprises default for the in-bounds `[0,1]` sampling every
/// draw does.
pub(crate) fn image_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("mikui-graphics Image Sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    })
}

/// Build the `Image` pipeline against `format`/`sample_count` — mirrors
/// `render::build_ui_pipeline`'s shape exactly, just with `image.wgsl`'s
/// entry points and vertex layout, and one bind group (texture + sampler)
/// instead of none.
///
/// Every real dispatch path (`Renderer`, `capture.rs`) now builds
/// [`build_image_pipeline_clip_masked`] instead (#511) — this plain
/// variant is kept only for `image_gpu.rs`'s own direct pipeline
/// construction, gated behind `gpu-tests`, hence the `cfg_attr` below
/// (same pattern `high_level.rs` already uses for a target-gated unused
/// item).
#[cfg_attr(not(feature = "gpu-tests"), allow(dead_code))]
pub(crate) fn build_image_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    bind_group_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-graphics Image Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("image.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-graphics Image Pipeline Layout"),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-graphics Image Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_image"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(ImageVertex::layout())],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_image"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The #511 clip-masked counterpart to [`build_image_pipeline`] — same
/// shader module and vertex stage, but through `fragment_entry_point`
/// (`"fs_image_clip_masked"` for every existing caller, plus the #321
/// `"fs_image_clip_masked_encode_srgb"` variant `EmbeddedRenderer` picks
/// for a UNORM host target — see `embedded::EmbeddedColorSpace::
/// image_clip_masked_fragment_entry_point`) and a pipeline layout that
/// adds `clip_mask_layout`'s bind group at `@group(1)` (`@group(0)` stays
/// the existing texture + sampler group). A separate function, not
/// `build_image_pipeline` with an extra parameter — see
/// `render::build_ui_pipeline_clip_masked`'s own doc for why: every
/// existing caller of `build_image_pipeline` keeps building the exact
/// pipeline it always has.
pub(crate) fn build_image_pipeline_clip_masked(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    bind_group_layout: &wgpu::BindGroupLayout,
    fragment_entry_point: &str,
    clip_mask_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mikui-graphics Image Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("image.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mikui-graphics Image Clip-Masked Pipeline Layout"),
        bind_group_layouts: &[Some(bind_group_layout), Some(clip_mask_layout)],
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mikui-graphics Image Clip-Masked Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_image"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(ImageVertex::layout())],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment_entry_point),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Create an `Rgba8UnormSrgb` texture sized for `rgba` and upload it,
/// returning a view. `Rgba8UnormSrgb` (not plain `Rgba8Unorm`) so sampling
/// it in `image.wgsl` linearizes RGB on read, matching every other lane's
/// contract: composite into the linear intermediate in linear light (ADR
/// 0006 §"Color space + blending"). `mikui_core::image::decode_rgba8`'s
/// output is sRGB-perceptual RGB with linear (straight) alpha — exactly
/// what an `*Srgb` format view expects (alpha is never gamma-encoded by
/// the format, only RGB is).
pub(crate) fn upload_rgba8_srgb(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: width.max(1),
        height: height.max(1),
        depth_or_array_layers: 1,
    };
    let mip_level_count = u32::BITS - size.width.max(size.height).leading_zeros();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-graphics Image Texture"),
        size,
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut pixels = Cow::Borrowed(rgba);
    let mut level_size = size;
    let linear = std::array::from_fn(|value| mikui_color::srgb_to_linear(value as f32 / 255.0));
    for level in 0..mip_level_count {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * level_size.width),
                rows_per_image: Some(level_size.height),
            },
            level_size,
        );
        if level + 1 < mip_level_count {
            pixels = Cow::Owned(reduce_image(
                &pixels,
                level_size.width,
                level_size.height,
                &linear,
            ));
            level_size.width = (level_size.width / 2).max(1);
            level_size.height = (level_size.height / 2).max(1);
        }
    }
    // The local `texture` binding is dropped at the end of this function;
    // the returned `TextureView` keeps the underlying resource alive via
    // its own internal reference, the same pattern
    // `render::create_intermediate_view` already relies on.
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Downsample in linear light with alpha-weighted colors so transparent
/// texels do not tint the mip. Include fractional samples at odd edges.
fn reduce_image(rgba: &[u8], width: u32, height: u32, linear: &[f32; 256]) -> Vec<u8> {
    let next_width = (width / 2).max(1);
    let next_height = (height / 2).max(1);
    let step_x = width as f32 / next_width as f32;
    let step_y = height as f32 / next_height as f32;
    let mut next = Vec::with_capacity((4 * next_width * next_height) as usize);
    for y in 0..next_height {
        let top = y as f32 * step_y;
        let bottom = ((y + 1) as f32 * step_y).min(height as f32);
        for x in 0..next_width {
            let left = x as f32 * step_x;
            let right = ((x + 1) as f32 * step_x).min(width as f32);
            let mut rgb = [0.0; 3];
            let mut alpha = 0.0;
            for sy in top.floor() as u32..bottom.ceil() as u32 {
                let dy = bottom.min((sy + 1) as f32) - top.max(sy as f32);
                for sx in left.floor() as u32..right.ceil() as u32 {
                    let dx = right.min((sx + 1) as f32) - left.max(sx as f32);
                    let offset = (4 * (sy * width + sx)) as usize;
                    let weight = dx * dy * f32::from(rgba[offset + 3]);
                    for c in 0..3 {
                        rgb[c] += linear[usize::from(rgba[offset + c])] * weight;
                    }
                    alpha += weight;
                }
            }
            if alpha > 0.0 {
                next.extend(rgb.map(|color| {
                    (255.0 * mikui_color::linear_to_srgb(color / alpha)).round() as u8
                }));
            } else {
                next.extend([0; 3]);
            }
            next.push((alpha / ((right - left) * (bottom - top))).round() as u8);
        }
    }
    next
}

#[cfg(test)]
#[test]
fn image_mip_filters_in_linear_light_and_preserves_partial_alpha() {
    let linear = std::array::from_fn(|value| mikui_color::srgb_to_linear(value as f32 / 255.0));
    let black_white = [0, 0, 0, 255, 255, 255, 255, 255];
    assert_eq!(
        reduce_image(&black_white, 2, 1, &linear),
        [188, 188, 188, 255]
    );
    let red_with_two_transparent_texels = [0, 255, 0, 0, 0, 0, 255, 0, 255, 0, 0, 255];
    assert_eq!(
        reduce_image(&red_with_two_transparent_texels, 3, 1, &linear),
        [255, 0, 0, 85]
    );
}

/// Decode `bytes` (as `encoding`) and upload the result to a texture,
/// `None` on either a decode failure or a decoded size past `device`'s
/// `max_texture_dimension_2d` limit. A free function (not an `ImageTextures`
/// method) so [`ImageTextures::resolve`] can cache this `None` itself — see
/// that method's negative-cache note (#331).
fn decode_and_upload_image(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoding: &ImageEncoding,
    bytes: &[u8],
) -> Option<wgpu::TextureView> {
    let format = match encoding {
        ImageEncoding::Png => mikui_runtime::ImageFormat::Png,
        ImageEncoding::WebP => mikui_runtime::ImageFormat::WebP,
    };
    let decoded = mikui_core::image::decode_rgba8(bytes, format).ok()?;
    // `create_texture` validation panics on a dimension past the device's
    // advertised limit (8192 on the default limit set) rather than
    // returning an error — guard it here instead of letting a too-large
    // decoded image panic the whole frame.
    let max_dim = device.limits().max_texture_dimension_2d;
    if decoded.width > max_dim || decoded.height > max_dim {
        return None;
    }
    Some(upload_rgba8_srgb(
        device,
        queue,
        decoded.width,
        decoded.height,
        &decoded.rgba,
    ))
}

#[derive(Debug)]
struct DecodedTexture {
    bind_group: wgpu::BindGroup,
    bytes: u64,
    // Stamp the allocation itself. A cache clear can replace even the
    // same key while earlier draws still hold the old bind group.
    last_frame: u64,
}

type PictureKey = (mikui_text::FontId, u32, u32);

/// Which of the pictures `(key, bytes, last_frame)` leave to make room for
/// `incoming` bytes: the least recently drawn first, never one of `frame`.
fn pictures_to_drop(
    mut stored: Vec<(PictureKey, u64, u64)>,
    incoming: u64,
    frame: u64,
    max_entries: usize,
    max_bytes: u64,
) -> Vec<PictureKey> {
    let mut entries = stored.len();
    let mut bytes: u64 = stored.iter().map(|entry| entry.1).sum();
    stored.sort_unstable_by_key(|entry| entry.2);
    let mut dropped = Vec::new();
    for (key, size, last_frame) in stored {
        if last_frame == frame || (entries < max_entries && bytes + incoming <= max_bytes) {
            break;
        }
        entries -= 1;
        bytes -= size;
        dropped.push(key);
    }
    dropped
}

/// Whether [`drop_list`] drops nothing from `entries` pictures of `bytes`
/// bytes, whatever their frames.
fn within_limits(
    entries: usize,
    bytes: u64,
    incoming: Option<u64>,
    max_entries: usize,
    max_bytes: u64,
) -> bool {
    entries < max_entries + usize::from(incoming.is_none())
        && bytes + incoming.unwrap_or(0) <= max_bytes
}

/// [`pictures_to_drop`] where the pictures of every frame in `kept` stay: each
/// window of an application has its own latest frame, still on its screen.
fn drop_list(
    mut stored: Vec<(PictureKey, u64, u64)>,
    incoming: Option<u64>,
    kept: &[u64],
    max_entries: usize,
    max_bytes: u64,
) -> Vec<PictureKey> {
    for entry in &mut stored {
        if kept.contains(&entry.2) {
            entry.2 = u64::MAX;
        }
    }
    // With no new picture, the full number of entries may stay.
    let max_entries = max_entries + usize::from(incoming.is_none());
    let incoming = incoming.unwrap_or(0);
    pictures_to_drop(stored, incoming, u64::MAX, max_entries, max_bytes)
}

/// Resolves [`ImageSource`]s to drawable bind groups: decodes and caches an
/// `Encoded` source's texture on first use (keyed by its `cache_key`), and
/// looks up a `Host` source's already-registered texture by handle.
///
/// Built once per [`super::Renderer`]/[`super::embedded::EmbeddedRenderer`]
/// and held for the renderer's lifetime so neither cache clears on resize.
#[derive(Debug)]
pub(crate) struct ImageTextures {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    // `None` is a negative-cache entry: a `cache_key` whose decode already
    // failed once (bad bytes, or a decoded size past the device's
    // `max_texture_dimension_2d`). Without it, a permanently-broken image
    // re-runs its full decode attempt every single frame forever instead of
    // once (#331).
    decoded: HashMap<u64, Option<DecodedTexture>>,
    pictures: HashMap<PictureKey, DecodedTexture>,
    /// The bytes of `pictures`.
    picture_bytes: u64,
    frame: u64,
    /// The latest frame of each window that draws from this store. A closed
    /// window drops its number.
    windows: Vec<Weak<AtomicU64>>,
    pub(super) allocated_bytes: u64,
    pub(super) referenced_bytes: u64,
    pub(super) cached_bytes: u64,
    host: HashMap<u64, wgpu::BindGroup>,
    /// The last host handle given out. An application shares it between its
    /// devices, so that a handle is never given out twice.
    last_host_handle: Arc<AtomicU64>,
}

impl ImageTextures {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self::with_handles(device, Arc::default())
    }

    pub(crate) fn with_handles(device: &wgpu::Device, handles: Arc<AtomicU64>) -> Self {
        Self {
            bind_group_layout: image_bind_group_layout(device),
            sampler: image_sampler(device),
            decoded: HashMap::new(),
            pictures: HashMap::new(),
            picture_bytes: 0,
            frame: 0,
            windows: Vec::new(),
            allocated_bytes: 0,
            referenced_bytes: 0,
            cached_bytes: 0,
            host: HashMap::new(),
            last_host_handle: handles,
        }
    }

    pub(crate) fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }

    fn build_bind_group(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-graphics Image Bind Group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Register a host-owned texture view (already in VRAM — this crate
    /// never decodes or uploads anything for it) and return the opaque
    /// handle an `mikui_runtime::TextureHandle` embeds. `view`'s format
    /// should be (or be an `*Srgb` reinterpretation of) an sRGB format, the
    /// same linearize-on-sample contract [`upload_rgba8_srgb`] gives a
    /// decoded-bytes texture — otherwise the host's image looks washed out
    /// next to everything else this renderer draws.
    pub(crate) fn register_host_texture(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> u64 {
        // 0 is never handed out, so a caller that forgets to check a
        // `register_host_texture` result against a sentinel still
        // can't accidentally collide with a real handle at 0.
        let handle = self.last_host_handle.fetch_add(1, Ordering::Relaxed) + 1;
        let bind_group = self.build_bind_group(device, view);
        self.host.insert(handle, bind_group);
        handle
    }

    /// Drop a previously-registered host texture's bind group. A no-op if
    /// `handle` was never registered or was already unregistered.
    pub(crate) fn unregister_host_texture(&mut self, handle: u64) {
        self.host.remove(&handle);
    }

    /// Start a frame of `window` without starting the byte counts again, for
    /// the windowed renderer: textures of this frame are not thrown out.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // No window of its own.
    pub(super) fn next_frame(&mut self, window: &Arc<AtomicU64>) {
        // Before the number is raised, so that what was just drawn stays.
        let kept = self.window_frames();
        self.drop_pictures(None, &kept);
        self.frame += 1;
        window.store(self.frame, Ordering::Relaxed);
        let own = Arc::downgrade(window);
        if !self.windows.iter().any(|known| known.ptr_eq(&own)) {
            self.windows.push(own);
        }
    }

    fn window_frames(&mut self) -> Vec<u64> {
        self.windows.retain(|window| window.strong_count() > 0);
        let windows = self.windows.iter().filter_map(Weak::upgrade);
        windows.map(|frame| frame.load(Ordering::Relaxed)).collect()
    }

    /// Bring the pictures under their limits, with room for a new one of
    /// `incoming` bytes if there is one.
    fn drop_pictures(&mut self, incoming: Option<u64>, kept: &[u64]) {
        // Every frame comes here: most have nothing to copy and sort.
        if within_limits(
            self.pictures.len(),
            self.picture_bytes,
            incoming,
            MAX_PICTURE_TEXTURES,
            MAX_PICTURE_TEXTURE_BYTES,
        ) {
            return;
        }
        let stored = self
            .pictures
            .iter()
            .map(|(key, texture)| (*key, texture.bytes, texture.last_frame))
            .collect();
        for old in drop_list(
            stored,
            incoming,
            kept,
            MAX_PICTURE_TEXTURES,
            MAX_PICTURE_TEXTURE_BYTES,
        ) {
            if let Some(texture) = self.pictures.remove(&old) {
                self.cached_bytes -= texture.bytes;
                self.picture_bytes -= texture.bytes;
            }
        }
    }

    fn picture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
        key: PictureKey,
    ) -> Option<&wgpu::BindGroup> {
        if !self.pictures.contains_key(&key) {
            let max_side = device.limits().max_texture_dimension_2d;
            let bytes = u64::from(width) * u64::from(height) * 4;
            let fits = (1..=max_side).contains(&width) && (1..=max_side).contains(&height);
            if !fits || rgba.len() as u64 != bytes {
                return None;
            }
            let mut kept = self.window_frames();
            kept.push(self.frame);
            self.drop_pictures(Some(bytes), &kept);
            let view = upload_rgba8_srgb(device, queue, width, height, rgba);
            let texture = DecodedTexture {
                bind_group: self.build_bind_group(device, &view),
                bytes,
                last_frame: 0,
            };
            self.allocated_bytes += bytes;
            self.cached_bytes += bytes;
            self.picture_bytes += bytes;
            self.pictures.insert(key, texture);
        }
        let texture = self.pictures.get_mut(&key)?;
        if texture.last_frame != self.frame {
            self.referenced_bytes += texture.bytes;
            texture.last_frame = self.frame;
        }
        Some(&texture.bind_group)
    }

    pub(super) fn begin_frame(&mut self) {
        self.drop_pictures(None, &[self.frame]);
        self.frame += 1;
        self.allocated_bytes = 0;
        self.referenced_bytes = 0;
    }

    /// Resolve `source` to a bind group to draw with. `None` means: a
    /// `Host` handle nothing (or no longer) registered, or an `Encoded`
    /// decode failure — bytes that passed
    /// `mikui_core::components::Image::from_encoded`'s construction-time
    /// validation but somehow fail here regardless. Either way the caller
    /// skips drawing that one primitive rather than panicking the frame.
    ///
    /// An `Encoded` decode failure is itself cached (as `None`, keyed by
    /// `cache_key`) rather than retried: without this, a permanently-broken
    /// image (bad bytes, or a decoded size past the device's texture
    /// dimension limit) would re-run its full decode attempt every single
    /// frame forever instead of once (#331).
    pub(crate) fn resolve(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: &ImageSource,
    ) -> Option<&wgpu::BindGroup> {
        match source {
            ImageSource::Host(handle) => self.host.get(handle),
            ImageSource::Pixels {
                width,
                height,
                rgba,
                cache_key,
                ..
            } => self.picture(device, queue, *width, *height, rgba, *cache_key),
            ImageSource::Encoded {
                encoding,
                bytes,
                cache_key,
            } => {
                if !self.decoded.contains_key(cache_key) {
                    if self.decoded.len() >= DECODED_TEXTURE_CACHE_CAP {
                        let freed: u64 = self.decoded.values().flatten().map(|t| t.bytes).sum();
                        self.decoded.clear();
                        self.cached_bytes -= freed;
                    }
                    let decoded =
                        decode_and_upload_image(device, queue, encoding, bytes).map(|view| {
                            // One RGBA8 mip, one layer. The host registration
                            // path never allocates a texture here.
                            let size = view.texture().size();
                            let bytes = u64::from(size.width) * u64::from(size.height) * 4;
                            self.allocated_bytes += bytes;
                            self.cached_bytes += bytes;
                            DecodedTexture {
                                bind_group: self.build_bind_group(device, &view),
                                bytes,
                                last_frame: 0,
                            }
                        });
                    self.decoded.insert(*cache_key, decoded);
                }
                let texture = self.decoded.get_mut(cache_key)?.as_mut()?;
                if texture.last_frame != self.frame {
                    self.referenced_bytes += texture.bytes;
                    texture.last_frame = self.frame;
                }
                Some(&texture.bind_group)
            }
        }
    }
}

/// Build a GPU vertex buffer for one `Image` draw. Small (6 vertices) and
/// created fresh per draw per frame — the same per-frame-buffer-per-lane
/// shape `render::Renderer::render`'s own `make_triangles` closure already
/// uses for the whole triangle lane; the *expensive* GPU work (decode +
/// texture upload) is what [`ImageTextures`] caches, not this.
pub(crate) fn image_vertex_buffer(
    device: &wgpu::Device,
    placed: &PlacedImage,
    viewport_width: f32,
    viewport_height: f32,
    transform: Option<&ActiveTransform>,
) -> wgpu::Buffer {
    let vertices = image_vertices(placed, viewport_width, viewport_height, transform);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mikui-graphics Image Vertices"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CornerRadii, Point, Rect, Size};

    #[test]
    fn image_wgsl_parses_and_validates() {
        // #511: static naga validation for the clip-mask coverage math
        // added to `image.wgsl` — the same safety net
        // `super::super::ui_triangles_wgsl_parses_and_validates`/
        // `present_wgsl_parses_and_validates` already give their own
        // shaders, catching a typo in the default `test` job rather than
        // only on a GPU-gated path.
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("image.wgsl"))
            .expect("image WGSL must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("image WGSL must pass naga validation");
    }

    fn placed(rect: Rect, uv_min: [f32; 2], uv_max: [f32; 2], radius: f32) -> PlacedImage {
        PlacedImage {
            rect,
            uv_min,
            uv_max,
            corner_radii: CornerRadii::all(radius),
            source: ImageSource::Host(1),
        }
    }

    #[test]
    fn pictures_leave_oldest_first_and_never_from_the_current_frame() {
        let ids = mikui_text::FontIdAllocator::new();
        let face = ids.allocate().unwrap();
        let key = |glyph| (face, glyph, 64);
        let stored = vec![(key(1), 10, 3), (key(2), 10, 1), (key(3), 10, 4)];
        assert_eq!(pictures_to_drop(stored.clone(), 10, 4, 8, 30), [key(2)]);
        // Over the count: room is made for one more.
        assert_eq!(
            pictures_to_drop(stored.clone(), 1, 4, 2, 100),
            [key(2), key(1)]
        );
        assert_eq!(pictures_to_drop(stored, 100, 4, 8, 30), [key(2), key(1)]);
    }

    #[test]
    fn pictures_of_the_latest_frame_of_each_window_stay() {
        let ids = mikui_text::FontIdAllocator::new();
        let face = ids.allocate().unwrap();
        let key = |glyph| (face, glyph, 64);
        // Window A drew last in frame 7, window B in frame 8; B's picture
        // from frame 6 is drawn no longer.
        let stored = vec![(key(1), 10, 7), (key(2), 10, 8), (key(3), 10, 6)];
        assert_eq!(drop_list(stored.clone(), None, &[7, 8], 8, 10), [key(3)]);
        // Making room for a new picture keeps them too.
        assert_eq!(
            drop_list(stored.clone(), Some(10), &[7, 8, 9], 8, 10),
            [key(3)]
        );
        // Window A is closed.
        assert_eq!(drop_list(stored, None, &[8], 8, 10), [key(3), key(1)]);
    }

    #[test]
    fn a_new_frame_drops_only_what_was_not_just_drawn() {
        let ids = mikui_text::FontIdAllocator::new();
        let face = ids.allocate().unwrap();
        let key = |glyph| (face, glyph, 64);
        let stored = |frames: [u64; 3]| -> Vec<_> {
            (0..3)
                .map(|at| (key(at), 10, frames[at as usize]))
                .collect()
        };
        // All drawn again, over the limit: all stay.
        assert_eq!(drop_list(stored([4, 4, 4]), None, &[4], 8, 10), []);
        // A part drawn: the oldest others leave until under the limit.
        assert_eq!(drop_list(stored([2, 4, 3]), None, &[4], 8, 20), [key(0)]);
        // None drawn: only as many as needed leave.
        assert_eq!(drop_list(stored([1, 2, 3]), None, &[4], 8, 20), [key(0)]);
        // The full number of entries may stay, but no more.
        assert_eq!(drop_list(stored([1, 2, 3]), None, &[4], 3, 100), []);
        assert_eq!(drop_list(stored([1, 2, 3]), None, &[4], 2, 100), [key(0)]);
    }

    #[test]
    fn nothing_is_dropped_exactly_at_a_limit() {
        let ids = mikui_text::FontIdAllocator::new();
        let face = ids.allocate().unwrap();
        let key = |glyph| (face, glyph, 64);
        // Three pictures of 10 bytes, none drawn by a kept frame.
        let stored = vec![(key(0), 10, 1), (key(1), 10, 2), (key(2), 10, 3)];
        // `(incoming, most entries, most bytes, dropped)`
        for (incoming, entries, bytes, dropped) in [
            (None, 3, 30, false),
            (None, 2, 30, true),
            (None, 3, 29, true),
            (Some(5), 4, 35, false),
            (Some(5), 3, 35, true),
            (Some(5), 4, 34, true),
        ] {
            let case = (incoming, entries, bytes);
            assert_eq!(
                within_limits(3, 30, incoming, entries, bytes),
                !dropped,
                "{case:?}"
            );
            let expected: &[PictureKey] = if dropped { &[key(0)] } else { &[] };
            assert_eq!(
                drop_list(stored.clone(), incoming, &[4], entries, bytes),
                expected,
                "{case:?}"
            );
        }
    }

    #[test]
    fn image_vertices_map_pixel_rect_to_ndc() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0));
        let verts = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 0.0),
            100.0,
            100.0,
            None,
        );
        // Top-left corner (vertex 0): pixel (0,0) -> NDC (-1, 1).
        assert_eq!(verts[0].position, [-1.0, 1.0, 0.0]);
        // Top-right corner (vertex 1): pixel (100,0) -> NDC (1, 1).
        assert_eq!(verts[1].position, [1.0, 1.0, 0.0]);
        // Bottom-left corner (vertex 2): pixel (0,100) -> NDC (-1, -1).
        assert_eq!(verts[2].position, [-1.0, -1.0, 0.0]);
    }

    #[test]
    fn image_vertices_carry_the_resolved_uv_rect_per_corner() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0));
        let verts = image_vertices(
            &placed(rect, [0.25, 0.0], [0.75, 1.0], 0.0),
            200.0,
            200.0,
            None,
        );
        assert_eq!(verts[0].uv, [0.25, 0.0]); // top-left
        assert_eq!(verts[1].uv, [0.75, 0.0]); // top-right
        assert_eq!(verts[2].uv, [0.25, 1.0]); // bottom-left
    }

    #[test]
    fn image_vertices_carry_rect_size_and_corner_radius_on_every_vertex() {
        let rect = Rect::new(Point::new(10.0, 20.0), Size::new(64.0, 32.0));
        let verts = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 8.0),
            200.0,
            200.0,
            None,
        );
        for v in &verts {
            assert_eq!(v.rect_size, [64.0, 32.0]);
            assert_eq!(v.corner_radii, [8.0; 4]);
        }
    }

    #[test]
    fn image_vertices_carry_each_corners_own_radius() {
        let mut image = placed(
            Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 20.0)),
            [0.0, 0.0],
            [1.0, 1.0],
            0.0,
        );
        image.corner_radii = CornerRadii {
            top_left: 14.0,
            top_right: 6.0,
            bottom_right: -1.0,
            bottom_left: 2.0,
        };
        for v in image_vertices(&image, 100.0, 100.0, None) {
            assert_eq!(v.corner_radii, [10.0, 6.0, 0.0, 2.0]);
        }
    }

    #[test]
    fn image_vertices_clamps_corner_radius_to_half_the_shorter_side() {
        // Shorter side is 8.0 (height); an oversized 100.0 radius clamps to
        // 4.0 — the `rounded_rect_path_clamps_radius_to_half_the_shorter_side`
        // regression test's counterpart for Image (#331).
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 8.0));
        let verts = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 100.0),
            200.0,
            200.0,
            None,
        );
        for v in &verts {
            assert_eq!(v.corner_radii, [4.0; 4]);
        }
    }

    #[test]
    fn image_vertices_local_pos_spans_zero_to_rect_size() {
        let rect = Rect::new(Point::new(5.0, 5.0), Size::new(40.0, 20.0));
        let verts = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 0.0),
            200.0,
            200.0,
            None,
        );
        // Corner order (see `image_vertices`' docs): top-left, top-right,
        // bottom-left, bottom-right, emitted as two triangles
        // (0,1,2),(1,3,2) — vertex 4 is the second triangle's own
        // bottom-right corner.
        assert_eq!(verts[0].local_pos, [0.0, 0.0]);
        assert_eq!(verts[1].local_pos, [40.0, 0.0]);
        assert_eq!(verts[2].local_pos, [0.0, 20.0]);
        assert_eq!(verts[4].local_pos, [40.0, 20.0]);
        // All six vertices collectively cover exactly the four corners.
        let corners: std::collections::HashSet<[u32; 2]> = verts
            .iter()
            .map(|v| [v.local_pos[0].to_bits(), v.local_pos[1].to_bits()])
            .collect();
        assert_eq!(
            corners.len(),
            4,
            "two triangles must share exactly 4 distinct corners"
        );
    }

    // ---- #267: image_vertices + an active transform ----

    #[test]
    fn image_vertices_with_no_transform_defaults_alpha_to_one() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let verts = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 0.0),
            100.0,
            100.0,
            None,
        );
        for v in &verts {
            assert_eq!(v.alpha, 1.0);
        }
    }

    #[test]
    fn image_vertices_opacity_carries_through_to_alpha() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let transform = ActiveTransform {
            affine: crate::types::Affine2::IDENTITY,
            opacity: 0.3,
        };
        let verts = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 0.0),
            100.0,
            100.0,
            Some(&transform),
        );
        for v in &verts {
            assert_eq!(v.alpha, 0.3);
        }
    }

    #[test]
    fn image_vertices_rotates_position_but_not_local_pos_or_uv() {
        // Same "rotate only the NDC-feeding position" contract
        // `render::gui_vertices` follows for the triangle lane — `local_pos`/
        // `rect_size` (the SDF inputs) and `uv` must stay in the image's own
        // unrotated space.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let transform = ActiveTransform {
            affine: crate::types::Affine2::around_pivot(
                Point::new(5.0, 5.0),
                std::f32::consts::FRAC_PI_2,
                1.0,
            ),
            opacity: 1.0,
        };
        let without = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 0.0),
            100.0,
            100.0,
            None,
        );
        let with = image_vertices(
            &placed(rect, [0.0, 0.0], [1.0, 1.0], 0.0),
            100.0,
            100.0,
            Some(&transform),
        );
        for (a, b) in without.iter().zip(with.iter()) {
            assert_eq!(a.local_pos, b.local_pos);
            assert_eq!(a.uv, b.uv);
            assert_eq!(a.rect_size, b.rect_size);
        }
        // Top-left corner (0, 0) rotates 90° clockwise about (5, 5) to
        // (10, 0) — NDC (10/100)*2-1 = -0.8, 1-(0/100)*2 = 1.0.
        assert!((with[0].position[0] - (-0.8)).abs() < 1e-5);
        assert!((with[0].position[1] - 1.0).abs() < 1e-5);
        assert_ne!(without[0].position, with[0].position);
    }

    // ---- GPU acceptance test (#331): decode-failure negative cache --------
    //
    // `resolve` needs a real `wgpu::Device`/`Queue` to exercise, so this
    // reuses the #106 surfaceless `OffscreenRenderer` harness the same way
    // `backdrop::tests::gpu` and `embedded::tests::gpu` do.
    #[cfg(feature = "gpu-tests")]
    mod gpu {
        use super::super::*;
        use crate::render::offscreen::OffscreenRenderer;

        fn host(width: u32, height: u32) -> OffscreenRenderer {
            if cfg!(target_os = "macos") {
                OffscreenRenderer::with_backends(wgpu::Backends::METAL, width, height)
            } else {
                OffscreenRenderer::new(width, height)
            }
            .expect("offscreen image tests need an adapter and device")
        }

        // Four of these fill the byte limit.
        const SIDE: u32 = 1024;
        const BYTES: u64 = (SIDE * SIDE * 4) as u64;

        fn draw(
            textures: &mut ImageTextures,
            renderer: &OffscreenRenderer,
            glyphs: std::ops::Range<u32>,
            face: mikui_text::FontId,
        ) {
            let rgba = vec![0; BYTES as usize];
            for glyph in glyphs {
                let drawn = textures.picture(
                    renderer.device(),
                    renderer.queue(),
                    SIDE,
                    SIDE,
                    &rgba,
                    (face, glyph, SIDE),
                );
                assert!(drawn.is_some());
            }
        }

        fn check_total(textures: &ImageTextures) {
            let kept: u64 = textures.pictures.values().map(|t| t.bytes).sum();
            assert_eq!(textures.picture_bytes, kept);
        }

        fn face() -> mikui_text::FontId {
            mikui_text::FontIdAllocator::new().allocate().unwrap()
        }

        #[test]
        fn a_frame_over_the_limit_keeps_its_pictures_while_it_is_drawn_again() {
            let renderer = host(8, 8);
            let mut textures = ImageTextures::new(renderer.device());
            let face = face();
            draw(&mut textures, &renderer, 0..5, face);
            for _ in 0..3 {
                textures.begin_frame();
                draw(&mut textures, &renderer, 0..5, face);
                assert_eq!(textures.allocated_bytes, 0, "nothing uploaded again");
                assert_eq!(textures.cached_bytes, 5 * BYTES);
                check_total(&textures);
            }
        }

        #[test]
        fn pictures_no_longer_drawn_leave_until_under_the_limit() {
            let renderer = host(8, 8);
            for part in [0, 1] {
                let mut textures = ImageTextures::new(renderer.device());
                let face = face();
                draw(&mut textures, &renderer, 0..6, face);
                textures.begin_frame();
                draw(&mut textures, &renderer, 0..part, face);
                textures.begin_frame();
                assert_eq!(textures.cached_bytes, 4 * BYTES);
                check_total(&textures);
                draw(&mut textures, &renderer, 0..part, face);
                assert_eq!(textures.allocated_bytes, 0, "what was just drawn stays");
            }
        }

        #[test]
        fn two_windows_in_turn_keep_each_others_pictures() {
            let renderer = host(8, 8);
            let mut textures = ImageTextures::new(renderer.device());
            let face = face();
            let (first, second) = (Arc::default(), Arc::default());
            textures.next_frame(&first);
            draw(&mut textures, &renderer, 0..3, face);
            textures.next_frame(&second);
            draw(&mut textures, &renderer, 3..6, face);
            for _ in 0..3 {
                textures.next_frame(&first);
                draw(&mut textures, &renderer, 0..3, face);
                textures.next_frame(&second);
                draw(&mut textures, &renderer, 3..6, face);
            }
            assert_eq!(textures.allocated_bytes, 6 * BYTES, "each uploaded once");
            assert_eq!(textures.cached_bytes, 6 * BYTES);
            check_total(&textures);

            // The first window draws none any more.
            textures.next_frame(&first);
            textures.next_frame(&second);
            assert_eq!(textures.cached_bytes, 4 * BYTES);
            check_total(&textures);
            draw(&mut textures, &renderer, 3..6, face);
            assert_eq!(textures.allocated_bytes, 6 * BYTES);
        }

        #[test]
        fn a_closed_window_keeps_no_pictures() {
            let renderer = host(8, 8);
            let mut textures = ImageTextures::new(renderer.device());
            let face = face();
            let (open, closed) = (Arc::default(), Arc::default());
            textures.next_frame(&closed);
            draw(&mut textures, &renderer, 0..6, face);
            textures.next_frame(&open);
            assert_eq!(textures.cached_bytes, 6 * BYTES);
            check_total(&textures);
            drop(closed);
            textures.next_frame(&open);
            assert_eq!(textures.cached_bytes, 4 * BYTES);
            check_total(&textures);
        }

        #[test]
        fn a_new_frame_keeps_the_full_number_of_pictures() {
            let renderer = host(8, 8);
            let mut textures = ImageTextures::new(renderer.device());
            let face = face();
            for glyph in 0..MAX_PICTURE_TEXTURES as u32 {
                textures.picture(
                    renderer.device(),
                    renderer.queue(),
                    1,
                    1,
                    &[0; 4],
                    (face, glyph, 1),
                );
            }
            textures.begin_frame();
            textures.begin_frame();
            assert_eq!(textures.pictures.len(), MAX_PICTURE_TEXTURES);
            check_total(&textures);
        }

        #[test]
        fn resolve_caches_a_decode_failure_instead_of_retrying_it_every_frame() {
            let renderer = host(8, 8);
            let mut textures = ImageTextures::new(renderer.device());
            let source = ImageSource::Encoded {
                encoding: ImageEncoding::Png,
                bytes: std::sync::Arc::from(b"not a png".as_slice()),
                cache_key: 42,
            };

            assert!(
                textures
                    .resolve(renderer.device(), renderer.queue(), &source)
                    .is_none(),
                "invalid bytes must fail to resolve"
            );
            assert_eq!(
                textures.decoded.len(),
                1,
                "the failed decode must be cached, not left unrecorded"
            );
            assert!(
                matches!(textures.decoded.get(&42), Some(None)),
                "a decode failure's cache entry is `None` (negative cache), not absent"
            );

            // A second resolve on the same `cache_key` must hit that
            // negative-cache entry rather than re-running the decode
            // attempt: the cache must not grow, and the result stays
            // `None`.
            assert!(textures
                .resolve(renderer.device(), renderer.queue(), &source)
                .is_none());
            assert_eq!(textures.decoded.len(), 1);
        }
    }
}
