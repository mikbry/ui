//! `Primitive::Scrim` over a live target that can be sampled: a horizontal
//! pass from the target into a scratch texture, then a vertical pass that
//! composites the colour and replaces the target's pixels. See `scrim.wgsl`.
//!
//! The target is read and then written in separate passes, so it may be one
//! texture with both `RENDER_ATTACHMENT` and `TEXTURE_BINDING`, provided no
//! render pass on it is open across the call. A renderer creates this on the
//! first scrim it meets; a frame without one costs nothing.

use super::buffer_init::BufferInit as _;

use super::{snap_to_pixel_center, ActiveClip, ClipBox, PhysEdges};
use crate::types::{Color, Rect};

/// The scratch holds premultiplied sRGB-encoded values, so 8 bits do not band
/// dark colours.
const SCRATCH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One scrim of a frame, in the scene's logical px.
#[derive(Debug, Clone, Copy)]
pub(super) struct ScrimDraw {
    pub(super) rect: Rect,
    pub(super) color: Color,
    pub(super) sigma: f32,
    pub(super) clip: ActiveClip,
}

impl ScrimDraw {
    /// The target pixels the scrim replaces: those whose centre `rect` covers,
    /// inside the clip. `None` when there are none.
    pub(super) fn region(&self, dpr: [f32; 2], size: (u32, u32)) -> Option<ClipBox> {
        let own = PhysEdges {
            x0: snap_to_pixel_center(self.rect.origin.x, dpr[0]),
            y0: snap_to_pixel_center(self.rect.origin.y, dpr[1]),
            x1: snap_to_pixel_center(self.rect.width_end(), dpr[0]),
            y1: snap_to_pixel_center(self.rect.height_end(), dpr[1]),
        };
        let full = PhysEdges::full_target(size.0, size.1);
        own.intersect(self.clip.unwrap_or(full))
            .intersect(full)
            .to_clip_box()
    }
}

#[derive(Debug)]
pub(super) struct ScrimRenderer {
    layout: wgpu::BindGroupLayout,
    horizontal: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    linear_target: bool,
    /// See [`super::EmbeddedRenderer::set_scrims_in_alpha`].
    pub(super) in_alpha: bool,
    scratch: Option<((u32, u32), wgpu::TextureView)>,
}

impl ScrimRenderer {
    /// `format` and `sample_count` describe the attachment the composite
    /// writes. `linear_target` says whether a sample of the target yields
    /// linear-light values (true for an sRGB format too, which decodes).
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        sample_count: u32,
        linear_target: bool,
    ) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mikui-graphics Scrim Bind Group Layout"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("scrim.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-graphics Scrim Pipeline Layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry_point, format, count| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mikui-graphics Scrim Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_scrim"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        // Both passes replace what they cover.
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let horizontal = pipeline("fs_scrim_horizontal", SCRATCH_FORMAT, 1);
        let composite = pipeline("fs_scrim_composite", format, sample_count);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mikui-graphics Scrim Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            layout,
            horizontal,
            composite,
            sampler,
            linear_target,
            in_alpha: false,
            scratch: None,
        }
    }

    /// Allocate the scratch texture, or replace it after a resize.
    pub(super) fn prepare(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.scratch.as_ref().is_some_and(|(have, _)| *have == size) {
            return;
        }
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("mikui-graphics Scrim Scratch"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SCRATCH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        self.scratch = Some((size, view));
    }

    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) fn scratch_size(&self) -> Option<(u32, u32)> {
        self.scratch.as_ref().map(|(size, _)| *size)
    }

    /// Record one scrim. `source` is the target sampled, `target` the
    /// attachment written (the same view, or the multisampled attachment that
    /// `source` was just resolved from). `sigma` is in device px per axis.
    /// [`Self::prepare`] must have been called for the target's size.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        target: &wgpu::TextureView,
        region: ClipBox,
        sigma: [f32; 2],
        color: Color,
    ) {
        let (_, scratch) = self.scratch.as_ref().expect("prepared scrim scratch");
        let (x, y, width, height) = region;
        let mut params = [0u32; 12];
        for (slot, value) in params.iter_mut().zip([
            color.r,
            color.g,
            color.b,
            color.a,
            x as f32,
            y as f32,
            (x + width - 1) as f32,
            (y + height - 1) as f32,
            sigma[0],
            sigma[1],
        ]) {
            *slot = value.to_bits();
        }
        params[10] = u32::from(self.linear_target);
        params[11] = u32::from(self.in_alpha);
        // One buffer per scrim: nested scrims share one submission.
        let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mikui-graphics Scrim Parameters"),
            contents: bytemuck::cast_slice(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let mut pass = |from: &wgpu::TextureView, to, pipeline| {
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mikui-graphics Scrim Bind Group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(from),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-graphics Scrim Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: to,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_scissor_rect(x, y, width, height);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        };
        pass(source, scratch, &self.horizontal);
        pass(scratch, target, &self.composite);
    }
}
