//! Real backdrop blur (#187): a dedicated two-pass GPU pipeline that
//! samples whatever has already been painted into the target so far, in
//! scene order — never a static texture — and composites a tinted,
//! rounded, blurred panel over it.
//!
//! [`BackdropBlur`] is deliberately standalone, parallel to
//! `mikui_vector2d_wgpu::SlugAdapter`: it owns only its own pipelines, bind
//! group layout, sampler, and scratch texture, built against a borrowed
//! `device` and the target's own color format. That is what lets it be
//! driven directly against #106's surfaceless `super::offscreen::OffscreenRenderer`
//! in a GPU test (see the `gpu` test module below) — the same reason
//! `SlugAdapter` and `EmbeddedRenderer` are tested that way rather than
//! through the full windowed `Renderer`, which needs a real OS window and
//! so has no GPU-readback test of its own.
//!
//! [`super::Renderer`] owns one [`BackdropBlur`] and calls
//! [`BackdropBlur::composite`] once per `Primitive::Backdrop` it encounters,
//! after closing its own open UI render pass (so this pass can legally
//! sample the same texture that pass was just writing to) and before
//! reopening a fresh one with `LoadOp::Load`.
//!
//! ## Compositing back into the live MSAA attachment (#156)
//!
//! Pass 1 (the horizontal blur) always *samples* the single-sample resolved
//! intermediate — a multisampled texture cannot be bound as a regular
//! `texture_2d` for reading. Pass 2 (vertical blur + tint), however, must
//! *draw* into whichever attachment the surrounding UI pass segments are
//! compositing into: with MSAA active that is the live multisample color
//! attachment. The renderer resolves it before pass 1 reads the scene and
//! defers the next resolve until another blur or presentation needs it.
//! Drawing pass 2 directly into the single-sample intermediate under MSAA
//! would lose the effect at the next resolve because the live samples would
//! still hold the scene from before the composite.
//!
//! ## Why two passes, not three
//!
//! A naive separable Gaussian blur is horizontal-pass-then-vertical-pass,
//! each a full fragment-shader sweep. This folds the vertical pass and the
//! tint composite into one: [`fs_composite`](backdrop.wgsl) samples the
//! horizontally-blurred scratch texture with vertical taps *and* mixes
//! `tint` over the result in the same fragment, drawn only across the
//! rounded-rect polygon [`composite_vertices`] builds. Pixels outside that
//! polygon are never touched by this draw — the panel's rounded corners
//! come from real geometry (the same corner-arc boundary
//! `tessellation::rounded_rect_boundary` builds for a rounded `Quad`), not
//! a shader-side distance mask.
//!
//! Both passes draw with blending disabled (`blend: None`): the fragment
//! computes the final pixel outright from the blurred sample (and, in pass
//! 2, the tint mix), so the draw must *replace* the destination, not blend
//! over the sharp backdrop still sitting there from before this primitive
//! ran.
//!
//! Embedded hosts may explicitly choose the half-resolution snapshot tier.
//! It shares the physical tap spacing and full-resolution composite geometry.

use std::sync::{Arc, OnceLock};

use super::buffer_init::BufferInit as _;
use bytemuck::{Pod, Zeroable};

use crate::tessellation::{clamp_corner_radii, rounded_rect_boundary, CORNER_ARC_SEGMENTS};
use crate::types::{Affine2, Backdrop, CornerRadii, Point, Rect, Size};

/// Half-width of the discrete Gaussian kernel on each axis — must match
/// `backdrop.wgsl`'s `TAPS` constant exactly (`2*TAPS+1` taps per axis).
const TAPS: f32 = 4.0;

#[path = "backdrop_reduced.rs"]
mod reduced;
use reduced::ReducedBackdrop;
pub(super) use reduced::ReducedBackdropFrame;

#[cfg(all(test, feature = "gpu-tests"))]
#[path = "host_glass_probe.rs"]
mod host_glass_probe;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BlurParams {
    texel: [f32; 2],
    sigma: f32,
    step: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CompositeParams {
    texel: [f32; 2],
    sigma: f32,
    step: f32,
    tint: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CompositeVertex {
    position: [f32; 3],
    uv: [f32; 2],
}

impl CompositeVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

/// The views [`BackdropBlur::composite`] reads from and draws into,
/// bundled so the method stays under clippy's argument-count lint (mirrors
/// `render::mod::UiPassTarget`, the same bundling for the same reason).
///
/// - `source`: the resolved single-sample intermediate pass 1 samples —
///   never the live multisample attachment, which cannot be bound as a
///   plain `texture_2d`.
/// - `draw_target`: what pass 2 draws into. With MSAA active this must be
///   the live multisample color attachment (built at [`BackdropBlur::new`]'s
///   own `sample_count`); with no MSAA it is `source` itself.
/// - `resolve_target`: optional resolve of the multisample draw target after
///   pass 2. The window renderer defers this and passes `None`.
#[derive(Debug, Clone, Copy)]
pub struct BackdropCompositeTarget<'a> {
    pub source: &'a wgpu::TextureView,
    pub draw_target: &'a wgpu::TextureView,
    pub resolve_target: Option<&'a wgpu::TextureView>,
}

/// The pipelines of a [`BackdropBlur`]. Clones are handles on the same GPU
/// objects, and on the same lazily built reduced-resolution pipelines.
#[derive(Debug, Clone)]
pub(super) struct BackdropPipelines {
    format: wgpu::TextureFormat,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    reduced: Arc<OnceLock<reduced::ReducedPipelines>>,
}

/// Real backdrop-blur GPU resources (#187). See the module docs.
#[derive(Debug)]
pub struct BackdropBlur {
    // Per-call embedded opt-in; standalone and other entry points leave it off.
    pub(super) host_region_4k: bool,
    pub(super) host_half_resolution: bool,
    // Test-only pass timestamps: no production API or dispatch change.
    #[cfg(all(test, feature = "gpu-tests"))]
    timing_queries: Option<wgpu::QuerySet>,
    #[cfg(all(test, feature = "gpu-tests"))]
    timing_indices: (Option<u32>, Option<u32>),
    // #250 experiment only: preserve the exact kernel and physical UVs,
    // restricting horizontal writes to the final pane's sampling footprint.
    #[cfg(all(test, feature = "gpu-tests"))]
    study_selective_horizontal: bool,
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) study_host_region: bool,
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) study_region_draws: std::cell::Cell<u32>,
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) study_transient_bytes: std::cell::Cell<u64>,
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) study_host_timing: Option<std::sync::Arc<super::embedded::StudyPassTiming>>,
    format: wgpu::TextureFormat,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    scratch_view: OnceLock<wgpu::TextureView>,
    reduced: OnceLock<Box<ReducedBackdrop>>,
    reduced_pipelines: Arc<OnceLock<reduced::ReducedPipelines>>,
    width: u32,
    height: u32,
}

impl BackdropBlur {
    /// Build against a borrowed `device` and the format of the target this
    /// instance will later composite into (the windowed renderer's linear
    /// intermediate, or — in a GPU test — `OffscreenRenderer::format()`).
    /// `width`/`height` are the target's physical-pixel size; the scratch
    /// texture is sized to match and recreated by [`Self::resize`].
    /// `sample_count` must match the pass 2 draw target [`Self::composite`]
    /// is later called with (mikui-graphics#156): the windowed renderer's live
    /// MSAA color attachment when MSAA is active, or `1` for the resolved
    /// single-sample intermediate (and every GPU test's offscreen target,
    /// which has no MSAA attachment of its own).
    /// `clip_mask_layout` (#511) is the shared bind group layout
    /// [`crate::render::build_clip_mask_bind_group_layout`] built — only
    /// `composite_pipeline` (pass 2) adds it, at `@group(1)`; `blur_pipeline`
    /// (pass 1, which blurs the *unclipped* frame — see `backdrop.wgsl`'s
    /// own doc on `clip_mask`) keeps its original single-bind-group layout.
    #[cfg(not(target_arch = "wasm32"))]
    #[cfg_attr(not(all(test, feature = "gpu-tests")), allow(dead_code))]
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        sample_count: u32,
        clip_mask_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let blur = Self::new_lazy(
            device,
            format,
            width,
            height,
            sample_count,
            clip_mask_layout,
        );
        blur.full_scratch(device);
        blur
    }

    pub(super) fn new_lazy(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        sample_count: u32,
        clip_mask_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let pipelines = BackdropPipelines::new(
            device,
            format,
            sample_count,
            clip_mask_layout,
            BackdropPipelines::sampler(device),
        );
        Self::from_pipelines(&pipelines, width, height)
    }

    /// One target's textures over `pipelines`. Nothing is allocated yet.
    pub(super) fn from_pipelines(pipelines: &BackdropPipelines, width: u32, height: u32) -> Self {
        let (width, height) = (width.max(1), height.max(1));

        Self {
            host_region_4k: false,
            host_half_resolution: false,
            #[cfg(all(test, feature = "gpu-tests"))]
            timing_queries: None,
            #[cfg(all(test, feature = "gpu-tests"))]
            timing_indices: (Some(0), Some(1)),
            #[cfg(all(test, feature = "gpu-tests"))]
            study_selective_horizontal: false,
            #[cfg(all(test, feature = "gpu-tests"))]
            study_host_region: false,
            #[cfg(all(test, feature = "gpu-tests"))]
            study_region_draws: std::cell::Cell::new(0),
            #[cfg(all(test, feature = "gpu-tests"))]
            study_transient_bytes: std::cell::Cell::new(0),
            #[cfg(all(test, feature = "gpu-tests"))]
            study_host_timing: None,
            format: pipelines.format,
            blur_pipeline: pipelines.blur_pipeline.clone(),
            composite_pipeline: pipelines.composite_pipeline.clone(),
            bind_group_layout: pipelines.bind_group_layout.clone(),
            sampler: pipelines.sampler.clone(),
            scratch_view: OnceLock::new(),
            reduced: OnceLock::new(),
            reduced_pipelines: Arc::clone(&pipelines.reduced),
            width,
            height,
        }
    }
}

impl BackdropPipelines {
    pub(super) fn sampler(device: &wgpu::Device) -> wgpu::Sampler {
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mikui-graphics Backdrop Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        })
    }

    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        sample_count: u32,
        clip_mask_layout: &wgpu::BindGroupLayout,
        sampler: wgpu::Sampler,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mikui-graphics Backdrop Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("backdrop.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mikui-graphics Backdrop Bind Group Layout"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-graphics Backdrop Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        // #511: `composite_pipeline` alone gets a second bind group, for
        // the rounded-clip mask `fs_composite` reads — `blur_pipeline`
        // above keeps using `layout`, unchanged.
        let composite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-graphics Backdrop Composite Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout), Some(clip_mask_layout)],
            immediate_size: 0,
        });

        let targets = [Some(wgpu::ColorTargetState {
            format,
            // Each pass's fragment fully determines the output pixel from
            // the blurred sample (pass 2 also mixes in the tint) — this
            // must replace the destination, never blend over it. See the
            // module docs' "Why two passes" note.
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];

        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mikui-graphics Backdrop Blur Pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_fullscreen"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_blur_h"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mikui-graphics Backdrop Composite Pipeline"),
            layout: Some(&composite_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_composite"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(CompositeVertex::layout())],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            // Pass 2 draws into the *live* compositing attachment (the MSAA
            // color attachment when MSAA is active) — see the module docs'
            // "Compositing back into the live MSAA attachment" note. Pass 1
            // above always targets the single-sample scratch texture, so it
            // keeps the default (1x).
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_composite"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            format,
            blur_pipeline,
            composite_pipeline,
            bind_group_layout,
            sampler,
            reduced: Arc::default(),
        }
    }
}

impl BackdropBlur {
    /// Recreate the scratch texture for a new target size. No-op if the
    /// (clamped) size is unchanged.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.resize_lazy(width, height);
        self.full_scratch(device);
    }

    pub(super) fn resize_lazy(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if width == self.width && height == self.height {
            return;
        }
        self.scratch_view.take();
        if let Some(reduced) = self.reduced.get_mut() {
            reduced.release_scratch();
        }
        self.width = width;
        self.height = height;
    }

    pub(super) fn full_scratch(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        self.scratch_view
            .get_or_init(|| create_scratch_view(device, self.format, self.width, self.height))
    }

    /// Logical scratch storage, excluding driver allocation overhead.
    /// The embedded entry point restricts this resource to four-byte formats.
    pub(super) fn scratch_bytes(&self) -> u64 {
        let full = u64::from(self.width) * u64::from(self.height) * 4;
        u64::from(self.scratch_view.get().is_some()) * full
            + self
                .reduced
                .get()
                .map_or(0, |reduced| reduced.scratch_bytes())
    }

    /// Blur whatever `target.source` already holds behind `backdrop.rect`
    /// and composite `backdrop.tint` over the blurred result into
    /// `target.draw_target`, clipped to `backdrop.corner_radii`.
    /// `transform` maps the coverage geometry in logical scene coordinates.
    /// `device_pixel_ratio` is the frame's physical-pixels-per-logical-pixel
    /// ratio (ADR 0006 §"Viewport units contract") — `backdrop.blur_radius`
    /// is authored in logical px like every other geometry value in the
    /// scene, so it scales with DPI here, at draw time, the same way a
    /// `Stroke` or corner radius does. Exterior-halo backdrops supply
    /// `coverage_scale_y` to project their logical coverage per axis.
    ///
    /// See [`BackdropCompositeTarget`] for what each of its three fields
    /// must be and why; see the module docs' "Compositing back into the
    /// live MSAA attachment" note for why passing the resolved intermediate
    /// as `draw_target` under MSAA would lose this composite at the next resolve.
    ///
    /// The caller must not hold an open render pass on `target.source` or
    /// `target.draw_target` when this is called — pass 1 samples `source`,
    /// which a still-open pass targeting the same texture cannot do. See
    /// the module docs.
    /// `scissor` is the physical-pixel GPU scissor box (#336, `(x, y, width,
    /// height)`) pass 2's composite draw is restricted to — e.g. the
    /// `ScrollArea` the backdrop sits inside, converted to physical pixels
    /// by `render::scissor_rect_px`. Callers resolve the `None`-clip and
    /// empty-after-clamping cases themselves (the latter by skipping this
    /// call entirely — `wgpu` rejects a zero-size scissor rect) and always
    /// pass a real, non-empty box here.
    /// `clip_mask_bind_group` (#511) is bound at pass 2's `@group(1)` —
    /// the caller's own [`crate::render::Renderer::clip_mask_bind_group`]
    /// result for whatever `Primitive::PushClipRounded` scope (if any)
    /// was active when this `Backdrop` was recorded; a
    /// [`crate::render::ClipMask::NONE`] bind group for the unclipped
    /// case makes `fs_composite`'s own mask test a no-op, same as every
    /// other #511 clip-masked pipeline.
    /// `draw_underlay` can paint the panel's own shadow after sampling the
    /// scene, so the final composite covers the shadow inside the panel.
    #[allow(clippy::too_many_arguments)] // `scissor` (#336) + `clip_mask_bind_group` (#511) join the existing load-bearing composite inputs; same escape hatch as `draw_pass_segment`.
    pub fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: BackdropCompositeTarget<'_>,
        backdrop: &Backdrop,
        transform: Option<Affine2>,
        device_pixel_ratio: f32,
        coverage_scale_y: Option<f32>,
        scissor: (u32, u32, u32, u32),
        clip_mask_bind_group: &wgpu::BindGroup,
        draw_underlay: impl FnOnce(&mut wgpu::CommandEncoder),
    ) {
        let source = target.source;
        let scratch = self.full_scratch(device);
        let blur_params = self.blur_params(backdrop.blur_radius.max(0.0) * device_pixel_ratio);

        // Pass 1: horizontal blur from the source into full-resolution scratch.
        #[cfg(all(test, feature = "gpu-tests"))]
        self.study_transient_bytes
            .set(self.study_transient_bytes.get() + std::mem::size_of::<BlurParams>() as u64);
        let blur_params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mikui-graphics Backdrop Blur Params"),
            contents: bytemuck::bytes_of(&blur_params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let blur_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-graphics Backdrop Blur Bind Group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: blur_params_buffer.as_entire_binding(),
                },
            ],
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-graphics Backdrop Blur Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scratch,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                #[cfg(not(all(test, feature = "gpu-tests")))]
                timestamp_writes: None,
                #[cfg(all(test, feature = "gpu-tests"))]
                timestamp_writes: self
                    .study_host_timing
                    .as_ref()
                    .map(|timing| timing.writes())
                    .or_else(|| {
                        self.timing_queries
                            .as_ref()
                            .filter(|_| self.timing_indices.0.is_some())
                            .map(|query_set| wgpu::RenderPassTimestampWrites {
                                query_set,
                                beginning_of_pass_write_index: self.timing_indices.0,
                                end_of_pass_write_index: None,
                            })
                    }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.blur_pipeline);
            pass.set_bind_group(0, &blur_bind_group, &[]);
            #[cfg(all(test, feature = "gpu-tests"))]
            if self.study_selective_horizontal {
                assert!(transform.is_none() && coverage_scale_y.is_none());
                let (x, y, w, h) = selective_horizontal_bounds(
                    backdrop,
                    device_pixel_ratio,
                    (self.width, self.height),
                );
                pass.set_scissor_rect(x, y, w, h);
            }
            let region_enabled = self.host_region_4k
                && [64.0, 128.0].contains(&(backdrop.blur_radius * device_pixel_ratio));
            #[cfg(all(test, feature = "gpu-tests"))]
            let region_enabled = region_enabled || self.study_host_region;
            if region_enabled && transform.is_none() && coverage_scale_y.is_none() {
                if let Some((x, y, w, h)) =
                    host_region_bounds(backdrop, device_pixel_ratio, (self.width, self.height))
                {
                    pass.set_scissor_rect(x, y, w, h);
                    #[cfg(all(test, feature = "gpu-tests"))]
                    self.study_region_draws
                        .set(self.study_region_draws.get() + 1);
                }
            }
            pass.draw(0..3, 0..1);
        }

        draw_underlay(encoder);

        self.composite_panel(
            device,
            encoder,
            target,
            scratch,
            &self.composite_pipeline,
            backdrop,
            transform,
            device_pixel_ratio,
            coverage_scale_y,
            scissor,
            clip_mask_bind_group,
            blur_params,
        );
    }

    fn blur_params(&self, physical_radius: f32) -> BlurParams {
        let sigma = (physical_radius * 0.5).max(0.0001);
        BlurParams {
            texel: [1.0 / self.width as f32, 1.0 / self.height as f32],
            sigma,
            step: (sigma / TAPS).max(1.0),
        }
    }

    // Final panel draw shared by vertical blur and reduced reconstruction.
    #[allow(clippy::too_many_arguments)]
    fn composite_panel(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: BackdropCompositeTarget<'_>,
        scratch: &wgpu::TextureView,
        pipeline: &wgpu::RenderPipeline,
        backdrop: &Backdrop,
        transform: Option<Affine2>,
        device_pixel_ratio: f32,
        coverage_scale_y: Option<f32>,
        scissor: (u32, u32, u32, u32),
        clip_mask_bind_group: &wgpu::BindGroup,
        BlurParams { texel, sigma, step }: BlurParams,
    ) {
        let vertices = composite_vertices(
            backdrop,
            transform,
            device_pixel_ratio,
            coverage_scale_y,
            self.width as f32,
            self.height as f32,
        );
        if vertices.is_empty() {
            return;
        }
        #[cfg(all(test, feature = "gpu-tests"))]
        self.study_transient_bytes.set(
            self.study_transient_bytes.get()
                + (std::mem::size_of::<CompositeParams>()
                    + std::mem::size_of_val(vertices.as_slice())) as u64,
        );
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mikui-graphics Backdrop Composite Vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let composite_params = CompositeParams {
            texel,
            sigma,
            step,
            tint: backdrop.tint.to_linear_rgba(),
        };
        let composite_params_buffer =
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mikui-graphics Backdrop Composite Params"),
                contents: bytemuck::bytes_of(&composite_params),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-graphics Backdrop Composite Bind Group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scratch),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: composite_params_buffer.as_entire_binding(),
                },
            ],
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-graphics Backdrop Composite Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.draw_target,
                    depth_slice: None,
                    resolve_target: target.resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                #[cfg(not(all(test, feature = "gpu-tests")))]
                timestamp_writes: None,
                #[cfg(all(test, feature = "gpu-tests"))]
                timestamp_writes: self
                    .study_host_timing
                    .as_ref()
                    .map(|timing| timing.writes())
                    .or_else(|| {
                        self.timing_queries
                            .as_ref()
                            .filter(|_| self.timing_indices.1.is_some())
                            .map(|query_set| wgpu::RenderPassTimestampWrites {
                                query_set,
                                beginning_of_pass_write_index: None,
                                end_of_pass_write_index: self.timing_indices.1,
                            })
                    }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &composite_bind_group, &[]);
            pass.set_bind_group(1, clip_mask_bind_group, &[]);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            let (x, y, width, height) = scissor;
            pass.set_scissor_rect(x, y, width, height);
            pass.draw(0..vertices.len() as u32, 0..1);
        }
    }
}

// Reuse #783's exact halo, only after validating every input on which it relies.
// Used by the bounded embedded opt-in and the original feasibility experiment.
fn host_region_bounds(
    panel: &Backdrop,
    dpr: f32,
    size: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    if !screen_panel_overlaps(panel, dpr, (0, 0, size.0, size.1))
        || !(16.0..=128.0).contains(&(panel.blur_radius * dpr))
    {
        return None;
    }
    let bounds = selective_horizontal_bounds(panel, dpr, size);
    // Full coverage and large sampling footprints keep the full-resolution route.
    (u64::from(bounds.2) * u64::from(bounds.3) * 2 < u64::from(size.0) * u64::from(size.1))
        .then_some(bounds)
}

fn screen_panel_overlaps(panel: &Backdrop, dpr: f32, scissor: (u32, u32, u32, u32)) -> bool {
    let rect = panel.rect;
    let (x, y, width, height) = scissor;
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
        rect.origin.x + rect.size.width,
        rect.origin.y + rect.size.height,
        rect.origin.x * dpr,
        rect.origin.y * dpr,
        (rect.origin.x + rect.size.width) * dpr,
        (rect.origin.y + rect.size.height) * dpr,
        panel.blur_radius,
        dpr,
        panel.corner_radii.top_left,
        panel.corner_radii.top_right,
        panel.corner_radii.bottom_left,
        panel.corner_radii.bottom_right,
    ]
    .into_iter()
    .all(f32::is_finite)
        && rect.size.width > 0.0
        && rect.size.height > 0.0
        && dpr > 0.0
        && width > 0
        && height > 0
        && rect.origin.x * dpr < (x + width) as f32
        && rect.origin.y * dpr < (y + height) as f32
        && (rect.origin.x + rect.size.width) * dpr > x as f32
        && (rect.origin.y + rect.size.height) * dpr > y as f32
}

fn selective_horizontal_bounds(
    panel: &Backdrop,
    dpr: f32,
    size: (u32, u32),
) -> (u32, u32, u32, u32) {
    let sigma = (panel.blur_radius.max(0.0) * dpr * 0.5).max(0.0001);
    // Vertical taps read horizontal results up to 4 * step pixels away.
    // Two extra pixels conservatively cover bilinear support, fractional
    // pane bounds and UV interpolation roundoff. Horizontal source taps
    // still sample the complete immutable snapshot; no x halo is needed
    // for those reads. Scratch extent, viewport and normalized UVs stay exact.
    let halo_y = 4.0 * (sigma / TAPS).max(1.0) + 2.0;
    let x0 = (panel.rect.origin.x * dpr - 2.0).floor().max(0.0) as u32;
    let y0 = (panel.rect.origin.y * dpr - halo_y).floor().max(0.0) as u32;
    let x1 = ((panel.rect.origin.x + panel.rect.size.width) * dpr + 2.0)
        .ceil()
        .min(size.0 as f32) as u32;
    let y1 = ((panel.rect.origin.y + panel.rect.size.height) * dpr + halo_y)
        .ceil()
        .min(size.1 as f32) as u32;
    assert!(x1 > x0 && y1 > y0, "study requires a visible pane");
    (x0, y0, x1 - x0, y1 - y0)
}

fn create_scratch_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-graphics Backdrop Blur Scratch"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Triangle-fan the same rounded-rect boundary a rounded `Quad` fill uses
/// (`tessellation::rounded_rect_boundary`), emitting NDC position + a
/// pixel-space UV (the backdrop textures are sized to the physical target,
/// and every `Scene` primitive's pixel coordinates are already top-down —
/// the same space the texture's rows run in — so `uv = position / size`
/// needs no y-flip, unlike `present.wgsl`'s NDC-derived UV).
///
/// `backdrop.rect`/`corner_radii` are authored in **logical** px (ADR 0006
/// §"Viewport units contract"), like every other geometry value in the
/// scene, while `width`/`height` are the target's **physical**-pixel size —
/// legacy backdrops build the boundary in physical pixels using the scalar
/// ratio. Exterior-halo backdrops build and transform the boundary in logical
/// pixels, then apply both target ratios to match the halo and clip.
fn composite_vertices(
    backdrop: &Backdrop,
    transform: Option<Affine2>,
    device_pixel_ratio: f32,
    coverage_scale_y: Option<f32>,
    width: f32,
    height: f32,
) -> Vec<CompositeVertex> {
    if backdrop.rect.size.width <= 0.0 || backdrop.rect.size.height <= 0.0 {
        return Vec::new();
    }
    let width = width.max(1.0);
    let height = height.max(1.0);
    let dpr = device_pixel_ratio.max(f32::EPSILON);
    let (boundary_scale, pixel_scale) = match coverage_scale_y {
        Some(scale_y) => (1.0, [dpr, scale_y.max(f32::EPSILON)]),
        None => (dpr, [1.0, 1.0]),
    };
    let rect = Rect::new(
        Point::new(
            backdrop.rect.origin.x * boundary_scale,
            backdrop.rect.origin.y * boundary_scale,
        ),
        Size::new(
            backdrop.rect.size.width * boundary_scale,
            backdrop.rect.size.height * boundary_scale,
        ),
    );
    let corner_radii = CornerRadii {
        top_left: backdrop.corner_radii.top_left * boundary_scale,
        top_right: backdrop.corner_radii.top_right * boundary_scale,
        bottom_right: backdrop.corner_radii.bottom_right * boundary_scale,
        bottom_left: backdrop.corner_radii.bottom_left * boundary_scale,
    };
    let radii = clamp_corner_radii(rect, corner_radii);
    let boundary = rounded_rect_boundary(rect, radii, CORNER_ARC_SEGMENTS);
    if boundary.len() < 3 {
        return Vec::new();
    }
    let center = Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    );
    // Keep the affine translation in the same units as the boundary.
    let transform = transform.map(|affine| Affine2 {
        tx: affine.tx * boundary_scale,
        ty: affine.ty * boundary_scale,
        ..affine
    });
    let to_vertex = |point: Point| {
        let p = transform.map_or(point, |affine| affine.apply(point));
        let uv = [p.x * pixel_scale[0] / width, p.y * pixel_scale[1] / height];
        CompositeVertex {
            position: [uv[0] * 2.0 - 1.0, 1.0 - uv[1] * 2.0, 0.0],
            uv,
        }
    };
    let n = boundary.len();
    let mut vertices = Vec::with_capacity(n * 3);
    for i in 0..n {
        vertices.push(to_vertex(center));
        vertices.push(to_vertex(boundary[i]));
        vertices.push(to_vertex(boundary[(i + 1) % n]));
    }
    vertices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_wgsl_parses_and_validates() {
        use wgpu::naga;
        for source in [
            include_str!("backdrop.wgsl"),
            concat!(
                include_str!("backdrop.wgsl"),
                include_str!("backdrop_reduced.wgsl")
            ),
        ] {
            let module = naga::front::wgsl::parse_str(source).expect("backdrop shader must parse");
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            );
            validator
                .validate(&module)
                .expect("backdrop shader must pass naga validation");
        }
    }

    #[test]
    fn zero_size_rect_yields_no_composite_vertices() {
        let backdrop = Backdrop {
            rect: crate::types::Rect::new(
                crate::types::Point::new(0.0, 0.0),
                crate::types::Size::new(0.0, 0.0),
            ),
            corner_radii: crate::types::CornerRadii::all(8.0),
            blur_radius: 24.0,
            tint: crate::types::Color::rgba(0.0, 0.0, 0.0, 0.4),
        };
        assert!(composite_vertices(&backdrop, None, 1.0, None, 400.0, 300.0).is_empty());
    }

    #[test]
    fn composite_vertices_stay_within_the_target_and_map_uv_to_position() {
        let backdrop = Backdrop {
            rect: crate::types::Rect::new(
                crate::types::Point::new(20.0, 30.0),
                crate::types::Size::new(100.0, 60.0),
            ),
            corner_radii: crate::types::CornerRadii::all(12.0),
            blur_radius: 24.0,
            tint: crate::types::Color::rgba(0.0, 0.0, 0.0, 0.4),
        };
        let vertices = composite_vertices(&backdrop, None, 1.0, None, 400.0, 300.0);
        assert!(!vertices.is_empty());
        for v in &vertices {
            assert!((-1.0..=1.0).contains(&v.position[0]));
            assert!((-1.0..=1.0).contains(&v.position[1]));
            assert!((0.0..=1.0).contains(&v.uv[0]));
            assert!((0.0..=1.0).contains(&v.uv[1]));
            // uv is exactly the NDC-to-pixel inverse of position (modulo the
            // y-flip NDC applies and uv does not) — pin that relationship so
            // a future edit to one mapping can't silently desync the other.
            let expected_u = (v.position[0] + 1.0) * 0.5;
            let expected_v = (1.0 - v.position[1]) * 0.5;
            assert!((v.uv[0] - expected_u).abs() < 1e-5);
            assert!((v.uv[1] - expected_v).abs() < 1e-5);
        }
    }

    #[test]
    fn composite_vertices_scale_with_device_pixel_ratio() {
        // Regression (#251 review): `backdrop.rect` is authored in logical
        // px but `width`/`height` are the physical target size, so a
        // logical-px rect must occupy the *same* relative portion of the
        // physical target at every DPI — a HiDPI (2x) window doubles both
        // the rect's physical size and the target's physical size, so the
        // NDC/uv coverage here must come out identical to the 1x case, not
        // half of it. (The bug this guards: `composite_vertices` used to
        // skip the `device_pixel_ratio` scale entirely, leaving the panel
        // undersized and mispositioned at any ratio other than 1x, even
        // though the panel's border — drawn through the ordinary `Quad`
        // path, which already scales correctly — looked fine.)
        let backdrop = Backdrop {
            rect: crate::types::Rect::new(
                crate::types::Point::new(20.0, 30.0),
                crate::types::Size::new(100.0, 60.0),
            ),
            corner_radii: crate::types::CornerRadii::all(12.0),
            blur_radius: 24.0,
            tint: crate::types::Color::rgba(0.0, 0.0, 0.0, 0.4),
        };
        let at_1x = composite_vertices(&backdrop, None, 1.0, None, 400.0, 300.0);
        let at_2x = composite_vertices(&backdrop, None, 2.0, None, 800.0, 600.0);
        assert_eq!(at_1x.len(), at_2x.len());
        assert!(!at_1x.is_empty());
        for (a, b) in at_1x.iter().zip(at_2x.iter()) {
            for i in 0..3 {
                assert!(
                    (a.position[i] - b.position[i]).abs() < 1e-4,
                    "position[{i}] differs between 1x and 2x: {:?} vs {:?}",
                    a.position,
                    b.position
                );
            }
            for i in 0..2 {
                assert!(
                    (a.uv[i] - b.uv[i]).abs() < 1e-4,
                    "uv[{i}] differs between 1x and 2x: {:?} vs {:?}",
                    a.uv,
                    b.uv
                );
            }
        }
    }

    #[test]
    fn transformed_composite_vertices_keep_screen_space_uvs_at_2x_dpr() {
        let backdrop = Backdrop {
            rect: Rect::new(Point::new(20.0, 30.0), Size::new(100.0, 60.0)),
            corner_radii: CornerRadii::all(12.0),
            blur_radius: 24.0,
            tint: crate::types::Color::TRANSPARENT,
        };
        let transform = Affine2 {
            tx: 80.0,
            ty: 15.0,
            ..Affine2::around_pivot(Point::new(0.0, 0.0), std::f32::consts::FRAC_PI_4, 2.0)
        };
        let local = composite_vertices(&backdrop, None, 1.0, None, 400.0, 300.0);
        let transformed = composite_vertices(&backdrop, Some(transform), 2.0, None, 800.0, 600.0);
        assert_eq!(local.len(), transformed.len());
        assert!(!local.is_empty());
        for (local, transformed) in local.iter().zip(&transformed) {
            let x = local.uv[0] * 400.0;
            let y = local.uv[1] * 300.0;
            let u = (std::f32::consts::SQRT_2 * (x - y) + 80.0) * 2.0 / 800.0;
            let v = (std::f32::consts::SQRT_2 * (x + y) + 15.0) * 2.0 / 600.0;
            assert!((transformed.uv[0] - u).abs() < 1e-5);
            assert!((transformed.uv[1] - v).abs() < 1e-5);
            assert!((transformed.position[0] - (2.0 * u - 1.0)).abs() < 1e-5);
            assert!((transformed.position[1] - (1.0 - 2.0 * v)).abs() < 1e-5);
        }
    }

    #[test]
    fn exterior_halo_composite_vertices_use_both_target_ratios() {
        let backdrop = Backdrop {
            rect: Rect::new(Point::new(35.0, 4800.0), Size::new(180.0, 340.0)),
            corner_radii: CornerRadii::all(24.0),
            blur_radius: 24.0,
            tint: crate::types::Color::TRANSPARENT,
        };
        let logical_size = Size::new(390.0, 6000.0);
        let target = Size::new(532.0, 8192.0);
        let scale_x = target.width / logical_size.width;
        let scale_y = target.height / logical_size.height;
        let transform = Affine2::around_pivot(Point::new(125.0, 4970.0), 0.2, 0.8);
        let local = composite_vertices(
            &backdrop,
            None,
            1.0,
            None,
            logical_size.width,
            logical_size.height,
        );
        assert!(!local.is_empty());
        for transform in [None, Some(transform)] {
            let vertices = composite_vertices(
                &backdrop,
                transform,
                scale_x,
                Some(scale_y),
                target.width,
                target.height,
            );
            assert_eq!(local.len(), vertices.len());
            for (local, vertex) in local.iter().zip(&vertices) {
                let point = Point::new(
                    local.uv[0] * logical_size.width,
                    local.uv[1] * logical_size.height,
                );
                let point = transform.map_or(point, |affine| affine.apply(point));
                let u = point.x / logical_size.width;
                let v = point.y / logical_size.height;
                assert!((vertex.uv[0] - u).abs() < 1e-6);
                assert!((vertex.uv[1] - v).abs() < 1e-6);
                assert!((vertex.position[0] - (2.0 * u - 1.0)).abs() < 1e-6);
                assert!((vertex.position[1] - (1.0 - 2.0 * v)).abs() < 1e-6);
            }
        }
    }

    // ---- GPU acceptance tests (#187): real-content sampling + blur ---------
    //
    // Reuses the #106 surfaceless `OffscreenRenderer` harness exactly as
    // `embedded::tests::gpu` and `slug_gpu` do: it stands in for "the
    // already-rendered frame behind the panel" with its own
    // RENDER_ATTACHMENT | COPY_SRC | TEXTURE_BINDING-less target — actually
    // reused directly as the `target` this module composites into and
    // reads back from, since its format (`Rgba8Unorm`) matches
    // `super::INTERMEDIATE_FORMAT`.
    #[cfg(feature = "gpu-tests")]
    mod gpu {
        use super::super::*;
        use crate::render::offscreen::OffscreenRenderer;
        use crate::types::{Color, CornerRadii, Point, Rect, Size};

        fn host(width: u32, height: u32) -> OffscreenRenderer {
            if cfg!(target_os = "macos") {
                OffscreenRenderer::with_backends(wgpu::Backends::METAL, width, height)
            } else {
                OffscreenRenderer::new(width, height)
            }
            .expect("offscreen backdrop tests need an adapter and device")
        }

        /// #511: every GPU acceptance test below composites a `Backdrop`
        /// with no `ScrollArea` clip in play — the layout `BackdropBlur::new`
        /// now requires, plus an unclipped (`ClipMask::NONE`) bind group for
        /// `composite`, matching the no-op `Renderer` itself binds for the
        /// common unclipped case (see `Renderer::noop_clip_mask_bind_group`).
        fn noop_clip_mask(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroup) {
            let layout = crate::render::build_clip_mask_bind_group_layout(device);
            let bind_group =
                crate::render::build_clip_mask_bind_group(device, &layout, &[], 1.0, 1.0);
            (layout, bind_group)
        }

        fn pixel_at(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
            let idx = ((y * width + x) * 4) as usize;
            [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
        }

        fn panel(size: u32) -> Backdrop {
            Backdrop {
                rect: Rect::new(
                    Point::new(size as f32 * 0.25, size as f32 * 0.25),
                    Size::new(size as f32 * 0.5, size as f32 * 0.5),
                ),
                corner_radii: CornerRadii::all(0.0),
                blur_radius: 16.0,
                // No tint — isolate the blur/sampling behavior from the mix.
                tint: Color::rgba(0.0, 0.0, 0.0, 0.0),
            }
        }

        #[test]
        fn dark_glass_panel_excludes_its_halo_from_the_blurred_backdrop() {
            use crate::components::{glass_panel, glass_panel_with_exterior_halo};
            use crate::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
            use crate::theme::{GlassMode, GlassStyle, WgpuTheme};
            use crate::types::{ActiveTransform, NodeTransform, Primitive, Quad, Scene};
            use mikui_text::BitmapTextSystem;

            let size = 128;
            let host = host(size, size);
            let device = host.device();
            let (clip_mask_layout, clip_mask) = noop_clip_mask(device);
            let blur = BackdropBlur::new(device, host.format(), size, size, 1, &clip_mask_layout);
            let mut ui = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
            let text = BitmapTextSystem::new();
            let theme = WgpuTheme::dark();
            let halo_style = theme.glass_panel_style();
            let mut style = halo_style;
            let viewport = Size::new(size as f32, size as f32);
            let panel_rect = Rect::new(Point::new(40.0, 40.0), Size::new(48.0, 48.0));
            let [r, g, b, a] = theme.tokens.surface.to_linear_rgba().map(f64::from);
            type DrawPanel = fn(&mut Scene, Rect, GlassStyle, GlassMode) -> Rect;
            let render = |ui: &mut EmbeddedRenderer,
                          style,
                          draw_panel: DrawPanel,
                          stripe_x,
                          transform: Option<NodeTransform>| {
                host.clear(wgpu::Color { r, g, b, a });
                let mut scene = Scene::new(viewport);
                draw_panel(&mut scene, panel_rect, style, GlassMode::Blur);
                let mut encoder = device.create_command_encoder(&Default::default());
                let mut draw = |encoder: &mut wgpu::CommandEncoder,
                                primitive: &Primitive,
                                transform: Option<NodeTransform>| {
                    let mut segment = Scene::new(viewport);
                    if let Some(transform) = transform {
                        segment.push_transform(transform);
                    }
                    segment.push(primitive.clone());
                    if transform.is_some() {
                        segment.pop_transform();
                    }
                    ui.render_into(
                        device,
                        host.queue(),
                        encoder,
                        host.view(),
                        (size, size),
                        &segment,
                        &text,
                    );
                };
                // Keep the stripe fixed in screen space behind the glass.
                draw(
                    &mut encoder,
                    &Primitive::Quad(Quad {
                        rect: Rect::new(Point::new(stripe_x, 20.0), Size::new(6.0, 72.0)),
                        fill: Color::rgba(0.35, 0.35, 0.35, 1.0),
                        corner_radii: CornerRadii::all(0.0),
                        stroke: None,
                    }),
                    None,
                );
                for primitive in &scene.primitives {
                    let (backdrop, coverage_transform) = match primitive {
                        Primitive::Backdrop(backdrop) => (backdrop, None),
                        Primitive::BackdropWithShadow { backdrop, .. } => (
                            backdrop,
                            transform.map(|t| ActiveTransform::IDENTITY.compose_local(t).affine),
                        ),
                        _ => {
                            draw(&mut encoder, primitive, transform);
                            continue;
                        }
                    };
                    blur.composite(
                        device,
                        &mut encoder,
                        BackdropCompositeTarget {
                            source: host.view(),
                            draw_target: host.view(),
                            resolve_target: None,
                        },
                        backdrop,
                        coverage_transform,
                        1.0,
                        matches!(primitive, Primitive::BackdropWithShadow { .. }).then_some(1.0),
                        (0, 0, size, size),
                        &clip_mask,
                        |encoder| {
                            if matches!(primitive, Primitive::BackdropWithShadow { .. }) {
                                // Embedded rendering draws the shadow from
                                // the same primitive and skips its blur.
                                draw(encoder, primitive, transform);
                            }
                        },
                    );
                }
                host.queue().submit([encoder.finish()]);
                host.read_rgba().unwrap()
            };

            let with_halo = render(&mut ui, style, glass_panel_with_exterior_halo, 48.0, None);
            let with_custom_shadow = render(&mut ui, style, glass_panel, 48.0, None);
            style.shadow.color = Color::TRANSPARENT;
            let without_halo = render(&mut ui, style, glass_panel_with_exterior_halo, 48.0, None);
            let pixel = |frame: &[u8], x, y| pixel_at(frame, size, x, y);
            assert!(
                pixel(&without_halo, 56, 64)[0] > pixel(&without_halo, 70, 64)[0],
                "the blur should spread the stripe beyond its original bounds"
            );
            for (x, y) in [(64, 64), (64, 42), (64, 85), (42, 64), (85, 64), (56, 64)] {
                assert_eq!(
                    pixel(&with_halo, x, y),
                    pixel(&without_halo, x, y),
                    "the halo must stay out of the glass interior at ({x}, {y})"
                );
            }
            assert!(
                pixel(&with_halo, 70, 89)[0] >= pixel(&without_halo, 70, 89)[0] + 2,
                "the halo should lift the surface outside the panel"
            );
            assert!(
                pixel(&with_custom_shadow, 70, 64)[0] > pixel(&without_halo, 70, 64)[0],
                "the ordinary glass panel should sample its white shadow"
            );

            let scale = Some(NodeTransform {
                pivot: Point::new(64.0, 64.0),
                rotation: 0.0,
                scale: 2.0,
                opacity: 1.0,
            });
            let scaled_halo_style = GlassStyle {
                tint: Color::TRANSPARENT,
                ..halo_style
            };
            style.tint = Color::TRANSPARENT;
            let draw_panel = glass_panel_with_exterior_halo;
            let unscaled = render(&mut ui, style, draw_panel, 94.0, None);
            let scaled_without_halo = render(&mut ui, style, draw_panel, 94.0, scale);
            let scaled_with_halo = render(&mut ui, scaled_halo_style, draw_panel, 94.0, scale);
            assert!(
                pixel(&scaled_without_halo, 100, 64)[0] > pixel(&unscaled, 100, 64)[0],
                "scaled coverage should blur the stripe into (100, 64)"
            );
            assert_eq!(
                pixel(&scaled_with_halo, 100, 64),
                pixel(&scaled_without_halo, 100, 64),
                "the blur should cover the halo at (100, 64)"
            );
            assert!(
                pixel(&scaled_with_halo, 64, 113)[0] > pixel(&scaled_without_halo, 64, 113)[0],
                "the halo should be visible outside the scaled panel"
            );
        }

        #[test]
        fn interior_tracks_the_live_backdrop_not_a_static_texture() {
            let size = 64u32;
            let host = host(size, size);
            let (clip_mask_layout, clip_mask_bind_group) = noop_clip_mask(host.device());
            let blur = BackdropBlur::new(
                host.device(),
                host.format(),
                size,
                size,
                1,
                &clip_mask_layout,
            );
            let backdrop = panel(size);
            let center = size / 2;

            host.clear(wgpu::Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });
            {
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("backdrop red test encoder"),
                        });
                blur.composite(
                    host.device(),
                    &mut encoder,
                    BackdropCompositeTarget {
                        source: host.view(),
                        draw_target: host.view(),
                        resolve_target: None,
                    },
                    &backdrop,
                    None,
                    1.0,
                    None,
                    (0, 0, size, size),
                    &clip_mask_bind_group,
                    |_| {},
                );
                host.queue().submit(Some(encoder.finish()));
            }
            let red_interior = pixel_at(
                &host.read_rgba().expect("red readback"),
                size,
                center,
                center,
            );

            host.clear(wgpu::Color {
                r: 0.0,
                g: 0.0,
                b: 1.0,
                a: 1.0,
            });
            {
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("backdrop blue test encoder"),
                        });
                blur.composite(
                    host.device(),
                    &mut encoder,
                    BackdropCompositeTarget {
                        source: host.view(),
                        draw_target: host.view(),
                        resolve_target: None,
                    },
                    &backdrop,
                    None,
                    1.0,
                    None,
                    (0, 0, size, size),
                    &clip_mask_bind_group,
                    |_| {},
                );
                host.queue().submit(Some(encoder.finish()));
            }
            let blue_interior = pixel_at(
                &host.read_rgba().expect("blue readback"),
                size,
                center,
                center,
            );

            assert_ne!(
                red_interior, blue_interior,
                "the panel's interior must track whatever was actually behind it \
                 this frame, not a texture captured once — red backdrop gave \
                 {red_interior:?}, blue backdrop gave {blue_interior:?}"
            );
            // It should still read as "mostly that color" (no tint, and a
            // uniform backdrop blurs to itself).
            assert!(red_interior[0] > 200 && red_interior[2] < 50);
            assert!(blue_interior[2] > 200 && blue_interior[0] < 50);
        }

        #[test]
        fn a_sharp_edge_behind_the_panel_blurs_into_a_gradient() {
            let size = 64u32;
            let host = host(size, size);
            let (clip_mask_layout, clip_mask_bind_group) = noop_clip_mask(host.device());
            let blur = BackdropBlur::new(
                host.device(),
                host.format(),
                size,
                size,
                1,
                &clip_mask_layout,
            );
            let backdrop = panel(size);

            // Clear red, then overwrite the right half with blue via a raw
            // copy-free approach isn't available on this harness, so instead
            // render a UI quad for the right half through the UI pipeline —
            // reuse the same technique `embedded`'s tests use (a scene +
            // `tessellate_primitives`) to paint a hard vertical edge straight
            // down the middle of the panel before compositing the blur.
            host.clear(wgpu::Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });
            {
                let ui_pipeline = crate::render::build_ui_pipeline(
                    host.device(),
                    host.format(),
                    1,
                    "fs_ui_triangles_encode_srgb",
                );
                let mut scene = crate::Scene::new(crate::Size::new(size as f32, size as f32));
                scene.push(crate::Primitive::Quad(crate::Quad {
                    rect: crate::Rect::new(
                        crate::Point::new(size as f32 * 0.5, 0.0),
                        crate::Size::new(size as f32 * 0.5, size as f32),
                    ),
                    fill: crate::Color::rgba(0.0, 0.0, 1.0, 1.0),
                    corner_radii: crate::CornerRadii::all(0.0),
                    stroke: None,
                }));
                let triangles = crate::tessellate_primitives(
                    &scene.primitives,
                    &mikui_text::BitmapTextSystem::new(),
                    1.0,
                );
                let vertices =
                    crate::render::gui_vertices(&triangles, size as f32, size as f32, None);
                let vertex_buffer =
                    host.device()
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("edge test vertices"),
                            contents: bytemuck::cast_slice(&vertices),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("edge paint encoder"),
                        });
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("edge paint pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: host.view(),
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(&ui_pipeline);
                    pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                    pass.draw(0..vertices.len() as u32, 0..1);
                }
                host.queue().submit(Some(encoder.finish()));
            }

            {
                let mut encoder =
                    host.device()
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("backdrop edge-blur encoder"),
                        });
                blur.composite(
                    host.device(),
                    &mut encoder,
                    BackdropCompositeTarget {
                        source: host.view(),
                        draw_target: host.view(),
                        resolve_target: None,
                    },
                    &backdrop,
                    None,
                    1.0,
                    None,
                    (0, 0, size, size),
                    &clip_mask_bind_group,
                    |_| {},
                );
                host.queue().submit(Some(encoder.finish()));
            }

            let after = host.read_rgba().expect("edge-blur readback");
            let mid_y = size / 2;
            let center = pixel_at(&after, size, size / 2, mid_y);
            // The exact seam must be a blend, not pure red or pure blue —
            // proof this is a multi-tap blur, not a single-tap copy.
            assert!(
                center[0] > 20 && center[0] < 235,
                "center red channel {} should sit between pure red and pure blue",
                center[0]
            );
            assert!(
                center[2] > 20 && center[2] < 235,
                "center blue channel {} should sit between pure red and pure blue",
                center[2]
            );
        }

        #[test]
        fn pixels_outside_the_rounded_rect_are_left_untouched() {
            let size = 64u32;
            let host = host(size, size);
            let (clip_mask_layout, clip_mask_bind_group) = noop_clip_mask(host.device());
            let blur = BackdropBlur::new(
                host.device(),
                host.format(),
                size,
                size,
                1,
                &clip_mask_layout,
            );
            // A fully rounded panel (radius = half the shorter side) so its
            // extreme corner pixel sits well outside the rounded polygon
            // while still inside the bounding rect.
            let backdrop = Backdrop {
                rect: Rect::new(
                    Point::new(size as f32 * 0.25, size as f32 * 0.25),
                    Size::new(size as f32 * 0.5, size as f32 * 0.5),
                ),
                corner_radii: CornerRadii::all(size as f32 * 0.25),
                blur_radius: 16.0,
                tint: Color::rgba(0.0, 1.0, 0.0, 1.0),
            };

            host.clear(wgpu::Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });
            let before = host.read_rgba().expect("baseline readback");
            let corner_x = (size as f32 * 0.25) as u32 + 1;
            let corner_y = (size as f32 * 0.25) as u32 + 1;
            let before_corner = pixel_at(&before, size, corner_x, corner_y);
            assert_eq!(
                before_corner,
                [255, 0, 0, 255],
                "precondition: solid red clear"
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("rounded-corner test encoder"),
                    });
            blur.composite(
                host.device(),
                &mut encoder,
                BackdropCompositeTarget {
                    source: host.view(),
                    draw_target: host.view(),
                    resolve_target: None,
                },
                &backdrop,
                None,
                1.0,
                None,
                (0, 0, size, size),
                &clip_mask_bind_group,
                |_| {},
            );
            host.queue().submit(Some(encoder.finish()));

            let after = host.read_rgba().expect("rounded-corner readback");
            let after_corner = pixel_at(&after, size, corner_x, corner_y);
            assert_eq!(
                after_corner, before_corner,
                "a pixel just inside the bounding rect but outside the rounded \
                 polygon must be untouched by the backdrop draw"
            );
        }

        /// The blur must read the latest resolved scene and leave its result
        /// in the live samples for the next consumer to resolve.
        #[test]
        fn backdrop_reads_and_survives_deferred_msaa_resolves() {
            let size = 64u32;
            let sample_count = 4;
            let host = host(size, size);
            let device = host.device();
            let queue = host.queue();
            let format = host.format();

            let intermediate = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("backdrop-msaa-regression intermediate"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let intermediate_view =
                intermediate.create_view(&wgpu::TextureViewDescriptor::default());

            let msaa = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("backdrop-msaa-regression multisampled color"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let msaa_view = msaa.create_view(&wgpu::TextureViewDescriptor::default());

            let (clip_mask_layout, clip_mask_bind_group) = noop_clip_mask(device);
            let blur =
                BackdropBlur::new(device, format, size, size, sample_count, &clip_mask_layout);
            let backdrop = Backdrop {
                rect: Rect::new(
                    Point::new(size as f32 * 0.25, size as f32 * 0.25),
                    Size::new(size as f32 * 0.5, size as f32 * 0.5),
                ),
                corner_radii: CornerRadii::all(0.0),
                blur_radius: 16.0,
                // Check both the sampled red scene and the blue tint.
                tint: Color::rgba(0.0, 0.0, 1.0, 0.5),
            };
            let center = (size / 2) as usize;

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("backdrop-msaa-regression encoder"),
            });

            // The UI segment writes to the live MSAA attachment.
            {
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("segment A"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &msaa_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 1.0,
                                g: 0.0,
                                b: 0.0,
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
            }

            crate::render::force_msaa_resolve(&mut encoder, &msaa_view, &intermediate_view);
            blur.composite(
                device,
                &mut encoder,
                BackdropCompositeTarget {
                    source: &intermediate_view,
                    draw_target: &msaa_view,
                    resolve_target: None,
                },
                &backdrop,
                None,
                1.0,
                None,
                (0, 0, size, size),
                &clip_mask_bind_group,
                |_| {},
            );

            crate::render::force_msaa_resolve(&mut encoder, &msaa_view, &intermediate_view);
            queue.submit(Some(encoder.finish()));

            let bytes_per_row = size * 4;
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("backdrop-msaa-regression readback"),
                size: (bytes_per_row * size) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut copy_encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            copy_encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &intermediate,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(bytes_per_row),
                        rows_per_image: Some(size),
                    },
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(Some(copy_encoder.finish()));

            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("device poll must drive the map callback to completion");
            rx.recv()
                .expect("map callback channel must not drop")
                .expect("readback buffer must map");
            let data = slice
                .get_mapped_range()
                .expect("mapped readback buffer must yield a view");
            let offset = center * bytes_per_row as usize + center * 4;
            let pixel = [
                data[offset],
                data[offset + 1],
                data[offset + 2],
                data[offset + 3],
            ];
            drop(data);
            readback.unmap();

            assert!(
                pixel[0].abs_diff(128) <= 2
                    && pixel[1] == 0
                    && pixel[2].abs_diff(128) <= 2
                    && pixel[3] == 255,
                "expected the resolved red scene mixed with blue tint, got {pixel:?}"
            );
        }

        /// #558 vibrancy review round 4: `fs_composite` used to hardcode its
        /// output alpha to `1.0`, making a translucent-tint `Backdrop` panel
        /// fully opaque even over a genuinely transparent (vibrant-window)
        /// clear — the real desktop blur a vibrant window shows elsewhere
        /// would have been fully blocked wherever a `Backdrop` sat, no matter
        /// how low its own tint's alpha was. A uniform, fully transparent
        /// `(0,0,0,0)` backdrop blurs to itself exactly (blurring a constant
        /// field is a no-op), so a 50%-tint panel over it must read back as
        /// 50% coverage, not fully opaque.
        #[test]
        fn transparent_tint_shows_the_live_backdrop_through_at_the_right_coverage() {
            let size = 64u32;
            let host = host(size, size);
            let (clip_mask_layout, clip_mask_bind_group) = noop_clip_mask(host.device());
            let blur = BackdropBlur::new(
                host.device(),
                host.format(),
                size,
                size,
                1,
                &clip_mask_layout,
            );
            let center = size / 2;

            // The premultiplied-consistent clear `Renderer::set_clear_color`
            // produces for a vibrant window: real `(0,0,0,0)`, not
            // "some color, alpha 0".
            host.clear(wgpu::Color::TRANSPARENT);

            let backdrop = Backdrop {
                rect: Rect::new(
                    Point::new(size as f32 * 0.25, size as f32 * 0.25),
                    Size::new(size as f32 * 0.5, size as f32 * 0.5),
                ),
                corner_radii: CornerRadii::all(0.0),
                blur_radius: 16.0,
                tint: Color::rgba(0.0, 0.0, 0.0, 0.5),
            };
            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("backdrop transparent-tint test encoder"),
                    });
            blur.composite(
                host.device(),
                &mut encoder,
                BackdropCompositeTarget {
                    source: host.view(),
                    draw_target: host.view(),
                    resolve_target: None,
                },
                &backdrop,
                None,
                1.0,
                None,
                (0, 0, size, size),
                &clip_mask_bind_group,
                |_| {},
            );
            host.queue().submit(Some(encoder.finish()));

            let [r, g, b, a] = pixel_at(
                &host.read_rgba().expect("transparent-tint readback"),
                size,
                center,
                center,
            );
            assert_eq!(
                [r, g, b],
                [0, 0, 0],
                "black tint over a transparent clear stays black"
            );
            assert!(
                (123..=132).contains(&a),
                "50%-alpha tint over a transparent clear must read back alpha ~128 \
                 (50% coverage) — got {a}, which is what forcing alpha to 1.0 \
                 (fully opaque) used to produce"
            );
        }
    }
}
