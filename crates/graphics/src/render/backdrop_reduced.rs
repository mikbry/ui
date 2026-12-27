//! One shared half-resolution blur of the immutable host snapshot.

use super::{create_scratch_view, screen_panel_overlaps, BackdropBlur, BackdropCompositeTarget};
use super::{BlurParams, CompositeVertex};
use crate::render::buffer_init::BufferInit as _;
use crate::Backdrop;
use std::sync::OnceLock;

/// Only the first eligible radius in a snapshot call gets a reduced chain.
/// Subsequent panels with that radius can reconstruct from the same texture.
#[derive(Default)]
pub(in crate::render) struct ReducedBackdropFrame {
    radius: Option<f32>,
}

/// Built on first use and shared with every clone of the backdrop pipelines.
#[derive(Debug)]
pub(super) struct ReducedPipelines {
    passes: [wgpu::RenderPipeline; 3],
    reconstruct: wgpu::RenderPipeline,
}

#[derive(Debug)]
pub(super) struct ReducedBackdrop {
    passes: [wgpu::RenderPipeline; 3],
    reconstruct: wgpu::RenderPipeline,
    scratch: OnceLock<([wgpu::TextureView; 2], u64)>,
}

impl ReducedPipelines {
    fn new(
        device: &wgpu::Device,
        blur: &BackdropBlur,
        clip_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mikui-graphics Reduced Backdrop Shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("backdrop.wgsl"),
                    include_str!("backdrop_reduced.wgsl")
                )
                .into(),
            ),
        });
        let filter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-graphics Reduced Backdrop Filter Layout"),
            bind_group_layouts: &[Some(&blur.bind_group_layout)],
            immediate_size: 0,
        });
        let reconstruct_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-graphics Reduced Backdrop Composite Layout"),
            bind_group_layouts: &[Some(&blur.bind_group_layout), Some(clip_layout)],
            immediate_size: 0,
        });
        let vertex_layout = [Some(CompositeVertex::layout())];
        let pipeline = |entry, layout, vertex, buffers: &[_]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: blur.format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            passes: ["fs_reduce", "fs_blur_h", "fs_blur_v_low"]
                .map(|entry| pipeline(entry, &filter_layout, "vs_fullscreen", &[])),
            reconstruct: pipeline(
                "fs_reconstruct",
                &reconstruct_layout,
                "vs_composite",
                &vertex_layout,
            ),
        }
    }
}

impl ReducedBackdrop {
    fn new(
        device: &wgpu::Device,
        blur: &BackdropBlur,
        clip_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shared = blur
            .reduced_pipelines
            .get_or_init(|| ReducedPipelines::new(device, blur, clip_layout));
        Self {
            passes: shared.passes.clone(),
            reconstruct: shared.reconstruct.clone(),
            scratch: OnceLock::new(),
        }
    }

    pub(super) fn scratch_bytes(&self) -> u64 {
        self.scratch.get().map_or(0, |(_, bytes)| *bytes)
    }

    pub(super) fn release_scratch(&mut self) {
        self.scratch.take();
    }

    fn scratch(&self, device: &wgpu::Device, blur: &BackdropBlur) -> &[wgpu::TextureView; 2] {
        let (views, _) = self.scratch.get_or_init(|| {
            let (width, height) = (blur.width / 2, blur.height / 2);
            let views =
                std::array::from_fn(|_| create_scratch_view(device, blur.format, width, height));
            (views, u64::from(width) * u64::from(height) * 8)
        });
        views
    }

    fn filter_snapshot(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        blur: &BackdropBlur,
        source: &wgpu::TextureView,
        params: BlurParams,
    ) {
        // Use the physical texel size and index-space weights from the
        // reference. Scaling sigma along with the scratch would change the
        // weights; normalized offsets already preserve the radius.
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mikui-graphics Reduced Backdrop Params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let [a, b] = self.scratch(device, blur);
        // Every pass overwrites a whole half-size attachment. All reads
        // have defined texels, including outside panel and clip boundaries.
        // The shared ClampToEdge sampler bounds every tap to the snapshot.
        for ((input, output), pipeline) in
            [(source, a), (a, b), (b, a)].into_iter().zip(&self.passes)
        {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mikui-graphics Reduced Backdrop Bind Group"),
                layout: &blur.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(input),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&blur.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-graphics Reduced Backdrop Filter Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                #[cfg(all(test, feature = "gpu-tests"))]
                timestamp_writes: blur
                    .study_host_timing
                    .as_ref()
                    .map(|timing| timing.writes()),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

impl BackdropBlur {
    #[allow(clippy::too_many_arguments)] // Same inputs as the shared panel draw plus per-call state.
    pub(in crate::render) fn try_composite_reduced(
        &self,
        frame: &mut ReducedBackdropFrame,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: BackdropCompositeTarget<'_>,
        panel: &Backdrop,
        dpr: f32,
        scissor: (u32, u32, u32, u32),
        clip_layout: &wgpu::BindGroupLayout,
        clip_group: &wgpu::BindGroup,
    ) -> bool {
        let radius = panel.blur_radius * dpr;
        if !self.host_half_resolution
            || !(64.0..=128.0).contains(&radius)
            || frame.radius.is_some_and(|prepared| prepared != radius)
            || !screen_panel_overlaps(panel, dpr, scissor)
        {
            return false;
        }

        let reduced = self
            .reduced
            .get_or_init(|| Box::new(ReducedBackdrop::new(device, self, clip_layout)));
        let params = self.blur_params(radius);
        if frame.radius.is_none() {
            reduced.filter_snapshot(device, encoder, self, target.source, params);
            frame.radius = Some(radius);
        }
        self.composite_panel(
            device,
            encoder,
            target,
            &reduced.scratch(device, self)[0],
            &reduced.reconstruct,
            panel,
            None,
            dpr,
            None,
            scissor,
            clip_group,
            params,
        );
        true
    }
}
