//! Browser canvas adapter for the shared present shader.

use super::{
    build_present_pipeline, create_present_bind_group, create_present_flags_buffer,
    create_present_sampler,
};

/// An opaque SDR present pass and its size-matched, readable attachment.
pub struct OpaqueSrgbPresent {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    flags: wgpu::Buffer,
    format: wgpu::TextureFormat,
    attachment: Option<Attachment>,
}

struct Attachment {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

impl OpaqueSrgbPresent {
    /// UI pipelines render linear-light values into this attachment.
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
    /// The attachment must support blending and filtered reads in the present pass.
    pub const USAGE: wgpu::TextureUsages =
        wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::TEXTURE_BINDING);

    /// The caller supplies an opaque SDR canvas and clears the UI attachment
    /// with alpha 1 before drawing. The canvas format determines who encodes
    /// sampled linear RGB for display.
    pub fn new(device: &wgpu::Device, canvas_format: wgpu::TextureFormat) -> Self {
        let (pipeline, layout) = build_present_pipeline(device, canvas_format);
        Self {
            pipeline,
            layout,
            sampler: create_present_sampler(device),
            flags: create_present_flags_buffer(device, canvas_format.is_srgb(), false),
            format: Self::FORMAT,
            attachment: None,
        }
    }

    /// A readable attachment in the canvas's own format, presented unchanged:
    /// for UI that draws as it would into the canvas but has to sample what it
    /// drew. The format must support [`Self::USAGE`].
    pub fn unchanged(device: &wgpu::Device, canvas_format: wgpu::TextureFormat) -> Self {
        let mut present = Self::new(device, canvas_format);
        // The shader passes texels through when it does not encode.
        present.flags = create_present_flags_buffer(device, true, false);
        present.format = canvas_format;
        present
    }

    /// Returns the UI attachment, replacing it only when the physical size changes.
    pub fn target(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &wgpu::TextureView {
        if self
            .attachment
            .as_ref()
            .is_none_or(|target| target.size != size)
        {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("mikui-web readable sRGB attachment"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: Self::USAGE,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let bind_group =
                create_present_bind_group(device, &self.layout, &view, &self.sampler, &self.flags);
            self.attachment = Some(Attachment {
                size,
                view,
                bind_group,
            });
        }
        &self.attachment.as_ref().expect("prepared attachment").view
    }

    /// Presents the attachment obtained via `target` into a size-matched canvas view.
    pub fn present(&self, encoder: &mut wgpu::CommandEncoder, canvas_view: &wgpu::TextureView) {
        let target = self
            .attachment
            .as_ref()
            .expect("prepare target before presenting");
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mikui-web sRGB present"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: canvas_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &target.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
