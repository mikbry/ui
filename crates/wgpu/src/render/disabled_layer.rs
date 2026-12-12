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

/// The three target-size-scaled scratch textures a `PushLayer`/`PopLayer`
/// span actually needs — split out from [`DisabledLayerCompositor`] itself
/// so they can be allocated lazily (review round 9: a window that never
/// disables a control under vibrancy — the overwhelming majority of
/// real frames — used to pay for these at full window resolution anyway,
/// just from `Renderer::new`/`resize` running; at 3840×2160 with 4×MSAA
/// the scratch target, its MSAA attachment, and the backdrop snapshot
/// together cost roughly 190 MiB per window before allocator overhead).
/// See [`DisabledLayerCompositor::ensure_resources`].
#[derive(Debug)]
struct LayerResources {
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
}

/// Real offscreen-layer-compositing GPU resources (#558 vibrancy review
/// round 8). See this module's own doc.
#[derive(Debug)]
pub(crate) struct DisabledLayerCompositor {
    format: wgpu::TextureFormat,
    composite_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// `None` until the first `PushLayer` this instance ever actually
    /// draws — see [`Self::ensure_resources`]'s own doc for why.
    resources: Option<LayerResources>,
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
    /// [`Self::resize`].
    ///
    /// Unlike [`super::backdrop::BackdropBlur::new`], this constructor
    /// takes no `clip_mask_layout` — the composite pipeline has only one
    /// bind group (#558 vibrancy review round 15, Finding 2: a second
    /// one used to carry a rounded-clip mask for the composite draw
    /// itself, removed because every lane that can sit inside a layer's
    /// own children already applies that exact same clip, with the exact
    /// same fractional AA ramp, while filling the layer's own scratch
    /// texture — re-clipping the composite on top of that squared the
    /// boundary's coverage instead of preserving it; see
    /// `disabled_layer.wgsl`'s own doc for the full account).
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        sample_count: u32,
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
            bind_group_layouts: &[Some(&bind_group_layout)],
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

        Self {
            format,
            composite_pipeline,
            bind_group_layout,
            sampler,
            resources: None,
            width,
            height,
            sample_count,
        }
    }

    /// Record a new target size for the *next* allocation. If the scratch
    /// textures already exist (some earlier frame actually drew a layer),
    /// rebuild them now at the new size, same as every pre-round-9 resize —
    /// an already-paid-for allocation should track the window, not shrink
    /// to nothing and silently reappear at the old size. If they don't
    /// exist yet, there is nothing to rebuild: just remember the new size
    /// for whenever [`Self::ensure_resources`] first runs. No-op if the
    /// (clamped) size is unchanged — mirrors
    /// [`super::backdrop::BackdropBlur::resize`].
    pub(crate) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if width == self.width && height == self.height {
            return;
        }
        self.width = width;
        self.height = height;
        if self.resources.is_some() {
            self.resources = Some(Self::build_resources(
                device,
                self.format,
                width,
                height,
                self.sample_count,
            ));
        }
    }

    /// Test-only: whether the lazy scratch textures ([`LayerResources`])
    /// have been allocated yet — see [`Self::ensure_resources`]'s own doc
    /// (#558 review round 9, Finding 2). Only `gpu-tests`-gated tests use
    /// this (constructing a real `DisabledLayerCompositor` needs a real
    /// `wgpu::Device`), so it's gated the same way as its only callers,
    /// not plain `#[cfg(test)]` — a `cfg(test)` build without the
    /// `gpu-tests` feature would otherwise compile this with no caller at
    /// all, which `-D warnings` rejects as dead code.
    #[cfg(all(test, feature = "gpu-tests"))]
    fn has_allocated_resources(&self) -> bool {
        self.resources.is_some()
    }

    fn build_resources(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        sample_count: u32,
    ) -> LayerResources {
        let layer_view = create_layer_view(device, format, width, height);
        let layer_msaa_view = super::create_msaa_color_view(device, width, height, sample_count);
        let (backdrop_snapshot, backdrop_snapshot_view) =
            create_backdrop_snapshot(device, format, width, height);
        LayerResources {
            layer_view,
            layer_msaa_view,
            backdrop_snapshot,
            backdrop_snapshot_view,
        }
    }

    /// Lazily allocate the three target-size-scaled scratch textures (see
    /// [`LayerResources`]'s own doc for why this is lazy rather than
    /// eager) on the first `PushLayer` this instance ever actually draws,
    /// then return them. A no-op past the first call — `self.resources`
    /// stays `Some` for the rest of this instance's life once anything
    /// has ever used it, same "pay once, keep paying" shape
    /// [`super::backdrop::BackdropBlur`] already has for its own
    /// lazily-nothing-special-but-eagerly-built scratch (that one has no
    /// lazy path to mirror because every window always needs it; this one
    /// does, since vibrancy + a disabled control under it is the
    /// exception, not the rule).
    fn ensure_resources(&mut self, device: &wgpu::Device) -> &LayerResources {
        self.resources.get_or_insert_with(|| {
            Self::build_resources(
                device,
                self.format,
                self.width,
                self.height,
                self.sample_count,
            )
        })
    }

    /// The scratch layer a `PushLayer`/`PopLayer` span's own children
    /// render into, in place of the real target, together with its MSAA
    /// attachment (see [`LayerResources`]'s own field docs) — from a
    /// single [`Self::ensure_resources`] call, since a caller building a
    /// [`super::UiPassTarget`] needs both views at once, and two separate
    /// accessor calls one after another would need two overlapping
    /// `&mut self` reborrows live at the same time (the first call's
    /// returned `&TextureView` still in use when the second call needs
    /// its own `&mut self`), which the borrow checker rejects. One call
    /// here, immutably re-borrowing both views out of the same
    /// `&LayerResources`, avoids that entirely. Allocates on first call
    /// (see [`Self::ensure_resources`]).
    pub(crate) fn layer_views(
        &mut self,
        device: &wgpu::Device,
    ) -> (&wgpu::TextureView, Option<&wgpu::TextureView>) {
        let resources = self.ensure_resources(device);
        (&resources.layer_view, resources.layer_msaa_view.as_ref())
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
    ///
    /// No `clip_mask_bind_group` parameter, unlike `BackdropBlur::
    /// composite` — see [`Self::new`]'s own doc for why this composite
    /// draw applies no clip of its own at all (#558 vibrancy review
    /// round 15, Finding 2).
    #[allow(clippy::too_many_arguments)] // every argument is load-bearing, borrowed caller state — same escape hatch `super::draw_pass_segment` and `EmbeddedRenderer::render_into` already use.
    pub(crate) fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        draw_target: &wgpu::TextureView,
        resolve_target: Option<&wgpu::TextureView>,
        opacity: f32,
        scissor: (u32, u32, u32, u32),
    ) {
        let resources = self.resources.as_ref().expect(
            "composite is only ever called after layer_views already allocated the scratch \
             resources for this same PushLayer span (#558 review round 9)",
        );
        let (x, y, width, height) = scissor;
        // Review round 9: snapshot only the composite's own scissor
        // footprint, not the whole target — a disabled control is
        // typically a small fraction of the window, so copying the full
        // `self.width`×`self.height` every composite wastes most of the
        // copy on pixels `fs_composite` will never even sample (the
        // layer's own per-pixel alpha is already zero there, same reason
        // the scissor is set at all).
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &resources.backdrop_snapshot,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width,
                height,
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
                    resource: wgpu::BindingResource::TextureView(&resources.layer_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&resources.backdrop_snapshot_view),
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
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), 4, 4, 1);
            // Premultiplied white at alpha 0.1: (0.1, 0.1, 0.1, 0.1).
            let (layer_view, _) = compositor.layer_views(host.device());
            clear_view(
                host.device(),
                host.queue(),
                layer_view,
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
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                host.view(),
                None,
                0.5,
                (0, 0, 4, 4),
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

        /// #558 vibrancy review round 12, Finding 2: a disabled button built
        /// through the public, context-free `components::button_with` API
        /// — `Mikui::with_scene(scene).with_vibrancy(true)`'s own escape
        /// hatch, with no `WgpuRenderCtx` to read a real ambient backdrop
        /// from — used to always bake its disabled dimming against
        /// `ButtonStyle::disabled_backdrop`, an **opaque** best-guess
        /// (`card_fill`). Compositing a group-opacity-scaled result back
        /// over an opaque guess is itself opaque by definition (you cannot
        /// composite "over" full opacity and get translucency out), so a
        /// disabled button built this way painted a solid, opaque panel
        /// over the live vibrancy blur instead of dimming through it —
        /// exactly the reviewer-reported "an opaque button fill therefore
        /// stays at alpha 1 even when disabled."
        ///
        /// `button_with`'s new `supports_disabled_layers: true` path
        /// sidesteps the guess entirely: the real enabled fill color is
        /// bracketed in a `Scene::push_layer` span instead of CPU-dimmed,
        /// and the actual GPU compositor (exercised directly here, the same
        /// way `composite_scales_layer_alpha_by_opacity_over_a_transparent_backdrop`
        /// above does) samples the *real* backdrop at composite time — this
        /// test proves that end to end: build a real `Scene` through the
        /// public API with an ordinary, fully-opaque enabled fill color
        /// (`idle_fill.a == 1.0`, the common case this bug actually hit,
        /// not an already-translucent fixture color), pull the exact fill
        /// `button_with` painted back out of the scene, composite it for
        /// real over a genuinely transparent target, and confirm the
        /// result's alpha lands on the group-opacity factor — translucent,
        /// not the opaque `1.0` the old CPU-baked path produced.
        #[test]
        fn disabled_scene_built_button_composites_translucent_over_a_transparent_clear() {
            use crate::components::{button_with, DISABLED_CSS_ALPHA_FACTOR};
            use crate::theme::{ButtonSize, ButtonState, ButtonVariant, WgpuTheme};
            use crate::types::{Primitive, Rect, Scene, Size};

            let theme = WgpuTheme::default();
            let style = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
            assert!(
                (style.idle_fill.a - 1.0).abs() < f32::EPSILON,
                "sanity: this test's whole point is the common case of an ordinarily \
                 fully-opaque enabled fill — got idle_fill alpha {}",
                style.idle_fill.a
            );

            let mut scene = Scene::new(Size::new(200.0, 80.0));
            let rect = Rect::new(crate::types::Point::new(10.0, 10.0), Size::new(80.0, 32.0));
            button_with(
                &mut scene,
                rect,
                "Save",
                ButtonState::Idle,
                true,
                false,
                &style,
                true,
            );

            let push_index = scene
                .primitives
                .iter()
                .position(|p| matches!(p, Primitive::PushLayer(_)))
                .expect(
                    "disabled + supports_disabled_layers: true must push a layer, not \
                     CPU-bake disabled_dim against the opaque disabled_backdrop guess",
                );
            let pop_index = scene
                .primitives
                .iter()
                .position(|p| matches!(p, Primitive::PopLayer))
                .expect("a pushed layer must be popped");
            // `slug` on paints chrome as a `VectorPath` (`fill_color`), `slug`
            // off as a triangulated `Quad` (`fill`) — this job runs both
            // (`gpu-tests` and `gpu-tests,slug`), so the extraction must
            // handle either, scoped to strictly inside the layer span.
            #[cfg(not(feature = "slug"))]
            let bracketed_fill = |p: &Primitive| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            };
            #[cfg(feature = "slug")]
            let bracketed_fill = |p: &Primitive| match p {
                Primitive::VectorPath(v) => v.fill_color,
                _ => None,
            };
            let painted_fill = scene.primitives[push_index..pop_index]
                .iter()
                .find_map(bracketed_fill)
                .expect("the layer must bracket a fill-bearing chrome primitive");
            assert_eq!(
                painted_fill, style.idle_fill,
                "inside the layer, the painted fill must be the real, undimmed enabled \
                 color — not a CPU-dimmed one, which is exactly what makes deferring to \
                 the GPU compositor below meaningful"
            );

            let host = host(4, 4);
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), 4, 4, 1);
            let (layer_view, _) = compositor.layer_views(host.device());
            // Premultiplied: straight alpha times each channel, matching
            // how a real tessellated draw of this same Quad would leave
            // the layer's own render target.
            clear_view(
                host.device(),
                host.queue(),
                layer_view,
                wgpu::Color {
                    r: (painted_fill.r * painted_fill.a) as f64,
                    g: (painted_fill.g * painted_fill.a) as f64,
                    b: (painted_fill.b * painted_fill.a) as f64,
                    a: painted_fill.a as f64,
                },
            );
            // The real window target starts genuinely transparent — the
            // exact vibrancy scenario this finding is about.
            clear_view(
                host.device(),
                host.queue(),
                host.view(),
                wgpu::Color::TRANSPARENT,
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled scene-built button test composite encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                host.view(),
                None,
                DISABLED_CSS_ALPHA_FACTOR,
                (0, 0, 4, 4),
            );
            host.queue().submit(Some(encoder.finish()));

            let rgba = host.read_rgba().expect("readback must succeed");
            let pixel = pixel_at(&rgba, 4, 2, 2);
            let expected_alpha = (painted_fill.a * DISABLED_CSS_ALPHA_FACTOR * 255.0).round() as u8;
            assert!(
                (pixel[3] as i32 - expected_alpha as i32).abs() <= 1,
                "a disabled scene-built button's fill, composited for real over a \
                 genuinely transparent window, must land on ~{expected_alpha} (the \
                 enabled fill's own full alpha scaled by the group-opacity factor) — \
                 not 255 (fully opaque, the old CPU-baked-against-an-opaque-guess bug) \
                 — got alpha {}",
                pixel[3]
            );
        }

        /// #558 vibrancy review round 9, Finding 2: every native window
        /// used to allocate the three target-size-scaled scratch textures
        /// (the layer's own scratch target, its MSAA attachment, and the
        /// backdrop snapshot) the moment `Renderer::new` ran, even for a
        /// window that never draws a single disabled control under
        /// vibrancy — the overwhelming majority of real frames. At
        /// 3840×2160 with 4×MSAA that was roughly 190 MiB per window,
        /// paid up front regardless of use. `DisabledLayerCompositor::new`
        /// must not allocate them at all.
        #[test]
        fn new_does_not_allocate_scratch_resources_eagerly() {
            let host = host(4, 4);
            let compositor = DisabledLayerCompositor::new(host.device(), host.format(), 4, 4, 1);
            assert!(
                !compositor.has_allocated_resources(),
                "DisabledLayerCompositor::new must not allocate its \
                 target-size-scaled scratch textures eagerly (#558 review \
                 round 9, Finding 2) — only on first actual use"
            );
        }

        /// The other half of the round-9 Finding 2 fix: allocation must
        /// still happen, exactly once, on first real use, and stay
        /// allocated afterward — otherwise a window that *does* draw a
        /// disabled control under vibrancy would never get scratch
        /// resources at all.
        #[test]
        fn layer_views_allocates_lazily_on_first_use_and_stays_allocated() {
            let host = host(4, 4);
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), 4, 4, 1);
            assert!(!compositor.has_allocated_resources());
            let _ = compositor.layer_views(host.device());
            assert!(
                compositor.has_allocated_resources(),
                "the first layer_views call must allocate the scratch resources"
            );
            // A second call must not panic or rebuild — same instance,
            // still allocated.
            let _ = compositor.layer_views(host.device());
            assert!(compositor.has_allocated_resources());
        }

        /// #558 vibrancy review round 9, Finding 2's other half: the
        /// backdrop snapshot copy inside `composite` is now limited to the
        /// composite's own scissor rect, not the whole target (previously
        /// a plain perf cost, now also exercised directly here) — this
        /// must not change the composited *result* within that scissor.
        /// An 8×8 canvas with a 4×4 scissor in one corner: the composited
        /// pixel inside the scissor must still land on `layer.a * opacity`
        /// exactly as the full-canvas case above does.
        #[test]
        fn composite_with_a_scissor_smaller_than_the_canvas_still_scales_correctly_inside_it() {
            let host = host(8, 8);
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), 8, 8, 1);
            let (layer_view, _) = compositor.layer_views(host.device());
            clear_view(
                host.device(),
                host.queue(),
                layer_view,
                wgpu::Color {
                    r: 0.2,
                    g: 0.2,
                    b: 0.2,
                    a: 0.2,
                },
            );
            clear_view(
                host.device(),
                host.queue(),
                host.view(),
                wgpu::Color::TRANSPARENT,
            );

            let mut encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer scissor test composite encoder"),
                    });
            // Scissor only the top-left 4x4 quadrant of the 8x8 canvas.
            compositor.composite(
                host.device(),
                &mut encoder,
                host.texture(),
                host.view(),
                None,
                0.5,
                (0, 0, 4, 4),
            );
            host.queue().submit(Some(encoder.finish()));

            let rgba = host.read_rgba().expect("readback must succeed");
            let pixel = pixel_at(&rgba, 8, 2, 2);
            let expected_alpha = (0.2_f32 * 0.5 * 255.0).round() as u8;
            assert!(
                (pixel[3] as i32 - expected_alpha as i32).abs() <= 1,
                "a pixel inside the scissor must still scale the layer's \
                 alpha (0.2) by the opacity factor (0.5) to ~{expected_alpha} \
                 — got alpha {}",
                pixel[3]
            );
        }

        /// #558 vibrancy review round 15, Finding 2: a disabled control
        /// crossing a rounded `ScrollArea` clip must keep its antialiased
        /// edge, scaled by exactly the group-opacity factor — not
        /// discarded outright (the original bug: a hard `discard` on the
        /// pixel *center* alone) and not *squared* either (this fix's
        /// own first, wrong attempt: a composite-level fractional-
        /// coverage ramp re-applied on top of a boundary pixel that
        /// already carried the children's own fractional coverage,
        /// baked into `layer_tex` while they drew — see
        /// `disabled_layer.wgsl`'s own doc for why the composite applies
        /// no clip of its own at all now).
        ///
        /// Renders the *same* rounded-clip-plus-quad scene twice through
        /// the real production clip-mask pipeline
        /// (`render::embedded::EmbeddedRenderer::render_into`, the exact
        /// mechanism `capture.rs`'s own clip-mask tests use, and the only
        /// one that can run headless — `EmbeddedRenderer` has no
        /// disabled-layer support of its own, so it is only ever used
        /// here to produce a realistic *child* draw, never to exercise
        /// `PushLayer` itself):
        ///
        /// - once straight into the real target (`enabled`) — the
        ///   boundary pixel's own alpha here *is* the children's real,
        ///   already-correct fractional clip coverage, whatever it
        ///   numerically is;
        /// - once into the layer's own scratch texture, then through
        ///   this module's real `DisabledLayerCompositor::composite` at
        ///   `DISABLED_CSS_ALPHA_FACTOR` opacity (`disabled`).
        ///
        /// `disabled`'s boundary alpha must land on `enabled`'s own
        /// boundary alpha times `DISABLED_CSS_ALPHA_FACTOR` — not on
        /// `0` (old discard) and not on `enabled² × factor` (this fix's
        /// own first, wrong attempt) — without this test ever needing to
        /// hand-derive what the real coverage ramp's numeric value is.
        #[test]
        fn composite_preserves_the_childrens_own_fractional_clip_coverage_exactly_once() {
            use crate::components::DISABLED_CSS_ALPHA_FACTOR;
            use crate::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
            use crate::types::{Color, CornerRadii, Point, Primitive, Quad, Rect, Scene, Size};
            use mikui_text::BitmapTextSystem;

            const SIZE: u32 = 8;
            let host = host(SIZE, SIZE);
            let text_system = BitmapTextSystem::new();
            let mut embedded =
                EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);

            // A rounded clip (`[1,7]×[1,7]`, corner radius `2`) around an
            // opaque white quad covering the whole canvas — the clip is
            // the only source of any fractional edge here. Pixel `(1,1)`
            // (center `(1.5, 1.5)`) sits right at this clip's own
            // top-left arc, carrying genuine partial coverage; `(4,4)`
            // sits deep inside it (full coverage); `(0,0)` sits well
            // outside it (zero coverage) — three fixed sample points,
            // reused unchanged across both renders below.
            let mut scene = Scene::new(Size::new(SIZE as f32, SIZE as f32));
            scene.push_clip_rounded(
                Rect::new(Point::new(1.0, 1.0), Size::new(6.0, 6.0)),
                CornerRadii::all(2.0),
            );
            scene.push(Primitive::Quad(Quad {
                rect: Rect::new(Point::new(0.0, 0.0), Size::new(SIZE as f32, SIZE as f32)),
                fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            }));
            scene.pop_clip();

            // `enabled`: the children's own real, uncomposited coverage.
            let mut enabled_encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer enabled-reference encoder"),
                    });
            clear_view(
                host.device(),
                host.queue(),
                host.view(),
                wgpu::Color::TRANSPARENT,
            );
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut enabled_encoder,
                host.view(),
                (SIZE, SIZE),
                &scene,
                &text_system,
            );
            host.queue().submit(Some(enabled_encoder.finish()));
            let enabled_rgba = host.read_rgba().expect("readback must succeed");
            let enabled_boundary = pixel_at(&enabled_rgba, SIZE, 1, 1)[3];
            let enabled_inside = pixel_at(&enabled_rgba, SIZE, 4, 4)[3];
            let enabled_outside = pixel_at(&enabled_rgba, SIZE, 0, 0)[3];
            assert!(
                enabled_outside == 0 && enabled_inside > 250,
                "sanity check on the reference render itself: (0,0) must be \
                 fully clipped away and (4,4) fully covered, or the \
                 boundary pixel (1,1) chosen below isn't actually at the \
                 clip's own AA edge — got outside={enabled_outside}, \
                 inside={enabled_inside}"
            );
            assert!(
                enabled_boundary > 0 && enabled_boundary < 250,
                "the boundary pixel (1,1) must carry genuine partial \
                 coverage in the reference render for this test to mean \
                 anything — got alpha {enabled_boundary}"
            );

            // `disabled`: the exact same children, drawn into the
            // layer's own scratch texture, then composited back at
            // `DISABLED_CSS_ALPHA_FACTOR`.
            let mut compositor =
                DisabledLayerCompositor::new(host.device(), host.format(), SIZE, SIZE, 1);
            let (layer_view, _) = compositor.layer_views(host.device());
            clear_view(
                host.device(),
                host.queue(),
                layer_view,
                wgpu::Color::TRANSPARENT,
            );
            let mut layer_encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer layer-fill encoder"),
                    });
            embedded.render_into(
                host.device(),
                host.queue(),
                &mut layer_encoder,
                layer_view,
                (SIZE, SIZE),
                &scene,
                &text_system,
            );
            host.queue().submit(Some(layer_encoder.finish()));

            clear_view(
                host.device(),
                host.queue(),
                host.view(),
                wgpu::Color::TRANSPARENT,
            );
            let mut composite_encoder =
                host.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("disabled_layer composite encoder"),
                    });
            compositor.composite(
                host.device(),
                &mut composite_encoder,
                host.texture(),
                host.view(),
                None,
                DISABLED_CSS_ALPHA_FACTOR,
                (0, 0, SIZE, SIZE),
            );
            host.queue().submit(Some(composite_encoder.finish()));

            let disabled_rgba = host.read_rgba().expect("readback must succeed");
            let disabled_boundary = pixel_at(&disabled_rgba, SIZE, 1, 1)[3] as f32;

            let expected = enabled_boundary as f32 * DISABLED_CSS_ALPHA_FACTOR;
            let double_applied =
                (enabled_boundary as f32 / 255.0).powi(2) * DISABLED_CSS_ALPHA_FACTOR * 255.0;
            // If the sample pixel's own real coverage happened to land too
            // close to full (near `enabled_boundary == 255`), `expected`
            // and `double_applied` converge — `k` and `k²` are nearly
            // equal near `k == 1` — and the assertion below could pass
            // "by accident" even against the old, double-applying bug,
            // without ever actually distinguishing the two. Pin that this
            // sample point still discriminates them before trusting the
            // main assertion's result at all.
            assert!(
                (expected - double_applied).abs() > 6.0,
                "boundary pixel (1,1)'s own real coverage ({enabled_boundary}) is too close to \
                 full for `expected` ({expected:.1}) and `double_applied` ({double_applied:.1}) \
                 to be distinguishable at this tolerance — this sample point can no longer tell \
                 a correct single-application result apart from the old double-application bug; \
                 move the sample pixel rather than loosening this check"
            );
            assert!(
                (disabled_boundary - expected).abs() <= 3.0,
                "the boundary pixel must land on the children's own real \
                 coverage ({enabled_boundary}) times DISABLED_CSS_ALPHA_FACTOR \
                 ({DISABLED_CSS_ALPHA_FACTOR}) ≈ {expected:.1} — got \
                 {disabled_boundary} (0.0 would mean the old discard \
                 reappeared; ≈{double_applied:.1} would mean the clip's \
                 own coverage got applied twice, once by the children and \
                 once again by the composite)"
            );
        }
    }
}
