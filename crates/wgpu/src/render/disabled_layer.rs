//! Offscreen-layer-compositing GPU resources behind `Primitive::PushLayer`/
//! `Primitive::PopLayer` (#558 vibrancy review round 8) — see
//! `crate::types::DisabledLayerMarker`'s own doc comment for the full "why",
//! and `disabled_layer.wgsl`'s own doc for the composite math. This file
//! owns only the GPU resources and the final composite draw; rendering the
//! layer's own children into [`DisabledLayerCompositor::layer_view`] happens
//! in [`super::Renderer::render`]'s own dispatch loop, via the ordinary
//! [`super::draw_pass_segment`] every other lane already uses — the exact
//! same shape [`super::backdrop::BackdropBlur`] follows for its own pass 2
//! (composite only; pass 1's blur has no analog here).
//!
//! An earlier draft of this exact mechanism (issue #533's own
//! `disabled-border-blend-space` worktree, unmerged as of this writing)
//! assumed the real backdrop was always fully opaque: its own composite
//! shader read only `backdrop_tex.rgb`, discarded `backdrop_tex.a`
//! entirely, and hardcoded the output alpha to `1.0`. That is exactly the
//! "double-count a translucent backdrop" bug this PR's own round 7 fixed
//! in the per-primitive `disabled_dim` path — porting it unmodified here
//! would silently reintroduce it for every disabled control inside a
//! vibrant window. This module instead treats `backdrop_tex`'s own alpha
//! as real data throughout (see `disabled_layer.wgsl`'s `fs_composite`).

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct LayerParams {
    opacity: f32,
    _pad: [f32; 3],
}

/// Real offscreen-layer-compositing GPU resources (#558 vibrancy review
/// round 8). See this module's own doc.
#[derive(Debug)]
pub(crate) struct DisabledLayerCompositor {
    format: wgpu::TextureFormat,
    composite_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Transparent scratch target the layer's own children (ordinary
    /// `Triangles`/`Image`/`Shadow`/`Slug` draws, at their real *enabled*
    /// colors) render into — same size as the main intermediate, like
    /// [`super::backdrop::BackdropBlur`]'s own scratch, so no coordinate
    /// remapping is needed: a widget's `rect` means the same NDC position
    /// here as it does in the real target.
    layer_view: wgpu::TextureView,
    /// Multisampled attachment the layer's children render into when the
    /// main UI pass itself is multisampled — must match
    /// [`super::Renderer`]'s own `sample_count`, since the SAME
    /// `ui_pipeline`/`image_pipeline`/`shadow_pipeline` (built once at that
    /// sample count) draw into it. Resolves into [`Self::layer_view`] at
    /// end-of-pass, mirroring [`super::Renderer::msaa_color_view`] exactly.
    layer_msaa_view: Option<wgpu::TextureView>,
    /// Snapshot of whatever was already painted into the main intermediate
    /// before a `PopLayer`'s composite draw runs — a plain copy
    /// (`copy_texture_to_texture`), not a live sample, because the
    /// composite draw must simultaneously *write* that same region of the
    /// main intermediate; a still-open pass can't read and write one
    /// texture at once. `TEXTURE_BINDING | COPY_DST` only — never rendered
    /// into directly.
    backdrop_snapshot: wgpu::Texture,
    backdrop_snapshot_view: wgpu::TextureView,
    width: u32,
    height: u32,
    sample_count: u32,
}

impl DisabledLayerCompositor {
    /// Build against a borrowed `device` and the format/MSAA sample count
    /// of the target this instance will later composite into (the windowed
    /// renderer's linear intermediate, built at exactly its own
    /// `sample_count` — see [`Self::layer_msaa_view`]'s own doc for why
    /// that must match). `width`/`height` are the target's physical-pixel
    /// size; every scratch texture is sized to match and recreated by
    /// [`Self::resize`]. `clip_mask_layout` (#511) mirrors
    /// [`super::backdrop::BackdropBlur::new`]'s own parameter — only the
    /// composite pipeline adds it, at `@group(1)`.
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        sample_count: u32,
        clip_mask_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mikui-wgpu Disabled Layer Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("disabled_layer.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mikui-wgpu Disabled Layer Bind Group Layout"),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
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
            label: Some("mikui-wgpu Disabled Layer Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout), Some(clip_mask_layout)],
            immediate_size: 0,
        });
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mikui-wgpu Disabled Layer Composite Pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_fullscreen"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            // Pass draws into the *live* compositing attachment (the MSAA
            // color attachment when MSAA is active) — same reasoning as
            // `BackdropBlur`'s own composite pipeline; see this struct's
            // own `layer_msaa_view` doc.
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_composite"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // This fragment fully determines the output pixel
                    // (`disabled_layer.wgsl`'s own doc) — it must replace
                    // the destination, never blend over it.
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mikui-wgpu Disabled Layer Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let (width, height) = (width.max(1), height.max(1));
        let layer_view = create_layer_view(device, format, width, height);
        let layer_msaa_view = super::create_msaa_color_view(device, width, height, sample_count);
        let (backdrop_snapshot, backdrop_snapshot_view) =
            create_backdrop_snapshot(device, format, width, height);

        Self {
            format,
            composite_pipeline,
            bind_group_layout,
            sampler,
            layer_view,
            layer_msaa_view,
            backdrop_snapshot,
            backdrop_snapshot_view,
            width,
            height,
            sample_count,
        }
    }

    /// Recreate every scratch texture for a new target size. No-op if the
    /// (clamped) size is unchanged — mirrors
    /// [`super::backdrop::BackdropBlur::resize`].
    pub(crate) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if width == self.width && height == self.height {
            return;
        }
        self.layer_view = create_layer_view(device, self.format, width, height);
        self.layer_msaa_view =
            super::create_msaa_color_view(device, width, height, self.sample_count);
        let (backdrop_snapshot, backdrop_snapshot_view) =
            create_backdrop_snapshot(device, self.format, width, height);
        self.backdrop_snapshot = backdrop_snapshot;
        self.backdrop_snapshot_view = backdrop_snapshot_view;
        self.width = width;
        self.height = height;
    }

    /// The scratch layer a `PushLayer`/`PopLayer` span's own children
    /// render into, in place of the real target — see this struct's own
    /// `layer_view` field doc.
    pub(crate) fn layer_view(&self) -> &wgpu::TextureView {
        &self.layer_view
    }

    /// The MSAA attachment [`Self::layer_view`]'s own draws resolve from,
    /// when the main UI pass is itself multisampled — see this struct's
    /// own `layer_msaa_view` field doc.
    pub(crate) fn layer_msaa_view(&self) -> Option<&wgpu::TextureView> {
        self.layer_msaa_view.as_ref()
    }

    /// Composite [`Self::layer_view`] — already holding the layer's own
    /// children at their real *enabled* colors, premultiplied by
    /// construction (see `disabled_layer.wgsl`'s own doc) — over whatever
    /// `source` already holds, scaled by `opacity` (the CSS group-opacity
    /// factor), writing the result into `draw_target` (resolving into
    /// `resolve_target` under MSAA), scissored to `scissor`.
    ///
    /// `source` is the *texture* backing the live target (never just its
    /// view — `copy_texture_to_texture` needs a `&wgpu::Texture` to address
    /// as a copy source), snapshotted here into [`Self::backdrop_snapshot`]
    /// before the composite draw runs, because that draw must simultaneously
    /// write the same region `source`'s own view backs — a still-open pass
    /// can't read and write one texture at once (same constraint
    /// [`super::backdrop::BackdropBlur::composite`]'s own pass 1 exists to
    /// avoid, there via a blur instead of a copy).
    ///
    /// The caller must not hold an open render pass on `source`'s own view,
    /// `draw_target`, or `resolve_target` when this is called — mirrors
    /// [`super::backdrop::BackdropBlur::composite`]'s own contract.
    /// `(draw_target, resolve_target)` must be the same pair the
    /// surrounding UI pass segments composite into — the live MSAA color
    /// attachment (resolving into `source`'s own view) when MSAA is
    /// active, `source`'s own view directly otherwise — same choice
    /// `BackdropBlur::composite`'s own callers make.
    /// `clip_mask_bind_group` (#511) is bound at `@group(1)` — the
    /// caller's own `Renderer::clip_mask_bind_group` result for whatever
    /// `Primitive::PushClipRounded` scope (if any) was active when this
    /// layer's `PushLayer` was recorded; a no-op-mask bind group for the
    /// unclipped case makes `fs_composite`'s own mask test a no-op, same
    /// as every other #511 clip-masked pipeline.
    #[allow(clippy::too_many_arguments)] // mirrors BackdropBlur::composite's own escape hatch.
    pub(crate) fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        draw_target: &wgpu::TextureView,
        resolve_target: Option<&wgpu::TextureView>,
        opacity: f32,
        scissor: (u32, u32, u32, u32),
        clip_mask_bind_group: &wgpu::BindGroup,
    ) {
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &self.backdrop_snapshot,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        let params = LayerParams {
            opacity,
            _pad: [0.0; 3],
        };
        let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mikui-wgpu Disabled Layer Params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-wgpu Disabled Layer Composite Bind Group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.layer_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.backdrop_snapshot_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mikui-wgpu Disabled Layer Composite Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: draw_target,
                depth_slice: None,
                resolve_target,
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
        pass.set_pipeline(&self.composite_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_bind_group(1, clip_mask_bind_group, &[]);
        let (x, y, width, height) = scissor;
        pass.set_scissor_rect(x, y, width, height);
        pass.draw(0..3, 0..1);
    }
}

fn create_layer_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-wgpu Disabled Layer Scratch"),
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

fn create_backdrop_snapshot(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mikui-wgpu Disabled Layer Backdrop Snapshot"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

#[cfg(test)]
mod tests {
    #[test]
    fn disabled_layer_wgsl_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("disabled_layer.wgsl"))
            .expect("disabled_layer.wgsl must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("disabled_layer.wgsl must pass naga validation");
    }

    /// `LayerParams`'s WGSL definition must stay exactly 16 bytes — the
    /// same size `bytemuck::bytes_of` produces for the Rust-side struct
    /// above. WGSL's own struct-member alignment rules mean this is not
    /// automatic: an earlier draft padded with a single `_pad: vec3<f32>`
    /// field, which WGSL aligns to 16 bytes and therefore pushes to offset
    /// 16, making the *struct* 32 bytes — a real CI failure caught this
    /// exact mismatch (`gpu-offscreen`'s Lavapipe job: "buffer... bound
    /// with size 16 where the shader expects 32"), since naga's own
    /// validation has no way to check a WGSL struct's size against an
    /// unrelated Rust type. Three scalar `f32` paddings (4-byte aligned,
    /// pack contiguously) fixed it; this test pins that size so a future
    /// edit to either side's padding fails fast, locally, instead of only
    /// on the GPU-test runner.
    #[test]
    fn layer_params_wgsl_size_matches_the_rust_sides_16_bytes() {
        use super::LayerParams;
        use wgpu::naga;
        assert_eq!(std::mem::size_of::<LayerParams>(), 16);
        let module = naga::front::wgsl::parse_str(include_str!("disabled_layer.wgsl"))
            .expect("disabled_layer.wgsl must parse");
        let mut layouter = naga::proc::Layouter::default();
        let gctx = naga::proc::GlobalCtx {
            types: &module.types,
            constants: &module.constants,
            overrides: &module.overrides,
            global_expressions: &module.global_expressions,
        };
        layouter.update(gctx).expect("layouter update");
        let (handle, _) = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("LayerParams"))
            .expect("disabled_layer.wgsl must declare a LayerParams struct");
        assert_eq!(
            layouter[handle].size, 16,
            "LayerParams wgsl size must match the Rust-side struct's 16 bytes"
        );
    }

    #[cfg(feature = "gpu-tests")]
    mod gpu {
        use super::super::DisabledLayerCompositor;
        use crate::render::offscreen::OffscreenRenderer;

        fn host(width: u32, height: u32) -> OffscreenRenderer {
            OffscreenRenderer::new(width, height).expect(
                "offscreen adapter/device must be available on the CI Vulkan/Lavapipe runner",
            )
        }

        fn pixel_at(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
            let idx = ((y * width + x) * 4) as usize;
            [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
        }

        /// Clear an arbitrary view to a flat color and submit — like
        /// [`OffscreenRenderer::clear`], but against any view, not just the
        /// host's own (here: a [`DisabledLayerCompositor`]'s own
        /// `layer_view`/the live target it composites into, neither of
        /// which `OffscreenRenderer` owns). `color` is written verbatim —
        /// wgpu's `LoadOp::Clear` is not itself a blend — so a
        /// premultiplied value (e.g. half-alpha white as `{0.5, 0.5, 0.5,
        /// 0.5}`) must be passed pre-multiplied, exactly as a real
        /// straight-alpha-over-transparent UI draw would leave it.
        fn clear_view(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            view: &wgpu::TextureView,
            color: wgpu::Color,
        ) {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("disabled_layer test clear encoder"),
            });
            {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("disabled_layer test clear pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(color),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            queue.submit(Some(encoder.finish()));
        }

        fn noop_clip_mask(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroup) {
            let layout = crate::render::build_clip_mask_bind_group_layout(device);
            let bind_group =
                crate::render::build_clip_mask_bind_group(device, &layout, &[], 1.0, 1.0);
            (layout, bind_group)
        }

        /// #558 vibrancy review round 8's own reproduction, run for real
        /// through the GPU compositor rather than hand-derived: a layer
        /// holding a near-invisible enabled fill (alpha `0.1`, chosen away
        /// from both `1.0` and the opacity factor so "scale" and "replace"
        /// land on unmistakably different results), composited at
        /// `opacity = 0.5` over a genuinely transparent (vibrancy) real
        /// backdrop, must land on `layer.a * 0.5`, never on `0.5` itself
        /// (which would be *more* opaque than enabled — exactly the bug
        /// this mechanism replaces the per-primitive `disabled_dim` bake
        /// to fix).
        #[test]
        fn composite_scales_layer_alpha_by_opacity_over_a_transparent_backdrop() {
            let host = host(4, 4);
            let compositor = DisabledLayerCompositor::new(
                host.device(),
                host.format(),
                4,
                4,
                1,
                &noop_clip_mask(host.device()).0,
            );
            // Premultiplied white at alpha 0.1: (0.1, 0.1, 0.1, 0.1).
            clear_view(
                host.device(),
                host.queue(),
                compositor.layer_view(),
                wgpu::Color {
                    r: 0.1,
                    g: 0.1,
                    b: 0.1,
                    a: 0.1,
                },
            );
            // The real target starts genuinely transparent (vibrancy).
            clear_view(
                host.device(),
                host.queue(),
                host.view(),
                wgpu::Color::TRANSPARENT,
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer test composite encoder"),
                    });
            let (_layout, mask_bind_group) = noop_clip_mask(host.device());
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                host.view(),
                None,
                0.5,
                (0, 0, 4, 4),
                &mask_bind_group,
            );
            host.queue().submit(Some(encoder.finish()));

            let rgba = host.read_rgba().expect("readback must succeed");
            let pixel = pixel_at(&rgba, 4, 2, 2);
            // 0.1 * 0.5 == 0.05 in linear light; the readback encodes sRGB,
            // so this only pins alpha (space-independent) — the straight
            // RGB value is covered by the pure-math round 7/8 unit tests.
            let expected_alpha = (0.1_f32 * 0.5 * 255.0).round() as u8;
            assert!(
                (pixel[3] as i32 - expected_alpha as i32).abs() <= 1,
                "composite must scale the layer's own alpha (0.1) by the \
                 opacity factor (0.5) to ~{expected_alpha}, not replace it \
                 with 0.5 (127) outright — got alpha {}",
                pixel[3]
            );
        }
    }
}
